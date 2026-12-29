//! Lo que pide un móvil emparejado, hecho por los mismos caminos que en la app.
//!
//! La página pregunta desde otros hilos y aquí se contesta en el de la interfaz, que es quien sabe cómo está
//! todo. A un móvil no se le enseña nada de adultos, ni escondido, ni sin analizar, y nunca una ruta del disco.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::{Pixels, Tx};
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};
use undaload_casa::pagina::{
    Descarga, Futuro, Libro, Libros, Mando, Miniatura, Pide, Preparado, QbFallo, QbOpcionesAlta,
    QbPide, Servible, Vista, tipo_de_libro,
};
use undaload_casa::teles::Estanteria;
use undaload_engines::EngineKind;
use undaload_engines::componentes::GestorComponentes;
use undaload_engines::detalle::Detalle;
use undaload_engines::manager::EngineManager;
use undaload_engines::para_tele;
use undaload_engines::store::{ReglaCompartir, Vista as Sitio};
use undaload_engines::video::Calidad;

use super::Suceso;
use crate::biblioteca::{self, Donde, Entrada, Ficha, filas_por_id, lectura::Clase};
use crate::consultor::{self, Filtros, InfraRed, Pedido};
use crate::continuar;
use crate::descarga::{self, Hueco, Tinte};
use crate::enlace::Enlace;
use crate::estampas::Foto;
use crate::formato;
use crate::reproduccion::indice_en_su_carpeta;
use crate::runtime::{self, Buzon, Evento, Orden};
use crate::state::{Alta, Fila, Resultado, State};
use crate::temas::Paleta;
use crate::visor::Especie;
use crate::vista::undine::tira::{self, Hechas};
use crate::vista::{portadas::Suelta, suelta_de, vistazo};

/// Lo que se espera a la app. Con la ventana cerrada o el Mac a tope puede tardar.
const PLAZO: Duration = Duration::from_secs(10);
/// Lo que se espera a las fuentes: quien está con el móvil en la mano no espera más.
const PLAZO_BUSCAR: Duration = Duration::from_secs(12);
const RESULTADOS: usize = 40;
const POR_PAGINA: usize = 60;
/// Terminadas que se siguen viendo entre las descargas.
const RECIENTES: usize = 6;
/// Cada cuánto se cuenta cómo va, en segundos.
const RITMO: f64 = 0.8;
/// Lado mayor de una carátula en el móvil, en píxeles.
const LADO: u32 = 192;
/// Lo que mide allí una miniatura, y cuántos píxeles lleva cada punto.
const MINIATURA: [f32; 2] = [64.0, 46.0];
const NITIDEZ: f32 = 3.0;
/// Lo que se espera por la imagen de una obra antes de dibujar lo que dice su título.
const POR_SU_IMAGEN: Duration = Duration::from_secs(3);
/// Los que se mandan de una vez de lo que va junto.
const DENTRO: usize = 300;

/// Lo que recuerda la app de los móviles.
#[derive(Default)]
pub struct Movil {
    pub(crate) vista: Option<Arc<Puente>>,
    /// Lo de la última búsqueda hecha desde un móvil.
    hallados: HashMap<String, Resultado>,
    /// Esa búsqueda se hizo en privado: lo que se baje de ella también lo es, aunque ya se haya apagado.
    hallados_en_privado: bool,
    contado: f64,
    repasado: f64,
    /// En qué puesto de su torrent está cada archivo de la Biblioteca que se ha visto.
    indices: HashMap<i64, usize>,
    /// Las miniaturas que se están componiendo, y quién las espera.
    laminas: Vec<(Miniatura, bool, Instant, DeLamina)>,
    /// Lo que se está atendiendo lo ha dicho un móvil: así consta en la conversación.
    pub(crate) habla: bool,
    /// Lo que se le ha dicho al asistente o al mando, hasta la vuelta en la que se puede tocar la ventana.
    por_hacer: Vec<PorHacer>,
    /// Los nombres de la Biblioteca que no salen en la conversación.
    pub(super) de_casa: super::charla::DeCasa,
    /// Lo que se le nota a Undine en el móvil.
    momento: tira::Momento,
}

type PorHacer = (Pide, oneshot::Sender<Result<Value, String>>);
type DeLamina = oneshot::Sender<Option<(Suelta, Paleta)>>;

/// Por donde pregunta la página.
pub struct Puente {
    pub(super) vista: watch::Sender<Vista>,
    pub(super) buzon: Buzon,
    /// Las tiras de Undine que ya se han dibujado.
    pub(super) tiras: Arc<Mutex<Hechas>>,
    pub(super) colores: Mutex<String>,
}

type Material = (Arc<EngineManager>, Option<GestorComponentes>, PathBuf);

/// Una pregunta y por dónde se contesta.
pub enum Pregunta {
    Hacer(Pide, oneshot::Sender<Result<Value, String>>),
    Qbittorrent(QbPide, oneshot::Sender<Result<Value, QbFallo>>),
    /// Un `.torrent` para añadirlo a las descargas.
    Torrent(Vec<u8>, oneshot::Sender<Result<Value, String>>),
    Archivo(i64, oneshot::Sender<Option<Servible>>),
    Libro(i64, oneshot::Sender<Option<Servible>>),
    /// Los libros que se llamen así, desde uno y como mucho tantos.
    Libros(String, usize, usize, oneshot::Sender<Libros>),
    /// Los que hay que enseñar de ellos, ya buscados.
    LibrosHallados(Vec<Entrada>, usize, usize, oneshot::Sender<Libros>),
    Caratula(i64, oneshot::Sender<Option<Pixels>>),
    /// Una miniatura de puntos, y si es para verla en oscuro.
    Miniatura(Miniatura, bool, DeLamina),
    /// Lo que hay que enseñar de la Biblioteca, y desde cuál.
    Calculada(Vec<Entrada>, usize, oneshot::Sender<Result<Value, String>>),
    /// Con qué se convierte un vídeo de la Biblioteca.
    Material(i64, oneshot::Sender<Option<Material>>),
    /// Todo lo que pueden ver las teles de casa.
    Estanteria(oneshot::Sender<Option<Estanteria>>),
    /// Lo que queda por contar de ello.
    SigueEstanteria(Box<super::teles::AMedias>),
    /// Lo que ha dado una búsqueda, y si se hizo en privado: se recuerda para poder bajarlo.
    Hallado(Vec<Resultado>, bool, oneshot::Sender<Result<Value, String>>),
}

impl Puente {
    fn preguntar<T: Send + 'static>(
        &self,
        que: impl FnOnce(oneshot::Sender<T>) -> Pregunta,
        plazo: Duration,
    ) -> Futuro<Option<T>> {
        let (contesta, dicho) = oneshot::channel();
        self.buzon
            .enviar(Evento::DeCasa(Suceso::DelMovil(que(contesta))));
        Box::pin(async move { tokio::time::timeout(plazo, dicho).await.ok()?.ok() })
    }
}

impl Mando for Puente {
    fn vista(&self) -> watch::Receiver<Vista> {
        self.vista.subscribe()
    }

    fn pedir(&self, pide: Pide) -> Futuro<Result<Value, String>> {
        let plazo = match pide {
            Pide::Buscar { .. } => PLAZO_BUSCAR + PLAZO,
            _ => PLAZO,
        };
        let dicho = self.preguntar(|c| Pregunta::Hacer(pide, c), plazo);
        Box::pin(async move {
            dicho
                .await
                .unwrap_or_else(|| Err(t!("Undaload no contesta en el Mac").to_owned()))
        })
    }

    fn torrent(&self, datos: Vec<u8>) -> Futuro<Result<Value, String>> {
        let dicho = self.preguntar(|c| Pregunta::Torrent(datos, c), PLAZO);
        Box::pin(async move {
            dicho
                .await
                .unwrap_or_else(|| Err(t!("Undaload no contesta en el Mac").to_owned()))
        })
    }

    fn archivo(&self, id: i64) -> Futuro<Option<Servible>> {
        let dicho = self.preguntar(|c| Pregunta::Archivo(id, c), PLAZO);
        Box::pin(async move { dicho.await.flatten() })
    }

    fn preparar(&self, id: i64, desde: f64) -> Futuro<Result<Preparado, String>> {
        textos! { const YA_NO: &str = t!("Ya no está en la Biblioteca"); }
        let dicho = self.preguntar(|c| Pregunta::Material(id, c), PLAZO);
        Box::pin(async move {
            let (motores, componentes, ruta) = dicho.await.flatten().ok_or(*YA_NO)?;
            let hacer = async {
                let emision = motores.emitir_archivo(&ruta).await?;
                let origen = emision.origen();
                let hecho = para_tele::para_un_movil(&origen, desde, componentes.as_ref());
                let (hecho, dura) = hecho.await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((emision, hecho, dura))
            };
            let (emision, hecho, dura) = hacer.await.map_err(undaload_engines::fallos::en_frase)?;
            Ok(Preparado {
                url: hecho.url().to_owned(),
                empieza: hecho.empieza(),
                dura,
                sigue: Box::new((emision, hecho)),
            })
        })
    }

    fn libros(&self, texto: String, desde: usize, cuantos: usize) -> Futuro<Libros> {
        let dicho = self.preguntar(|c| Pregunta::Libros(texto, desde, cuantos, c), PLAZO);
        Box::pin(async move { dicho.await.unwrap_or_default() })
    }

    fn libro(&self, id: i64) -> Futuro<Option<Servible>> {
        let dicho = self.preguntar(|c| Pregunta::Libro(id, c), PLAZO);
        Box::pin(async move { dicho.await.flatten() })
    }

    fn caratula(&self, id: i64) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        let dicho = self.preguntar(|c| Pregunta::Caratula(id, c), PLAZO);
        Box::pin(async move {
            let puntos = dicho.await.flatten()?;
            let hecha = tokio::task::spawn_blocking(move || {
                // La que se acaba de abrir tarda unos milisegundos.
                let empieza = Instant::now();
                loop {
                    let hecha = pequena(&puntos);
                    if hecha.is_some() || empieza.elapsed() > ABRIR_UNA {
                        return hecha;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .await;
            Some((hecha.ok()??, "image/jpeg"))
        })
    }

    fn miniatura(&self, de: Miniatura, oscuro: bool) -> Futuro<Option<(Vec<u8>, &'static str)>> {
        let dicho = self.preguntar(|c| Pregunta::Miniatura(de, oscuro, c), PLAZO);
        Box::pin(async move {
            let (suelta, paleta) = dicho.await.flatten()?;
            let hecha = tokio::task::spawn_blocking(move || {
                let (w, h, rgb) = suelta.acabar(&paleta, oscuro, MINIATURA, NITIDEZ)?;
                rune::encode_jpeg_rgb8(w, h, &rgb, 88).ok()
            });
            Some((hecha.await.ok()??, "image/jpeg"))
        })
    }

    fn undine(&self, gesto: String) -> Futuro<Option<Vec<u8>>> {
        let tiras = self.tiras.clone();
        let coger = |tiras: &Mutex<Hechas>, gesto: &str| {
            let mut tiras = tiras.lock().unwrap_or_else(PoisonError::into_inner);
            tiras.coger(gesto)
        };
        Box::pin(async move {
            if let Some(hecha) = coger(&tiras, &gesto) {
                return Some(hecha.to_vec());
            }
            let hacer = move || {
                let hecha = apretar(&tira::dibujar(&gesto)?)?;
                let mut tiras = tiras.lock().unwrap_or_else(PoisonError::into_inner);
                tiras.guardar(gesto, hecha.as_slice().into());
                Some(hecha)
            };
            tokio::task::spawn_blocking(hacer).await.ok()?
        })
    }

    fn estanteria(&self) -> Futuro<Option<Estanteria>> {
        let dicho = self.preguntar(Pregunta::Estanteria, 3 * PLAZO);
        Box::pin(async move { dicho.await.flatten() })
    }

    fn colores(&self) -> String {
        self.colores
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn qbittorrent(&self, pide: QbPide) -> Futuro<Result<Value, QbFallo>> {
        let plazo = if matches!(&pide, QbPide::AddUrl { .. }) {
            Duration::from_secs(120)
        } else {
            PLAZO
        };
        let dicho = self.preguntar(|c| Pregunta::Qbittorrent(pide, c), plazo);
        Box::pin(async move { dicho.await.unwrap_or(Err(QbFallo::NoAdmitido)) })
    }
}

/// En GZIP: casi todo son puntos que no cambian, y se queda en una décima parte.
fn apretar(datos: &[u8]) -> Option<Vec<u8>> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(datos).ok()?;
    gz.finish().ok()
}

/// Lo que se espera a que una portada termine de abrirse.
const ABRIR_UNA: Duration = Duration::from_secs(2);

/// La carátula, del tamaño de un móvil.
fn pequena(puntos: &Pixels) -> Option<Vec<u8>> {
    let (ancho, alto, rgba) = puntos.to_rgba()?;
    if ancho == 0 || alto == 0 {
        return None;
    }
    let paso = ancho.max(alto).div_ceil(LADO).max(1);
    let (w, h) = ((ancho / paso).max(1), (alto / paso).max(1));
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            // La media de lo que cae en cada punto: escogiendo uno solo saldría con escalones.
            let mut suma = [0_u32; 3];
            let mut cuantos = 0;
            for dy in 0..paso.min(alto - y * paso) {
                for dx in 0..paso.min(ancho - x * paso) {
                    let i = (((y * paso + dy) * ancho + x * paso + dx) * 4) as usize;
                    for (s, v) in suma.iter_mut().zip(&rgba[i..i + 3]) {
                        *s += u32::from(*v);
                    }
                    cuantos += 1;
                }
            }
            rgb.extend(suma.map(|s| (s / cuantos) as u8));
        }
    }
    rune::encode_jpeg_rgb8(w, h, &rgb, 82).ok()
}

/// Los colores del tema elegido, en claro y en oscuro: el móvil sigue lo que tenga puesto él.
pub(super) fn colores(s: &State) -> String {
    let puesta = s.apariencia.cual();
    let de = |oscuro: bool| {
        let p = puesta.paleta(oscuro);
        let borde = |c: rune::Color, cuanto: &str| {
            format!("color-mix(in srgb, {} {cuanto}, transparent)", c.hex())
        };
        let mut css = String::new();
        let mut poner = |clave: &str, valor: String| {
            css.push_str(&format!("--{clave}:{valor};"));
        };
        poner("pagina", p.fondos[1].hex());
        poner("panel", p.fondos[2].hex());
        poner("alzado", borde(p.lavado, "9%"));
        poner("campo", p.fondos[2].hex());
        poner("texto", p.tintas[0].hex());
        poner("segundo", p.tintas[1].hex());
        poner("detalle", p.tintas[2].hex());
        poner("linea", borde(p.lavado, "12%"));
        poner("borde", borde(p.lavado, "24%"));
        poner("acento", p.acento.hex());
        poner("relleno", p.relleno.hex());
        poner("bien", p.estados[0].hex());
        poner("atencion", p.estados[1].hex());
        poner("mal", p.estados[2].hex());
        for (i, agua) in p.ola.iter().enumerate() {
            poner(&format!("agua-{}", i + 1), agua.hex());
        }
        css
    };
    format!(
        ":root{{{}}}@media(prefers-color-scheme:dark){{:root{{{}}}}}",
        de(false),
        de(true)
    )
}

/// ¿Con qué se ve o se oye?
fn forma(f: &Ficha) -> &'static str {
    match Especie::de(&f.e.ruta) {
        Especie::Video => "video",
        Especie::Musica => "audio",
        _ => "otro",
    }
}

/// ¿Es de una carpeta que se añadió para verla? Eso no sale de este Mac hasta que se diga.
pub(crate) fn solo_de_aqui(s: &State, f: &Ficha) -> bool {
    let solo_aqui = &s.preferencias.biblioteca.solo_aqui;
    !f.e.bajado && solo_aqui.iter().any(|c| f.e.ruta.starts_with(c))
}

/// Lo mismo, de lo que se está viendo, que puede no estar en la Biblioteca.
pub(super) fn viendo_solo_de_aqui(s: &State, v: &crate::reproduccion::Viendo) -> bool {
    match s.biblioteca.fichas.iter().find(|f| f.e.ruta == v.ruta) {
        Some(f) => solo_de_aqui(s, f),
        None => {
            let solo_aqui = &s.preferencias.biblioteca.solo_aqui;
            s.fila_por_id(&v.id).is_none() && solo_aqui.iter().any(|c| v.ruta.starts_with(c))
        }
    }
}

/// ¿Se le puede dar a un móvil o a una tele? Con la misma regla que Spotlight y los atajos, y solo si está en este Mac.
pub(super) fn se_da(s: &State, filas: &HashMap<String, Fila>, f: &Ficha) -> bool {
    let fila = crate::biblioteca::fila_de(filas, &f.e);
    !f.e.paquete
        && !solo_de_aqui(s, f)
        && crate::fuera::se_puede_ensenar(s, filas, f)
        && crate::biblioteca::donde(s, fila, &f.e) == Donde::Aqui
}

/// ¿Lo abre el navegador de cualquier móvil sin tocarlo?
fn se_abre_tal_cual(ruta: &std::path::Path) -> bool {
    let extension = ruta.extension().unwrap_or_default().to_string_lossy();
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "mp4" | "m4v" | "mov"
    )
}

/// Con qué descarga y en qué puesto se apunta por dónde se va de un archivo: como lo hace el reproductor.
/// Nada si su motor aún no sabe cuál es: con otro número se apuntaría en otro archivo.
fn apunte(s: &mut State, filas: &HashMap<String, Fila>, f: &Ficha) -> Option<(String, usize)> {
    let suyo = || format!("{}{}", crate::reproduccion::SUYO, f.e.ruta.display());
    let descarga = f.e.descarga.as_ref().and_then(|id| filas.get(id));
    let Some(d) = descarga else {
        return Some((suyo(), 0));
    };
    if let Some(indice) = s.casa.movil.indices.get(&f.e.id) {
        return Some((d.id.clone(), *indice));
    }
    match s.entorno.motores().puesto_de(&d.id, &f.e.ruta) {
        Some(indice) => {
            s.casa.movil.indices.insert(f.e.id, indice);
            Some((d.id.clone(), indice))
        }
        // De una carpeta que no es un torrent, cada archivo lleva el número que le da el reproductor.
        None => {
            (d.motor != EngineKind::Rqbit).then(|| (d.id.clone(), indice_en_su_carpeta(&f.e.ruta)))
        }
    }
}

fn en_json(s: &mut State, filas: &HashMap<String, Fila>, f: &Ficha) -> Value {
    let forma = forma(f);
    let mut pie = vec![f.formato()];
    pie.extend(f.l.como.iter().take(2).cloned());
    pie.dedup();
    let mut avance = None;
    let mut segundo = None;
    if forma != "otro" {
        let apuntado = apunte(s, filas, f);
        avance = biblioteca::avance(s, f)
            .or_else(|| {
                let (id, _) = apuntado.as_ref()?;
                continuar::avance_de(s.continuar.miradas(), &s.vistos, id, &f.e.ruta)
            })
            .filter(|a| *a < 1.0);
        segundo = apuntado.and_then(|a| Some(s.por_donde_iba.get(&a)?.segundo));
    }
    if f.e.tamano > 0 {
        pie.push(formato::tamano(f.e.tamano));
    }
    let limpia = true;
    let caratula = crate::vista::tiene_portada(s, f, limpia);
    json!({
        "id": f.e.id,
        "titulo": f.l.titulo,
        "pie": pie.join(" · "),
        "forma": forma,
        // Lo demás se convierte mientras se ve.
        "directo": forma != "video" || se_abre_tal_cual(&f.e.ruta),
        "avance": avance,
        "segundo": segundo,
        "caratula": caratula,
        "miniatura": "ficha",
    })
}

/// Una de las tarjetas de la Biblioteca, con lo que se pueda dar de ella. Lo que en el Mac va junto, aquí también.
fn tarjeta(s: &mut State, filas: &HashMap<String, Fila>, e: &Entrada) -> Option<Value> {
    let suyas: Vec<Arc<Ficha>> = e
        .ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha_compartida(*id))
        .filter(|f| se_da(s, filas, f))
        .collect();
    let primera = suyas.first()?;
    if let [una] = &suyas[..] {
        return Some(en_json(s, filas, una));
    }
    // De varias copias se da la mejor, que es la que se abre en el Mac.
    if e.clase == Clase::Peliculas {
        let mut mejor = en_json(s, filas, primera);
        let pie = mejor["pie"].as_str().unwrap_or_default();
        mejor["pie"] = tf!("{pie} · {} copias", formato::cantidad(suyas.len() as u64)).into();
        mejor["titulo"] = e.titulo.clone().into();
        mejor["miniatura"] = "grupo".into();
        return Some(mejor);
    }
    let bytes = suyas.iter().map(|f| f.e.tamano).sum();
    let cuantas = e.clase.cuenta(suyas.len());
    let dentro: Vec<Value> = suyas
        .iter()
        .take(DENTRO)
        .map(|f| en_json(s, filas, f))
        .collect();
    Some(json!({
        "id": primera.e.id,
        "titulo": e.titulo,
        "pie": format!("{cuantas} · {}", formato::tamano(bytes)),
        "forma": "grupo",
        "miniatura": "grupo",
        "avance": e.avance.filter(|a| *a < 1.0),
        "faltan": suyas.len().saturating_sub(DENTRO),
        "dentro": dentro,
    }))
}

/// Las de la Biblioteca, en el orden y con los títulos del Mac.
fn ensenar_biblioteca(s: &mut State, entradas: &[Entrada], desde: usize) -> Value {
    let filas = filas_por_id(s);
    let todas = s.biblioteca.fichas.clone();
    let se_dan: HashMap<i64, Clase> = todas
        .iter()
        .filter(|f| se_da(s, &filas, f))
        .map(|f| (f.e.id, f.l.clase))
        .collect();
    let hay: HashSet<Clase> = se_dan.values().copied().collect();
    let clases: Vec<Value> = Clase::TODAS
        .into_iter()
        .filter(|c| hay.contains(c))
        .map(|c| json!({"id": c.id(), "nombre": c.titulo()}))
        .collect();
    let suyas: Vec<&Entrada> = entradas
        .iter()
        .filter(|e| e.ids.iter().any(|id| se_dan.contains_key(id)))
        .collect();
    let total = suyas.len();
    let fichas: Vec<Value> = suyas
        .into_iter()
        .skip(desde)
        .take(POR_PAGINA)
        .filter_map(|e| tarjeta(s, &filas, e))
        .collect();
    json!({"clases": clases, "fichas": fichas, "total": total})
}

/// Los libros de esas entradas que se pueden dar, con la misma regla que lo demás de la página: ni lo de adultos, ni
/// lo pedido en privado, ni lo que está sin analizar.
pub(super) fn los_libros(s: &State, entradas: &[Entrada], desde: usize, cuantos: usize) -> Libros {
    let filas = filas_por_id(s);
    let suyos: Vec<&Ficha> = entradas
        .iter()
        .flat_map(|e| &e.ids)
        .filter_map(|id| s.biblioteca.ficha(*id))
        .filter(|f| se_da_como_libro(s, &filas, f))
        .collect();
    let uno = |f: &&Ficha| {
        let dice = f.l.dice.as_ref();
        Libro {
            id: f.e.id,
            titulo: f.l.titulo.clone(),
            autor: dice.and_then(|d| d.autor.clone()),
            año: dice.and_then(|d| d.año),
            pie: format!("{} · {}", f.formato(), formato::tamano(f.e.tamano)),
            nombre: nombre_de(f),
            mide: f.e.tamano,
            cuando: f.e.anadido,
            portada: crate::vista::tiene_portada(s, f, true),
        }
    };
    Libros {
        total: suyos.len(),
        libros: suyos.iter().skip(desde).take(cuantos).map(uno).collect(),
    }
}

/// Un PDF puede ser una novela o una factura: solo cuentan los que se bajaron con la app.
fn se_da_como_libro(s: &State, filas: &HashMap<String, Fila>, f: &Ficha) -> bool {
    es_un_libro(f) && tipo_de_libro(&nombre_de(f)).is_some() && se_da(s, filas, f)
}

fn es_un_libro(f: &Ficha) -> bool {
    match f.l.clase {
        Clase::Libros | Clase::Comics => true,
        Clase::Documentos => f.e.bajado,
        _ => false,
    }
}

fn servible(f: &Ficha) -> Servible {
    Servible {
        ruta: f.e.ruta.clone(),
        nombre: nombre_de(f),
    }
}

fn nombre_de(f: &Ficha) -> String {
    let nombre = f.e.ruta.file_name().unwrap_or_default();
    nombre.to_string_lossy().into_owned()
}

/// Decide qué se enseña de la Biblioteca. Con miles, fuera del hilo de la interfaz, como en el Mac.
fn biblioteca(
    s: &mut State,
    (clase, texto, desde): (Option<String>, String, usize),
    contesta: oneshot::Sender<Result<Value, String>>,
) {
    let clase = match clase.as_deref().map(Clase::de_id) {
        Some(None) => {
            let _ = contesta.send(Ok(ensenar_biblioteca(s, &[], 0)));
            return;
        }
        suya => suya.flatten(),
    };
    let (calcular, muchas) = biblioteca::para_fuera(s, clase, &texto);
    if !muchas {
        let _ = contesta.send(Ok(ensenar_biblioteca(s, &calcular(), desde)));
        return;
    }
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        // Si fallara se suelta `contesta`, y al móvil se le dice que el Mac no contesta.
        if let Ok(entradas) = tokio::task::spawn_blocking(calcular).await {
            buzon.enviar(Evento::DeCasa(Suceso::DelMovil(Pregunta::Calculada(
                entradas, desde, contesta,
            ))));
        }
    });
}

/// La miniatura, si ya está. `Err`, si eso no se le enseña a un móvil.
fn lamina(
    s: &State,
    filas: &HashMap<String, Fila>,
    de: &Miniatura,
    sin_esperar: bool,
) -> Result<Option<Suelta>, ()> {
    let alto = MINIATURA[1];
    match de {
        Miniatura::Ficha(id) | Miniatura::Grupo(id) => {
            let f = s.biblioteca.ficha(*id).filter(|f| se_da(s, filas, f));
            let f = f.ok_or(())?;
            let grupo = f.junta().filter(|_| matches!(de, Miniatura::Grupo(_)));
            let titulo = grupo.as_ref().map_or(&f.l.titulo, |g| &g.titulo);
            Ok(suelta_de(s, f, titulo, alto, sin_esperar))
        }
        Miniatura::Descarga(id) => {
            if let Some(clave) = id.strip_prefix("alta:") {
                let alta = s.altas.get(clave);
                let alta = alta.filter(|a| crate::fuera::se_puede_decir_el_alta(s, clave, a));
                let leida = crate::obra::leer(&alta.ok_or(())?.titulo, None);
                let clase = clase_del_alta(s, clave, leida.clase);
                let obra = crate::estampas::obra(clase, &leida.titulo);
                return Ok(crate::vista::portadas::suelta(s, &obra, Foto::No, alto));
            }
            let f = filas.get(id).filter(|f| !escondida(s, f)).ok_or(())?;
            let titulo = f.titulo();
            let tema = vistazo::tema_de_descarga(s, f, &titulo);
            Ok(crate::vista::portadas::suelta(
                s, &tema.obra, tema.foto, alto,
            ))
        }
    }
}

/// De qué se dibuja algo recién pedido: lo de adultos no se dibuja por lo que parezca su título.
pub(crate) fn clase_del_alta(
    s: &State,
    clave: &str,
    leida: undaload_sources::Category,
) -> undaload_sources::Category {
    if continuar::se_pidio_de_adultos(s, clave) {
        undaload_sources::Category::Adult
    } else {
        leida
    }
}

/// Da las que ya están a quien las espera.
pub(super) fn dar_laminas(s: &mut State) {
    if s.casa.movil.laminas.is_empty() {
        return;
    }
    let filas = filas_por_id(s);
    for (de, oscuro, desde, contesta) in std::mem::take(&mut s.casa.movil.laminas) {
        if contesta.is_closed() {
            continue;
        }
        match lamina(s, &filas, &de, desde.elapsed() > POR_SU_IMAGEN) {
            Ok(None) => s.casa.movil.laminas.push((de, oscuro, desde, contesta)),
            hecha => {
                let paleta = s.apariencia.cual().paleta(oscuro);
                let _ = contesta.send(hecha.ok().flatten().map(|h| (h, paleta)));
            }
        }
    }
    // Las que se acaban de echar en falta se encargan ya: con la ventana cerrada nadie más lo hace.
    crate::estampas::pedir(s);
}

/// Contesta a un móvil.
pub(super) fn atender(s: &mut State, p: Pregunta) {
    // Si ya no espera la respuesta, no hay a quién dársela.
    match p {
        Pregunta::Qbittorrent(pide, contesta) => atender_qbittorrent(s, pide, contesta),
        Pregunta::Torrent(datos, contesta) => {
            let _ = contesta.send(anadir_torrent(s, datos));
        }
        Pregunta::Hacer(Pide::Buscar { texto }, contesta) => buscar(s, texto, contesta),
        Pregunta::Hacer(
            Pide::Biblioteca {
                clase,
                texto,
                desde,
            },
            contesta,
        ) => biblioteca(s, (clase, texto, desde), contesta),
        Pregunta::Calculada(entradas, desde, contesta) => {
            let _ = contesta.send(Ok(ensenar_biblioteca(s, &entradas, desde)));
        }
        Pregunta::Miniatura(de, oscuro, contesta) => {
            let ahora = Instant::now();
            s.casa.movil.laminas.push((de, oscuro, ahora, contesta));
            dar_laminas(s);
        }
        Pregunta::Hacer(
            pide @ (Pide::Decir { .. }
            | Pide::Pulsar { .. }
            | Pide::Viendo { .. }
            | Pide::Abrir { .. }),
            contesta,
        ) => s.casa.movil.por_hacer.push((pide, contesta)),
        Pregunta::Hacer(pide, contesta) => {
            let _ = contesta.send(hacer(s, pide));
        }
        Pregunta::Archivo(id, contesta) => {
            let filas = filas_por_id(s);
            let suyo = s.biblioteca.ficha(id).filter(|f| se_da(s, &filas, f));
            let _ = contesta.send(suyo.map(servible));
        }
        Pregunta::Libro(id, contesta) => {
            let filas = filas_por_id(s);
            let suyo = s.biblioteca.ficha(id);
            let suyo = suyo.filter(|f| se_da_como_libro(s, &filas, f));
            let _ = contesta.send(suyo.map(servible));
        }
        Pregunta::Material(id, contesta) => {
            let filas = filas_por_id(s);
            let suyo = s.biblioteca.ficha(id).filter(|f| se_da(s, &filas, f));
            let _ = contesta.send(suyo.map(|f| {
                (
                    s.entorno.motores(),
                    s.entorno.componentes().cloned(),
                    f.e.ruta.clone(),
                )
            }));
        }
        Pregunta::Libros(texto, desde, cuantos, contesta) => {
            let (calcular, muchas) = biblioteca::para_fuera(s, None, &texto);
            if !muchas {
                let _ = contesta.send(los_libros(s, &calcular(), desde, cuantos));
                return;
            }
            let buzon = s.entorno.buzon();
            s.entorno.lanzar(async move {
                if let Ok(entradas) = tokio::task::spawn_blocking(calcular).await {
                    let hallados = Pregunta::LibrosHallados(entradas, desde, cuantos, contesta);
                    buzon.enviar(Evento::DeCasa(Suceso::DelMovil(hallados)));
                }
            });
        }
        Pregunta::LibrosHallados(entradas, desde, cuantos, contesta) => {
            let _ = contesta.send(los_libros(s, &entradas, desde, cuantos));
        }
        Pregunta::Caratula(id, contesta) => {
            let filas = filas_por_id(s);
            let suya = s.biblioteca.ficha(id).filter(|f| se_da(s, &filas, f));
            let suya = suya.cloned();
            let puntos = suya.and_then(|f| {
                crate::vista::puntos_de(s, &f, true).or_else(|| {
                    // Si estaba cerrada, mirarla la ha pedido.
                    s.caratulas.abrir_las_pedidas();
                    crate::vista::puntos_de(s, &f, true)
                })
            });
            let _ = contesta.send(puntos);
        }
        Pregunta::Estanteria(contesta) => super::teles::empezar(s, contesta),
        Pregunta::SigueEstanteria(m) => super::teles::seguir(s, *m),
        Pregunta::Hallado(lista, privada, contesta) => {
            s.casa.movil.hallados_en_privado = privada;
            let _ = contesta.send(Ok(ensenar_hallado(s, lista)));
        }
    }
}

/// La categoría es una carpeta: si falta, se hace antes, y no en el hilo de la ventana.
fn atender_qbittorrent(
    s: &mut State,
    pide: QbPide,
    contesta: oneshot::Sender<Result<Value, QbFallo>>,
) {
    let fallo = |e| Err(e);
    let con_carpeta = match &pide {
        QbPide::AddUrl { url, categoria, .. } if Enlace::leer(url).is_some() => Some(categoria),
        QbPide::AddFile { categoria, .. } | QbPide::SetCategory { categoria } => Some(categoria),
        _ => None,
    };
    let Some(categoria) = con_carpeta.filter(|c| !c.is_empty()).cloned() else {
        hacer_lo_de_qbittorrent(s, pide, contesta);
        return;
    };
    let motores = s.entorno.motores();
    s.entorno.en_fila_y(
        move || carpeta_categoria(&motores, &categoria, true),
        move |s, fin| match fin {
            Ok(_) => hacer_lo_de_qbittorrent(s, pide, contesta),
            Err(error) => {
                let _ = contesta.send(fallo(error));
            }
        },
    );
}

fn hacer_lo_de_qbittorrent(
    s: &mut State,
    pide: QbPide,
    contesta: oneshot::Sender<Result<Value, QbFallo>>,
) {
    let fallo = |e| Err(e);
    match pide {
        QbPide::Info { hashes } => {
            let filas = s.filas();
            let valores = filas
                .into_iter()
                .filter(|f| hashes.iter().any(|h| h.eq_ignore_ascii_case(&f.id)))
                .filter(|f| f.motor == EngineKind::Rqbit)
                .filter(|f| crate::fuera::se_puede_decir(s, f))
                .map(|f| info_qb(s, &f))
                .collect();
            let _ = contesta.send(Ok(Value::Array(valores)));
        }
        QbPide::Properties { hash, save_path } => {
            detalle_qb(s, hash, false, save_path, contesta);
        }
        QbPide::Files { hash } => {
            detalle_qb(s, hash, true, None, contesta);
        }
        QbPide::AddUrl {
            url,
            categoria,
            opciones,
        } => {
            let Some(enlace) = Enlace::leer(&url) else {
                let _ = contesta.send(fallo(QbFallo::Invalido));
                return;
            };
            let carpeta = match carpeta_categoria(&s.entorno.motores(), &categoria, false) {
                Ok(carpeta) => carpeta,
                Err(error) => {
                    let _ = contesta.send(fallo(error));
                    return;
                }
            };
            let carpeta =
                match carpeta_guardado(s, carpeta.as_deref(), opciones.guardar_en.as_deref()) {
                    Ok(carpeta) => carpeta,
                    Err(error) => {
                        let _ = contesta.send(fallo(error));
                        return;
                    }
                };
            let modo = crate::modo::Modo {
                en_pausa: opciones.pausada,
                en_orden: opciones.secuencial,
                ..crate::modo::Modo::default()
            };
            let regla = regla_alta(s, &opciones);
            match enlace {
                Enlace::Magnet(magnet) => {
                    let Some(hash) = undaload_engines::engine::magnet_infohash(&magnet) else {
                        let _ = contesta.send(fallo(QbFallo::Invalido));
                        return;
                    };
                    let enlace = Enlace::Magnet(magnet);
                    if runtime::ya_esta(s, &enlace, Calidad::default())
                        || runtime::alta_ya_en_marcha(s, enlace.texto())
                    {
                        let _ = contesta.send(Ok(json!({"hash": hash, "queued": true})));
                        return;
                    }
                    let aceptada = runtime::anadir_uno(
                        s,
                        crate::lote::Pedida {
                            modo,
                            regla_compartir: regla,
                            ..crate::lote::Pedida::simple(enlace, carpeta)
                        },
                    );
                    let _ = contesta.send(if aceptada {
                        Ok(json!({"hash": hash}))
                    } else {
                        fallo(QbFallo::Conflicto)
                    });
                }
                Enlace::Torrent(url) => {
                    let motores = s.entorno.motores();
                    let infra = s.entorno.infra();
                    let buzon = s.entorno.buzon();
                    s.entorno.lanzar(async move {
                        let resultado = async {
                            let url = crate::paginas::sin_que_se_vea(&motores, url)
                                .await
                                .map_err(|_| QbFallo::Invalido)?;
                            match consultor::torrent(&infra, &url)
                                .await
                                .map_err(|_| QbFallo::Invalido)?
                            {
                                consultor::Obtenido::Torrent(bytes) => {
                                    pedir_a_la_app(
                                        &buzon,
                                        QbPide::AddFile {
                                            nombre: "descarga.torrent".to_owned(),
                                            bytes,
                                            categoria,
                                            opciones,
                                        },
                                    )
                                    .await
                                }
                                consultor::Obtenido::Magnet(magnet) => {
                                    pedir_a_la_app(
                                        &buzon,
                                        QbPide::AddUrl {
                                            url: magnet,
                                            categoria,
                                            opciones,
                                        },
                                    )
                                    .await
                                }
                            }
                        }
                        .await;
                        let _ = contesta.send(resultado);
                    });
                }
                Enlace::Ed2k(_) | Enlace::Archivo(_) | Enlace::Pagina(_) => {
                    let _ = contesta.send(fallo(QbFallo::Invalido));
                }
            }
        }
        QbPide::AddFile {
            nombre: _,
            bytes,
            categoria,
            opciones,
        } => {
            let carpeta = match carpeta_categoria(&s.entorno.motores(), &categoria, false) {
                Ok(carpeta) => carpeta,
                Err(error) => {
                    let _ = contesta.send(fallo(error));
                    return;
                }
            };
            let carpeta =
                match carpeta_guardado(s, carpeta.as_deref(), opciones.guardar_en.as_deref()) {
                    Ok(carpeta) => carpeta,
                    Err(error) => {
                        let _ = contesta.send(fallo(error));
                        return;
                    }
                };
            let modo = crate::modo::Modo {
                en_pausa: opciones.pausada,
                en_orden: opciones.secuencial,
                ..crate::modo::Modo::default()
            };
            let regla = regla_alta(s, &opciones);
            let Some(hash) = undaload_engines::engine::torrent_infohash(&bytes) else {
                let _ = contesta.send(fallo(QbFallo::Invalido));
                return;
            };
            let magnet = format!("magnet:?xt=urn:btih:{hash}");
            if runtime::ya_esta(s, &Enlace::Magnet(magnet.clone()), Calidad::default())
                || runtime::alta_ya_en_marcha(s, &magnet)
            {
                let _ = contesta.send(Ok(json!({"hash": hash, "queued": true})));
                return;
            }
            match runtime::anadir_torrent_desde_api(s, bytes, carpeta, modo, regla) {
                Ok(hash) => {
                    let _ = contesta.send(Ok(json!({"hash": hash})));
                }
                Err(_) => {
                    let _ = contesta.send(fallo(QbFallo::Invalido));
                }
            }
        }
        QbPide::Pause { hashes } => {
            ordenar_qb(s, hashes, Orden::Pausar, contesta);
        }
        QbPide::Resume { hashes } => {
            ordenar_qb(s, hashes, Orden::Seguir, contesta);
        }
        QbPide::TopPrio { hashes } => {
            ordenar_qb(s, hashes, Orden::Primera, contesta);
        }
        QbPide::Delete { hashes, papelera } => {
            for clave in entrando_qb(s, &hashes) {
                runtime::cancelar_alta(s, &clave);
            }
            let hashes = visibles_qb(s, hashes);
            if papelera && !hashes.is_empty() {
                runtime::quitar_varias(s, hashes, true);
            } else {
                for hash in hashes {
                    runtime::ordenar(s, Orden::Quitar, &hash);
                }
            }
            let _ = contesta.send(Ok(json!({})));
        }
        QbPide::SetCategory { categoria } => {
            let vale =
                carpeta_categoria(&s.entorno.motores(), &categoria, false).map(|_| json!({}));
            let _ = contesta.send(vale);
        }
        QbPide::ShareLimits {
            hashes,
            ratio,
            seed_minutos,
            inactivo_minutos,
        } => {
            if inactivo_minutos.is_some_and(|m| m != -2)
                || ratio.is_none()
                || seed_minutos.is_none()
            {
                let _ = contesta.send(fallo(QbFallo::NoAdmitido));
                return;
            }
            let Some(regla) = regla_qb(
                ratio.unwrap_or(-2.0),
                seed_minutos.unwrap_or(-2),
                &s.preferencias,
            ) else {
                let _ = contesta.send(fallo(QbFallo::NoAdmitido));
                return;
            };
            let hashes = visibles_qb(s, hashes);
            let motores = s.entorno.motores();
            s.entorno.lanzar(async move {
                for hash in hashes {
                    if let Err(e) = motores.fijar_regla(&hash, regla).await {
                        undaload_sistema::diario::anotar("casa", e);
                    }
                }
                let _ = contesta.send(Ok(json!({})));
            });
        }
        QbPide::TransferInfo { hashes } => {
            let filas_visibles = s
                .filas()
                .into_iter()
                .filter(|f| {
                    hashes.iter().any(|h| h.eq_ignore_ascii_case(&f.id))
                        && f.motor == EngineKind::Rqbit
                        && crate::fuera::se_puede_decir(s, f)
                })
                .collect::<Vec<_>>();
            let motores = s.entorno.motores();
            let visibles: Vec<String> = filas_visibles.iter().map(|f| f.id.clone()).collect();
            let (bajado, subido) = motores.contadores_trafico_de(&visibles);
            let (bajada, subida) = filas_visibles.iter().fold((0_u64, 0_u64), |(down, up), f| {
                (
                    down.saturating_add(f.velocidad.unwrap_or_default()),
                    up.saturating_add(f.subida.unwrap_or_default()),
                )
            });
            let _ = contesta.send(Ok(json!({
                "dl_info_speed": bajada,
                "dl_info_data": bajado,
                "up_info_speed": subida,
                "up_info_data": subido,
                "dl_rate_limit": 0,
                "up_rate_limit": 0,
                "dht_nodes": motores.nodos_dht(),
                "connection_status": motores.estado_conexion_de(&visibles)
            })));
        }
        QbPide::Preferences => {
            let resultado = carpeta_categoria(&s.entorno.motores(), "", false).map(|ruta| {
                let dias = u64::from(s.preferencias.dias_compartiendo);
                json!({
                "save_path": ruta.map_or_else(String::new, |ruta| {
                    ruta.to_string_lossy().into_owned()
                }),
                    "temp_path_enabled": false,
                    "dht_enabled": s.entorno.motores.dht_activada(),
                    "queueing_enabled": true,
                    "max_ratio": s.preferencias.ratio,
                    "max_ratio_enabled": s.preferencias.ratio > 0.0,
                    "max_ratio_act": 0,
                    "max_seeding_time": dias.saturating_mul(1_440),
                    "max_seeding_time_enabled": dias > 0,
                    "max_inactive_seeding_time": 0,
                    "max_inactive_seeding_time_enabled": false
                })
            });
            let _ = contesta.send(resultado);
        }
        QbPide::CreateCategory { categoria } => {
            let resultado =
                carpeta_categoria(&s.entorno.motores(), &categoria, false).map(|ruta| {
                    json!({
                        "savePath": ruta.map_or_else(String::new, |ruta| {
                            ruta.to_string_lossy().into_owned()
                        })
                    })
                });
            let _ = contesta.send(resultado);
        }
    }
}

fn ordenar_qb(
    s: &mut State,
    hashes: Vec<String>,
    orden: Orden,
    contesta: oneshot::Sender<Result<Value, QbFallo>>,
) {
    for hash in visibles_qb(s, hashes) {
        runtime::ordenar(s, orden, &hash);
    }
    let _ = contesta.send(Ok(json!({})));
}

/// De las que pide un programa, las que se le enseñan. Con las demás no se hace nada, y no se le dice: contestar otra
/// cosa sería contarle que hay algo escondido.
fn visibles_qb(s: &State, hashes: Vec<String>) -> Vec<String> {
    let se_ve = |hash: &String| {
        s.fila_por_id(hash)
            .is_some_and(|f| f.motor == EngineKind::Rqbit && crate::fuera::se_puede_decir(s, &f))
    };
    hashes.into_iter().filter(se_ve).collect()
}

/// Las que aún están entrando, por su clave: no están en la lista y quitarlas es cancelarlas.
fn entrando_qb(s: &State, hashes: &[String]) -> Vec<String> {
    s.altas
        .iter()
        .filter(|(clave, alta)| {
            alta.fallo.is_none()
                && crate::fuera::se_puede_decir_el_alta(s, clave, alta)
                && runtime::id_de_enlace(clave)
                    .is_some_and(|id| hashes.iter().any(|h| h.eq_ignore_ascii_case(&id)))
        })
        .map(|(clave, _)| clave.clone())
        .collect()
}

fn detalle_qb(
    s: &State,
    hash: String,
    es_archivos: bool,
    save_path: Option<String>,
    contesta: oneshot::Sender<Result<Value, QbFallo>>,
) {
    let Some(fila) = s
        .fila_por_id(&hash)
        .filter(|f| crate::fuera::se_puede_decir(s, f))
    else {
        let _ = contesta.send(Err(QbFallo::NoEncontrado));
        return;
    };
    if fila.motor != EngineKind::Rqbit {
        let _ = contesta.send(Err(QbFallo::NoEncontrado));
        return;
    }
    let motores = s.entorno.motores();
    let save_path = save_path.or_else(|| {
        carpeta_categoria(&s.entorno.motores(), "", false)
            .ok()
            .flatten()
            .map(|ruta| ruta.to_string_lossy().into_owned())
    });
    s.entorno.lanzar(async move {
        let resultado = motores
            .detalle(&fila.id)
            .await
            .map(|detalle| {
                if es_archivos {
                    archivos_qb(&detalle)
                } else {
                    let seeding_time = tiempo_compartido_qb(&motores, &fila);
                    propiedades_qb(&fila, &detalle, save_path.as_deref(), seeding_time)
                }
            })
            .map_err(|_| QbFallo::NoEncontrado);
        let _ = contesta.send(resultado);
    });
}

async fn pedir_a_la_app(buzon: &Buzon, pide: QbPide) -> Result<Value, QbFallo> {
    let (contesta, respuesta) = oneshot::channel();
    buzon.enviar(Evento::DeCasa(Suceso::DelMovil(Pregunta::Qbittorrent(
        pide, contesta,
    ))));
    respuesta.await.unwrap_or(Err(QbFallo::NoAdmitido))
}

fn carpeta_categoria(
    motores: &EngineManager,
    categoria: &str,
    crear: bool,
) -> Result<Option<PathBuf>, QbFallo> {
    if !categoria.is_empty()
        && (categoria.len() > 80
            || categoria == "."
            || categoria.contains("..")
            || categoria.contains('/')
            || categoria.contains('\\')
            || categoria.chars().any(char::is_control))
    {
        return Err(QbFallo::Invalido);
    }
    let Some(raiz) = motores.carpeta_general() else {
        return Err(QbFallo::Conflicto);
    };
    // La pide para descargar en ella.
    motores.estrenar_carpeta();
    let meta = std::fs::symlink_metadata(&raiz).map_err(|_| QbFallo::Conflicto)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(QbFallo::Conflicto);
    }
    let raiz = std::fs::canonicalize(raiz).map_err(|_| QbFallo::Conflicto)?;
    if categoria.is_empty() {
        return Ok(Some(raiz));
    }
    let ruta = raiz.join(categoria);
    if crear && !ruta.exists() {
        std::fs::create_dir(&ruta).map_err(|_| QbFallo::Conflicto)?;
    }
    let meta = std::fs::symlink_metadata(&ruta).map_err(|_| QbFallo::NoEncontrado)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(QbFallo::Conflicto);
    }
    let ruta = std::fs::canonicalize(ruta).map_err(|_| QbFallo::Conflicto)?;
    if !ruta.starts_with(&raiz) {
        return Err(QbFallo::Conflicto);
    }
    Ok(Some(ruta))
}

fn carpeta_guardado(
    s: &State,
    esperado: Option<&Path>,
    solicitado: Option<&str>,
) -> Result<Option<PathBuf>, QbFallo> {
    let Some(solicitado) = solicitado else {
        return Ok(esperado.map(Path::to_path_buf));
    };
    let raiz = carpeta_categoria(&s.entorno.motores(), "", false)?.ok_or(QbFallo::Conflicto)?;
    let raiz = std::fs::canonicalize(raiz).map_err(|_| QbFallo::Conflicto)?;
    if !ruta_save_admitida(&raiz, solicitado) {
        return Err(QbFallo::Conflicto);
    }
    std::fs::canonicalize(solicitado)
        .map(Some)
        .map_err(|_| QbFallo::Conflicto)
}

fn ruta_save_admitida(raiz: &Path, solicitado: &str) -> bool {
    let solicitado = Path::new(solicitado);
    if !solicitado.is_absolute()
        || solicitado
            .components()
            .any(|componente| matches!(componente, Component::ParentDir))
        || !sin_enlaces_simbolicos(solicitado)
    {
        return false;
    }
    let (Ok(raiz), Ok(solicitado)) = (
        std::fs::canonicalize(raiz),
        std::fs::canonicalize(solicitado),
    ) else {
        return false;
    };
    std::fs::metadata(&solicitado).is_ok_and(|metadata| metadata.is_dir())
        && solicitado.starts_with(raiz)
}

fn sin_enlaces_simbolicos(ruta: &Path) -> bool {
    let mut parte = PathBuf::new();
    for componente in ruta.components() {
        if matches!(componente, Component::ParentDir) {
            return false;
        }
        parte.push(componente);
        if std::fs::symlink_metadata(&parte).is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            return false;
        }
    }
    true
}

fn regla_alta(s: &State, opciones: &QbOpcionesAlta) -> Option<ReglaCompartir> {
    if opciones.ratio.is_none() && opciones.compartir_minutos.is_none() {
        return None;
    }
    regla_qb(
        opciones.ratio.unwrap_or(-2.0),
        opciones.compartir_minutos.unwrap_or(-2),
        &s.preferencias,
    )
}

fn regla_qb(
    ratio: f64,
    minutos: i64,
    preferencias: &crate::preferencias::Preferencias,
) -> Option<ReglaCompartir> {
    if !ratio.is_finite() || ratio < -2.0 || minutos < -2 {
        return None;
    }
    if ratio == -2.0 && minutos == -2 {
        return Some(ReglaCompartir::General);
    }
    if ratio == -1.0 && minutos == -1 {
        return Some(ReglaCompartir::Siempre);
    }
    if ratio < 0.0 && ratio != -1.0 && ratio != -2.0
        || minutos < 0 && minutos != -1 && minutos != -2
    {
        return None;
    }
    Some(ReglaCompartir::Propia {
        ratio: match ratio {
            -1.0 => None,
            -2.0 => (preferencias.ratio > 0.0).then_some(preferencias.ratio),
            _ => Some(ratio),
        },
        tiempo: match minutos {
            -1 => None,
            -2 => (preferencias.dias_compartiendo > 0).then_some(Duration::from_secs(
                u64::from(preferencias.dias_compartiendo).saturating_mul(86_400),
            )),
            _ => Some(Duration::from_secs((minutos as u64).saturating_mul(60))),
        },
    })
}

fn info_qb(s: &State, fila: &Fila) -> Value {
    let total = fila.tamano.unwrap_or_default();
    let bajado = (total as f64 * (fila.progreso / 100.0)).round() as u64;
    let ratio = if bajado == 0 {
        0.0
    } else {
        fila.subido.unwrap_or_default() as f64 / bajado as f64
    };
    let ruta = fila.ruta.clone().unwrap_or_default();
    let guardado = carpeta_categoria(&s.entorno.motores(), "", false)
        .ok()
        .flatten()
        .unwrap_or_default();
    let estado = match fila.estado {
        undaload_engines::EstadoDescarga::Descargando => "downloading",
        undaload_engines::EstadoDescarga::EnCola => "queuedDL",
        undaload_engines::EstadoDescarga::Pausada if fila.progreso >= 100.0 => "pausedUP",
        undaload_engines::EstadoDescarga::Pausada => "pausedDL",
        undaload_engines::EstadoDescarga::Completada if fila.subida.unwrap_or_default() > 0 => {
            "uploading"
        }
        undaload_engines::EstadoDescarga::Completada => "stalledUP",
        undaload_engines::EstadoDescarga::Error => "error",
    };
    let ajustes = s
        .entorno
        .motores()
        .store()
        .ajustes_torrent(&fila.id)
        .unwrap_or_default();
    let (ratio_limit, seeding_time_limit, inactive_seeding_time_limit) =
        limites_compartir_qb(ajustes.regla);
    let seeding_time = tiempo_compartido_qb(&s.entorno.motores(), fila);
    json!({
        "hash": fila.id,
        "name": fila.nombre,
        "size": total,
        "total_size": total,
        "progress": fila.progreso / 100.0,
        "eta": fila.restante.unwrap_or(8640000),
        "state": estado,
        "dlspeed": fila.velocidad.unwrap_or_default(),
        "upspeed": fila.subida.unwrap_or_default(),
        "downloaded": bajado,
        "uploaded": fila.subido.unwrap_or_default(),
        "ratio": ratio,
        "ratio_limit": ratio_limit,
        "seeding_time": seeding_time,
        "seeding_time_limit": seeding_time_limit,
        "inactive_seeding_time_limit": inactive_seeding_time_limit,
        "save_path": guardado,
        "content_path": ruta,
        "category": "",
        "num_leechs": fila.pares.unwrap_or_default(),
    })
}

fn propiedades_qb(
    fila: &Fila,
    detalle: &Detalle,
    save_path: Option<&str>,
    seeding_time: u64,
) -> Value {
    let total = fila.tamano.unwrap_or_default();
    let bajado = (total as f64 * (fila.progreso / 100.0)).round() as u64;
    let ratio = detalle.ratio.unwrap_or_else(|| {
        if bajado == 0 {
            0.0
        } else {
            fila.subido.unwrap_or_default() as f64 / bajado as f64
        }
    });
    let (ratio_limit, seeding_time_limit, inactive_seeding_time_limit) = limites_compartir_qb(
        detalle
            .ajustes
            .as_ref()
            .map_or(ReglaCompartir::General, |ajustes| ajustes.regla),
    );
    let mut propiedades = json!({
        "hash": fila.id,
        "name": fila.nombre,
        "total_size": total,
        "progress": fila.progreso / 100.0,
        "download_speed": fila.velocidad.unwrap_or_default(),
        "upload_speed": fila.subida.unwrap_or_default(),
        "uploaded": fila.subido.unwrap_or_default(),
        "ratio": ratio,
        "ratio_limit": ratio_limit,
        "seeding_time": seeding_time,
        "seeding_time_limit": seeding_time_limit,
        "inactive_seeding_time_limit": inactive_seeding_time_limit,
        "eta": fila.restante.unwrap_or(8640000),
        "is_private": detalle.privado,
        "magnet_uri": detalle.magnet,
        "files": detalle.archivos.len()
    });
    if let Some(save_path) = save_path {
        propiedades["save_path"] = json!(save_path);
    }
    propiedades
}

fn limites_compartir_qb(regla: ReglaCompartir) -> (f64, i64, i64) {
    match regla {
        ReglaCompartir::General => (-2.0, -2, -2),
        ReglaCompartir::Siempre => (-1.0, -1, -1),
        ReglaCompartir::Propia { ratio, tiempo } => (
            ratio.unwrap_or(-1.0),
            tiempo.map_or(-1, |d| {
                i64::try_from(d.as_secs().saturating_add(59) / 60).unwrap_or(i64::MAX)
            }),
            -2,
        ),
    }
}

fn tiempo_compartido_qb(motores: &EngineManager, fila: &Fila) -> u64 {
    if !fila.terminada() {
        return 0;
    }
    let Ok(desde) = motores.store().compartida_desde(&fila.id) else {
        return 0;
    };
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    u64::try_from(ahora.saturating_sub(desde).max(0)).unwrap_or_default()
}

fn archivos_qb(detalle: &Detalle) -> Value {
    Value::Array(
        detalle
            .archivos
            .iter()
            .filter(|archivo| ruta_relativa_segura(&archivo.ruta))
            .map(|archivo| {
                json!({
                    "index": archivo.indice,
                    "name": archivo.ruta.to_string_lossy(),
                    "size": archivo.tamano,
                    "progress": if archivo.tamano == 0 { 0.0 } else { archivo.bajado as f64 / archivo.tamano as f64 },
                    "priority": if archivo.elegido { if archivo.prioritario { 7 } else { 1 } } else { 0 }
                })
            })
            .collect(),
    )
}

fn ruta_relativa_segura(ruta: &Path) -> bool {
    !ruta.is_absolute() && ruta.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Baja lo que señala un enlace, con las mismas reglas venga de donde venga en el móvil.
pub(crate) fn anadir_enlace(s: &mut State, texto: &str) -> Result<Value, String> {
    let texto = texto.trim();
    let enlace = Enlace::de_fuera(texto).ok_or(t!("Eso no es un enlace que se pueda descargar"))?;
    let nombre = enlace.nombre();
    // Lo que en el Mac se diría en el Mac, aquí se dice en el móvil.
    if runtime::ya_esta(s, &enlace, Calidad::default()) {
        return Ok(json!({"dicho": tf!("«{nombre}» ya estaba en tus descargas")}));
    }
    if let Enlace::Ed2k(e) = &enlace
        && let Some((tamano, libre)) = crate::sitio::no_cabe_en_ed2k(s, e, None)
    {
        return Err(crate::sitio::frase(tamano, libre));
    }
    if undaload_engines::directa::va_en_claro(enlace.texto()) {
        // Aceptar que alguien por el camino lo vea o lo cambie se hace con el aviso delante.
        return Err(t!(
            "Esa web no cifra lo que manda. Pega el enlace en el Mac para decidirlo allí"
        )
        .to_owned());
    }
    if crate::por_la_normal::no_va_por_tor(s, enlace.texto()) {
        // El cuadro dice por dónde va, y se decide delante de él.
        runtime::pegar(s, enlace.texto());
        return Ok(json!({"dicho": tf!(
            "Con la búsqueda privada, «{nombre}» se abriría por tu conexión normal. Te espera en el Mac para decidirlo"
        )}));
    }
    runtime::anadir_uno(s, crate::lote::Pedida::simple(enlace, None));
    Ok(json!({"dicho": tf!("«{nombre}» se descarga en tu Mac")}))
}

/// Abre aquí un vídeo de los que ve el móvil. Lo que no se le enseña no lo puede abrir, aunque sepa su número.
fn abrir_en_el_mac(s: &mut State, id: i64, tx: &mut Tx) -> Result<Value, String> {
    let filas = filas_por_id(s);
    let suya = s.biblioteca.ficha(id);
    let suya = suya.filter(|f| se_da(s, &filas, f) && forma(f) == "video");
    if suya.is_none() {
        return Err(t!("Ya no está en la Biblioteca").to_owned());
    }
    crate::biblioteca::acciones::abrir(s, &[id], tx);
    Ok(json!({"dicho": t!("Se abre en el Mac")}))
}

fn anadir_torrent(s: &mut State, datos: Vec<u8>) -> Result<Value, String> {
    let mirado = undaload_engines::manager::TorrentMirado::leer(datos.clone());
    let mirado = mirado.map_err(undaload_engines::fallos::en_frase)?;
    let nombre = crate::obra::titulo(&mirado.nombre);
    let magnet = Enlace::Magnet(format!("magnet:?xt=urn:btih:{}", mirado.infohash));
    if runtime::ya_esta(s, &magnet, Calidad::default())
        || runtime::alta_ya_en_marcha(s, magnet.texto())
    {
        return Ok(json!({"dicho": tf!("«{nombre}» ya estaba en tus descargas")}));
    }
    runtime::anadir_torrent_desde_api(s, datos, None, crate::modo::Modo::default(), None)?;
    Ok(json!({"dicho": tf!("«{nombre}» se descarga en tu Mac")}))
}

fn hacer(s: &mut State, pide: Pide) -> Result<Value, String> {
    textos! { const YA_NO: &str = t!("Esa descarga ya no está en la lista"); }
    match pide {
        Pide::Pausar { id } => cambiar(s, &id, Orden::Pausar).ok_or(*YA_NO)?,
        Pide::Seguir { id } => cambiar(s, &id, Orden::Seguir).ok_or(*YA_NO)?,
        Pide::Todas { pausar } => {
            let orden = if pausar { Orden::Pausar } else { Orden::Seguir };
            let ids: Vec<String> = s
                .filas()
                .into_iter()
                .filter(|f| !f.terminada() && !escondida(s, f))
                .map(|f| f.id)
                .collect();
            for id in ids {
                // La que no lo admite se queda como está.
                let _ = cambiar(s, &id, orden);
            }
        }
        Pide::Enlace { texto } => return anadir_enlace(s, &texto),
        Pide::Bajar { id } => {
            let suyo = s.casa.movil.hallados.get(&id).cloned();
            let suyo = suyo.ok_or(t!("Esa búsqueda ya no está: vuelve a hacerla"))?;
            let titulo = crate::obra::de_resultado(&suyo);
            if s.casa.movil.hallados_en_privado {
                crate::fuera::marcar_privada(s, &suyo.clave());
            }
            runtime::descargar(s, &suyo);
            return Ok(json!({"dicho": tf!("«{titulo}» se descarga en tu Mac")}));
        }
        Pide::Visto { id, segundo, dura } => visto(s, id, segundo, dura),
        // Se atienden aparte: tardan, o tocan la ventana.
        Pide::Buscar { .. }
        | Pide::Biblioteca { .. }
        | Pide::Decir { .. }
        | Pide::Pulsar { .. }
        | Pide::Viendo { .. }
        | Pide::Abrir { .. } => {}
    }
    Ok(json!({}))
}

fn cambiar(s: &mut State, id: &str, orden: Orden) -> Option<()> {
    let f = s.fila_por_id(id).filter(|f| !escondida(s, f))?;
    if descarga::marcha(s, &f).is_some_and(|(_, admite)| admite == orden) {
        runtime::ordenar(s, orden, id);
    }
    Some(())
}

/// Lo pedido en privado no sale en el móvil, que se deja encima de la mesa; lo de adultos, si se ha encendido.
fn escondida(s: &State, f: &Fila) -> bool {
    !crate::fuera::se_puede_decir(s, f)
}

/// Apunta por dónde se va, donde lo apunta el reproductor: en el Mac se sigue desde ahí.
fn visto(s: &mut State, id: i64, segundo: f64, dura: f64) {
    // En privado no se apunta por dónde se va, se vea aquí o en el móvil.
    if s.preferencias.privada {
        return;
    }
    let vale = segundo.is_finite() && dura.is_finite() && segundo >= 0.0 && dura > 0.0;
    let filas = filas_por_id(s);
    // Lo que no se le enseña tampoco lo puede cambiar, aunque sepa su número.
    let suya = s.biblioteca.ficha(id);
    let Some(f) = suya.filter(|f| vale && se_da(s, &filas, f)).cloned() else {
        return;
    };
    let forma = forma(&f);
    // Si se está viendo también en el Mac, manda el Mac.
    if forma == "otro" || s.viendo.as_ref().is_some_and(|v| v.ruta == f.e.ruta) {
        return;
    }
    let Some((id, indice)) = apunte(s, &filas, &f) else {
        return;
    };
    let segundo = segundo.min(dura);
    let acabado = dura - segundo < 1.0;
    let retraso = s
        .por_donde_iba
        .get(&(id.clone(), indice))
        .map_or(0.0, |v| v.retraso);
    let sitio = Sitio {
        segundo: if acabado { 0.0 } else { segundo },
        retraso,
    };
    s.por_donde_iba.insert((id.clone(), indice), sitio);
    let mirada = continuar::apuntar(
        s,
        &id,
        indice,
        &f.e.ruta,
        continuar::Visto {
            segundo,
            duracion: Some(dura),
            de_audio: forma == "audio",
            acabado,
        },
    );
    let envio = crate::mios::envio(s, mirada.as_slice(), false, false);
    let almacen = s.entorno.motores().store().clone();
    let orden = almacen.siguiente_orden();
    s.entorno.en_fila(move || {
        // Si no se puede escribir, vale lo que recuerda la app mientras esté abierta.
        let _ = almacen.guardar_vista(&id, indice, sitio, orden);
        let _ = almacen.guardar_miradas(mirada.as_slice());
        envio.apuntar(&almacen);
    });
}

/// Busca en las mismas fuentes y por la misma conexión que la app, sin tocar lo que se ve en el Mac.
fn buscar(s: &mut State, texto: String, contesta: oneshot::Sender<Result<Value, String>>) {
    let texto = texto.trim().to_owned();
    if texto.is_empty() || texto.chars().count() > 200 {
        let _ = contesta.send(Err(t!("Escribe qué buscas").to_owned()));
        return;
    }
    if undaload_sources::rank::consulta_vetada(&texto, None) {
        let _ = contesta.send(Err(undaload_sources::veto::NO.to_owned()));
        return;
    }
    if crate::fuera::se_calla(s, || undaload_sources::rank::pide_adultos(&texto)) {
        let _ = contesta.send(Err(t!("Eso solo se puede buscar en el Mac").to_owned()));
        return;
    }
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    let privada = s.preferencias.privada;
    s.entorno.lanzar(async move {
        let lista = preguntar(&texto, &infra).await;
        buzon.enviar(Evento::DeCasa(Suceso::DelMovil(Pregunta::Hallado(
            lista, privada, contesta,
        ))));
    });
}

async fn preguntar(texto: &str, infra: &Arc<InfraRed>) -> Vec<Resultado> {
    let mut tareas = tokio::task::JoinSet::new();
    let fuentes = consultor::fuentes_para(None).into_iter();
    for kind in fuentes {
        let (texto, infra) = (texto.to_owned(), infra.clone());
        tareas.spawn(async move { consultor::consultar(kind, &texto, None, &infra).await });
    }
    let mut brutos = Vec::new();
    // Lo que no haya llegado a tiempo no se espera: en el Mac se puede buscar con calma.
    let _ = tokio::time::timeout(PLAZO_BUSCAR, async {
        while let Some(fin) = tareas.join_next().await {
            brutos.extend(fin.ok().and_then(Result::ok).unwrap_or_default());
        }
    })
    .await;
    tareas.abort_all();
    let texto = texto.to_owned();
    let ordenada = tokio::task::spawn_blocking(move || {
        let filtros = Filtros::default();
        let lista = consultor::preparar(brutos, &texto, &[], None, &filtros);
        let pedido = Pedido {
            texto: &texto,
            nombres: &[],
            categoria: None,
            conocida: None,
            filtros: &filtros,
        };
        consultor::combinar(&lista, &[], &pedido, crate::state::Orden::default()).lista
    });
    ordenada.await.unwrap_or_default()
}

/// Lo que abre un cuadro en el Mac, como un programa o un juego que se prepara, no se puede pedir desde un móvil: nadie
/// lo vería.
pub(super) fn sin_cuadro(r: &Resultado) -> bool {
    r.proyecto.is_none() && r.partida().is_none() && r.juego.is_none()
}

/// Con qué se elige entre varios: calidad, tamaño, cuánta gente lo comparte y de dónde sale.
pub(super) fn pie_de(r: &Resultado) -> String {
    let mut pie: Vec<String> = Vec::new();
    pie.extend(r.hit.quality.as_ref().and_then(|q| q.resolution.clone()));
    pie.extend(r.hit.size.map(formato::tamano));
    pie.extend(
        r.hit
            .seeders
            .filter(|n| *n > 0)
            .map(|n| r.y_segun_quien(tf!("Lo comparten {}", r.cuantos(n)))),
    );
    pie.push(r.hit.source.label().to_owned());
    pie.join(" · ")
}

fn ensenar_hallado(s: &mut State, lista: Vec<Resultado>) -> Value {
    let lista: Vec<Resultado> = lista
        .into_iter()
        .filter(sin_cuadro)
        .filter(|r| {
            let adulto = || r.hit.category == undaload_sources::Category::Adult;
            !crate::fuera::se_calla(s, adulto) && r.aviso.is_none()
        })
        .take(RESULTADOS)
        .collect();
    let filas: Vec<Value> = lista
        .iter()
        .map(|r| {
            json!({
                "id": r.clave(),
                "titulo": crate::obra::de_resultado(r),
                "pie": pie_de(r),
            })
        })
        .collect();
    let dicho = match filas.len() {
        0 => t!("No ha salido nada. En el Mac se puede buscar con más calma.").to_owned(),
        1 => t!("Un resultado").to_owned(),
        n => tf!("{n} resultados"),
    };
    s.casa.movil.hallados = lista.into_iter().map(|r| (r.clave(), r)).collect();
    json!({"dicho": dicho, "resultados": filas})
}

/// Cuenta a los móviles que están mirando cómo va todo. Sin nadie dentro, no hace nada.
pub(super) fn latir(s: &mut State, ahora: f64, tx: &mut Tx) {
    let por_hacer = std::mem::take(&mut s.casa.movil.por_hacer);
    if !por_hacer.is_empty() {
        // Lo que acaba de pasar se cuenta ya, sin esperar a la vuelta siguiente.
        s.casa.movil.contado = 0.0;
    }
    for (pide, contesta) in por_hacer {
        let hecho = match pide {
            Pide::Decir { texto } => super::charla::decir(s, &texto, tx),
            Pide::Pulsar { clave } => super::charla::pulsar(s, &clave, tx),
            Pide::Viendo { n, orden } => super::mando::mandar(s, &n, orden),
            Pide::Abrir { id } => abrir_en_el_mac(s, id, tx),
            otra => hacer(s, otra),
        };
        let _ = contesta.send(hecho);
    }
    let Some(puente) = s.casa.movil.vista.clone() else {
        return;
    };
    if s.casa.web.direcciones.is_empty() {
        return;
    }
    dar_laminas(s);
    if ahora - s.casa.movil.repasado > 15.0 {
        s.casa.movil.repasado = ahora;
        if let Some(pagina) = &s.casa.pagina {
            pagina.repasar();
        }
        puente.pintar_de(colores(s));
    }
    let nadie = s.casa.web.dentro.is_empty();
    if nadie || ahora - s.casa.movil.contado < RITMO {
        return;
    }
    s.casa.movil.contado = ahora;
    let mut vista = como_va_todo(s);
    vista.pregunta = super::charla::pregunta(s);
    let mut momento = std::mem::take(&mut s.casa.movil.momento);
    let nota = if super::charla::se_le_nota(s) {
        tira::Nota::Todo
    } else {
        tira::Nota::Nada
    };
    vista.undine = tira::toca(s, &mut momento, nota);
    s.casa.movil.momento = momento;
    vista.charla = Some(super::charla::contar(s));
    vista.viendo = super::mando::que_se_ve(s, puente.vista.borrow().viendo.as_ref());
    puente.vista.send_if_modified(|antes| {
        let cambia = *antes != vista;
        *antes = vista;
        cambia
    });
}

pub(super) fn como_va_todo(s: &State) -> Vista {
    let filas: Vec<Fila> = s.filas().into_iter().filter(|f| !escondida(s, f)).collect();
    let por_id = filas.iter().map(|f| (f.id.clone(), f.clone())).collect();
    let (hechas, vivas): (Vec<&Fila>, Vec<&Fila>) = filas.iter().partition(|f| f.terminada());
    let orden = |f: &Fila| descarga::marcha(s, f).map(|(_, orden)| orden);
    let pedidas = s
        .altas
        .iter()
        .filter(|(clave, alta)| crate::fuera::se_puede_decir_el_alta(s, clave, alta))
        .map(|(clave, alta)| recien_pedida(clave, alta));
    let descargas: Vec<Descarga> = pedidas
        .chain(
            vivas
                .iter()
                .chain(hechas.iter().take(RECIENTES))
                .map(|f| una(s, &por_id, f)),
        )
        .collect();
    let general = s.entorno.motores().carpeta_general();
    let libre = general.and_then(|c| undaload_engines::salud::espacio_libre_bytes(&c));
    Vista {
        descargas,
        baja: vivas.iter().filter_map(|f| f.velocidad).sum(),
        libre: libre.map_or_else(String::new, |n| {
            // Redondeado: cada mega que baja no es una novedad que contar.
            tf!(
                "{} libres",
                formato::tamano(n / 1_000_000_000 * 1_000_000_000)
            )
        }),
        alguna_en_marcha: vivas.iter().any(|f| orden(f) == Some(Orden::Pausar)),
        alguna_parada: vivas.iter().any(|f| orden(f) == Some(Orden::Seguir)),
        ..Vista::default()
    }
}

/// Lo que se ha pedido y aún no ha entrado en la lista, o no ha podido.
fn recien_pedida(clave: &str, alta: &Alta) -> Descarga {
    let detalle = match &alta.fallo {
        Some(_) if alta.sigue => {
            let porque = crate::altas::por_que_no_entra(alta, false).unwrap_or_default();
            format!("{porque} · {}", crate::altas::como_va(alta))
        }
        Some(fallo) => fallo.clone(),
        None => crate::altas::como_va(alta),
    };
    Descarga {
        id: format!("alta:{clave}"),
        titulo: alta.nombre(),
        detalle,
        tono: alta
            .fallo
            .is_some()
            .then_some(if alta.sigue { "atencion" } else { "mal" }),
        ..Descarga::default()
    }
}

fn una(s: &State, filas: &HashMap<String, Fila>, f: &Fila) -> Descarga {
    let frases = descarga::frases(s, f, Hueco::Breve);
    let tono = frases.first().and_then(|p| match p.tinte {
        Tinte::Bien => Some("bien"),
        Tinte::Aviso | Tinte::Atasco => Some("atencion"),
        Tinte::Mal => Some("mal"),
        Tinte::Dato | Tinte::EnMarcha => None,
    });
    let detalle: Vec<String> = frases.into_iter().map(|p| p.texto).collect();
    let accion = match descarga::marcha(s, f) {
        _ if f.terminada() => None,
        Some((_, Orden::Pausar)) => Some("pausar"),
        Some((_, Orden::Seguir)) => Some("seguir"),
        _ => None,
    };
    let suyas = s.biblioteca.fichas.iter();
    let se_ve = f
        .terminada()
        .then(|| {
            suyas
                .filter(|b| b.e.descarga.as_deref() == Some(&f.id) && forma(b) != "otro")
                .find(|b| se_da(s, filas, b))
        })
        .flatten();
    Descarga {
        id: f.id.clone(),
        titulo: f.titulo(),
        detalle: detalle.join(" · "),
        avance: (!f.terminada()).then_some((f.progreso / 100.0).clamp(0.0, 1.0)),
        accion,
        tono,
        ver: se_ve.map(|b| b.e.id),
        forma: se_ve.map(|f| forma(f)),
    }
}

#[cfg(test)]
mod pruebas_qbittorrent {
    use super::*;

    fn temporal() -> PathBuf {
        static SIGUIENTE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let ruta = std::env::temp_dir().join(format!(
            "undaload-qb-rutas-{}-{}",
            std::process::id(),
            SIGUIENTE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&ruta).expect("carpeta temporal");
        std::fs::canonicalize(ruta).expect("ruta canónica")
    }

    #[test]
    fn las_rutas_de_qb_son_la_carpeta_de_la_app_y_sin_enlaces() {
        let base = temporal();
        let raiz = base.join("descargas");
        let categoria = raiz.join("series");
        let personalizada = raiz.join("radarr");
        let fuera = base.join("privado");
        std::fs::create_dir_all(&categoria).expect("categoría");
        std::fs::create_dir_all(&personalizada).expect("carpeta personalizada");
        std::fs::create_dir_all(&fuera).expect("fuera");
        assert!(ruta_save_admitida(
            &raiz,
            categoria.to_str().expect("UTF-8 de prueba")
        ));
        assert!(ruta_save_admitida(
            &raiz,
            personalizada.to_str().expect("UTF-8 de prueba")
        ));
        assert!(!ruta_save_admitida(
            &raiz,
            fuera.to_str().expect("UTF-8 de prueba")
        ));
        assert!(!ruta_save_admitida(
            &raiz,
            &format!("{}/../descargas/series", base.display())
        ));
        #[cfg(unix)]
        {
            let enlace = base.join("atajo");
            std::os::unix::fs::symlink(&categoria, &enlace).expect("enlace simbólico");
            assert!(!ruta_save_admitida(
                &raiz,
                enlace.to_str().expect("UTF-8 de prueba")
            ));
        }
        std::fs::remove_dir_all(base).expect("limpieza temporal");
    }

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    fn magnet(nombre: &str) -> String {
        format!("magnet:?xt=urn:btih:{HASH}&dn={nombre}")
    }

    /// Un magnet sin nadie que lo comparta puede estar horas entrando: quitarlo tiene que cancelarlo.
    #[test]
    fn quitar_una_que_aun_esta_entrando_la_cancela_y_una_escondida_no_se_toca() {
        for (nombre, se_cancela) in [("Serie", true), ("Porno XXX", false)] {
            let mut s = State::default();
            let alta = Alta {
                titulo: nombre.to_owned(),
                ..Alta::default()
            };
            s.altas.insert(magnet(nombre), alta);
            let (contesta, mut llega) = oneshot::channel();
            let pide = QbPide::Delete {
                hashes: vec![HASH.to_owned()],
                papelera: true,
            };
            atender_qbittorrent(&mut s, pide, contesta);
            assert_eq!(llega.try_recv(), Ok(Ok(json!({}))), "{nombre}");
            assert_eq!(s.altas.is_empty(), se_cancela, "{nombre}");
        }
    }

    #[test]
    fn mandar_sobre_lo_que_no_esta_contesta_que_si_y_no_hace_nada() {
        let hashes = || vec![HASH.to_owned()];
        for pide in [
            QbPide::Pause { hashes: hashes() },
            QbPide::Resume { hashes: hashes() },
            QbPide::TopPrio { hashes: hashes() },
            QbPide::Delete {
                hashes: hashes(),
                papelera: false,
            },
        ] {
            let mut s = State::default();
            let (contesta, mut llega) = oneshot::channel();
            atender_qbittorrent(&mut s, pide, contesta);
            assert_eq!(llega.try_recv(), Ok(Ok(json!({}))));
        }
    }

    /// La app contesta desde el hilo de la ventana, fuera del motor de tareas: ahí `tokio::spawn` la cierra.
    #[test]
    fn lo_que_tarda_se_contesta_desde_el_hilo_de_la_ventana() {
        let base = temporal();
        let mut s = State {
            entorno: runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno")
                .sin_componentes(),
            registro: vec![undaload_engines::store::Descarga {
                infohash: HASH.to_owned(),
                nombre: "Serie".to_owned(),
                motor: EngineKind::Rqbit,
                estado: undaload_engines::EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(1),
                ruta: None,
            }],
            ..State::default()
        };
        let pide: [QbPide; 4] = [
            QbPide::ShareLimits {
                hashes: vec![HASH.to_owned()],
                ratio: Some(1.0),
                seed_minutos: Some(-2),
                inactivo_minutos: None,
            },
            QbPide::Properties {
                hash: HASH.to_owned(),
                save_path: None,
            },
            QbPide::Files {
                hash: HASH.to_owned(),
            },
            QbPide::AddUrl {
                url: "https://127.0.0.1:1/a.torrent".to_owned(),
                categoria: String::new(),
                opciones: QbOpcionesAlta::default(),
            },
        ];
        for pide in pide {
            let (contesta, dicho) = oneshot::channel();
            atender_qbittorrent(&mut s, pide, contesta);
            assert!(dicho.blocking_recv().is_ok(), "contesta");
        }
        drop(s);
        std::fs::remove_dir_all(base).expect("limpieza temporal");
    }

    #[test]
    fn los_limites_qb_respetan_globales_y_valores_propios() {
        let preferencias = crate::preferencias::Preferencias {
            ratio: 3.0,
            dias_compartiendo: 4,
            ..crate::preferencias::Preferencias::default()
        };
        assert_eq!(
            regla_qb(-2.0, -2, &preferencias),
            Some(ReglaCompartir::General)
        );
        assert_eq!(
            regla_qb(-1.0, -1, &preferencias),
            Some(ReglaCompartir::Siempre)
        );
        assert_eq!(
            regla_qb(-2.0, 60, &preferencias),
            Some(ReglaCompartir::Propia {
                ratio: Some(3.0),
                tiempo: Some(Duration::from_secs(3_600)),
            })
        );
        assert!(regla_qb(-3.0, -2, &preferencias).is_none());
        assert!(regla_qb(1.0, -3, &preferencias).is_none());
    }

    #[test]
    fn qb_refleja_los_limites_que_realmente_aplica_undaload() {
        assert_eq!(
            limites_compartir_qb(ReglaCompartir::General),
            (-2.0, -2, -2)
        );
        assert_eq!(
            limites_compartir_qb(ReglaCompartir::Siempre),
            (-1.0, -1, -1)
        );
        assert_eq!(
            limites_compartir_qb(ReglaCompartir::Propia {
                ratio: Some(1.5),
                tiempo: Some(Duration::from_secs(3_601)),
            }),
            (1.5, 61, -2)
        );
    }
}
