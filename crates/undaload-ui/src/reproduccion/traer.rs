//! Buscar subtítulos fuera para lo que se ve, con la cuenta de la persona, y dejarlos puestos y a su hora.
//!
//! Los que no son de este mismo archivo se comparan con el sonido, aquí en el Mac, y se corren lo que haga falta.
//! Quedan junto al vídeo, como si los hubiera puesto ella. Para lo que se sigue, se traen solos al llegar.

use std::path::{Path, PathBuf};

use rune::{PopupAnchor, TextEdit, Tx};
use undaload_engines::ajuste::{self, Ajuste};
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::fallos::Diciendo as _;
use undaload_reproductor::Tipo;
use undaload_sources::cuentas::{Cuentas, Sitio};
use undaload_sources::publicacion::Numero;
use undaload_sources::subtitulos::{self, Hallado, Pedido};

use super::cine::Panel;
use super::detras::Noticia;
use super::{Viendo, como, es_video, idioma_en_frase, para_buscar};
use crate::continuar;
use crate::cuentas;
use crate::errores::Sujeto;
use crate::formato;
use crate::hasta_lo_privado::HastaLoPrivado;
use crate::menus::{self, Hoja, Linea};
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Episodios a los que se les buscan solos de una vez.
const DE_UNA_VEZ: usize = 12;

/// En qué punto está la búsqueda.
#[derive(Debug, Default)]
pub enum Estado {
    /// Aún no se ha preguntado.
    #[default]
    Quieto,
    Buscando,
    /// Lo que hay, y lo que dijo el sitio que no contestó.
    Hay(Vec<Hallado>, Option<String>),
    Fallo(String),
}

/// Lo que se ve en el panel.
#[derive(Debug, Default)]
pub struct Traer {
    /// Con qué título se busca: sale del nombre, y se puede corregir.
    pub titulo: TextEdit,
    pub estado: Estado,
    /// Cuál se está trayendo.
    pub trayendo: Option<usize>,
    /// Los que ya se han traído.
    pub traidos: Vec<usize>,
    /// Los que deja bajar hoy el sitio, si lo ha dicho.
    pub quedan: Option<u64>,
    /// Del último que no se pudo traer, por qué.
    pub fallo: Option<String>,
    pide: u64,
}

/// Lo que llega de fuera.
#[derive(Debug)]
pub enum Llega {
    Lista(Result<(Vec<Hallado>, Option<String>), String>),
    Uno(usize, Result<Traido, String>),
    /// A qué hora van los que había puestos, y la copia si hizo falta.
    Ajustados(Result<(Ajuste, Option<PathBuf>), String>),
}

/// Unos subtítulos que ya están junto al vídeo.
#[derive(Clone, Debug)]
pub struct Traido {
    ruta: PathBuf,
    /// De qué vídeo son: entre tanto se ha podido pasar a otro.
    video: PathBuf,
    quedan: Option<u64>,
    /// Lo que hubo que hacerles. Sin nada, no se pudo saber.
    ajuste: Option<Ajuste>,
    exactos: bool,
}

/// Los sitios en los que se puede buscar ahora.
pub fn sitios(s: &State) -> Vec<Sitio> {
    let con_cuenta = |sitio: &Sitio| cuentas::lista(s, *sitio);
    Sitio::DE_SUBTITULOS
        .into_iter()
        .filter(con_cuenta)
        .collect()
}

/// Con qué se sale a buscar.
struct Fuera {
    red: HastaLoPrivado,
    cuentas: Cuentas,
}

impl Fuera {
    /// Con una VPN elegida, solo por ella.
    fn de(s: &State) -> Self {
        Self {
            red: s
                .entorno
                .infra()
                .directa(subtitulos::PLAZO, Some(subtitulos::MAX_LISTA)),
            cuentas: s.entorno.cuentas(),
        }
    }
}

/// ¿Hay alguna web en la que buscarlos? Sin ninguna, el panel ofrece los de otro archivo y sacarlos del sonido.
pub const fn hay_sitios() -> bool {
    !Sitio::DE_SUBTITULOS.is_empty()
}

/// Cómo se llama lo que se abre con el botón.
pub fn titulo() -> &'static str {
    if hay_sitios() {
        t!("Buscar subtítulos")
    } else {
        t!("Poner subtítulos")
    }
}

/// Lo que se ve está en el disco: hay dónde dejarlos.
pub fn se_puede(v: &Viendo) -> bool {
    // Con una imagen de muestra no hay archivo, y se enseña como si lo hubiera.
    let esta = v.en_disco().is_some() || v.muestra.is_some();
    !v.de_audio && v.en_linea.is_none() && v.disco().is_none() && esta
}

/// No trae ninguno y se le pueden buscar. En la tele, los que se pongan aquí no llegan.
pub fn hace_falta(v: &Viendo) -> bool {
    v.tele.is_none() && v.enviable() && v.de(Tipo::Subtitulos).next().is_none() && se_puede(v)
}

/// Abre el panel y busca, si hay dónde.
pub fn abrir(s: &mut State) {
    let Some(v) = s.viendo.as_mut().filter(|v| se_puede(v)) else {
        return;
    };
    v.lista = None;
    let titulo = titulo_de(&v.ruta).0;
    crate::lengua::preguntar(s);
    s.cine.recoger();
    s.cine.traer = Traer {
        titulo: TextEdit::new(titulo),
        ..Traer::default()
    };
    s.cine.panel = Some(Panel::Traer);
    if !sitios(s).is_empty() {
        buscar(s);
    }
}

/// Cómo se llama la obra y de qué año es: «Metropolis (1927)» son las dos cosas.
fn titulo_de(ruta: &Path) -> (String, Option<u16>) {
    let entero = continuar::identificar(ruta).titulo.clone();
    let suelto = entero
        .strip_suffix(')')
        .and_then(|t| t.rsplit_once(" ("))
        .and_then(|(t, año)| Some((t.to_owned(), año.parse().ok()?)));
    suelto.map_or((entero, None), |(t, año)| (t, Some(año)))
}

fn episodio_de(ruta: &Path) -> Option<(u32, u32)> {
    match continuar::identificar(ruta).parte? {
        Numero::Episodios {
            temporada, desde, ..
        } => Some((temporada, desde)),
        // Los de una serie numerada de corrido van todos en la primera temporada.
        Numero::Absoluto { desde, .. } => Some((1, desde)),
        _ => None,
    }
}

/// En qué idiomas se busca, por orden: en el que se haya elegido en el panel; si no, el de los subtítulos que suele
/// poner la persona, los de su Mac y el inglés, en el que hay para casi todo.
pub fn idiomas(s: &State) -> Vec<String> {
    if let Some(elegido) = &s.preferencias.cine.buscar_en {
        return vec![elegido.clone()];
    }
    los_suyos(s)
}

fn los_suyos(s: &State) -> Vec<String> {
    let del_mac: Vec<&'static str> = s.cine.idiomas.a_secas().collect();
    let mut suyos: Vec<String> = Vec::new();
    for i in como::idioma_habitual(s, &del_mac)
        .into_iter()
        .chain(del_mac)
        .chain(["en"])
    {
        if !suyos.iter().any(|x| x == i) {
            suyos.push(i.to_owned());
        }
    }
    suyos
}

/// «español, inglés y sueco»: en los que se busca.
pub fn en_cuales(idiomas: &[String]) -> String {
    let nombres: Vec<String> = idiomas.iter().map(|i| idioma_en_frase(i)).collect();
    formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>())
}

/// El menú para buscar en otro idioma. Se recuerda, y se vuelve a buscar.
pub fn elegir_idioma(s: &mut State, donde: impl Into<PopupAnchor>, tx: &mut Tx) {
    const IDIOMA: &str = "idioma:";
    let elegido = s.preferencias.cine.buscar_en.clone();
    let mios = tf!("Los míos: {}", en_cuales(&los_suyos(s)));
    let uno = |(codigo, nombre): (&str, String)| {
        Linea::nueva(format!("{IDIOMA}{codigo}"), nombre)
            .marcada(elegido.as_deref() == Some(codigo))
    };
    let hoja = Hoja::con_grupos(vec![
        vec![Linea::nueva(IDIOMA, mios).marcada(elegido.is_none())],
        para_buscar().into_iter().map(uno).collect(),
    ]);
    menus::abrir_hoja(s, hoja, donde, tx, |s: &mut State, elegido, _| {
        if let Some(codigo) = elegido.strip_prefix(IDIOMA) {
            buscar_en(s, (!codigo.is_empty()).then(|| codigo.to_owned()));
        }
    });
}

fn buscar_en(s: &mut State, idioma: Option<String>) {
    crate::runtime::preferir(s, |p| p.cine.buscar_en = idioma);
    buscar(s);
}

fn pedido(ruta: &Path, titulo: Option<&str>, idiomas: Vec<String>) -> Pedido {
    let (suyo, año) = titulo_de(ruta);
    let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let titulo = titulo.map_or(suyo.as_str(), str::trim);
    Pedido {
        // Si se ha corregido, el año de antes puede ser de otra.
        año: año.filter(|_| titulo == suyo),
        titulo: titulo.to_owned(),
        episodio: episodio_de(ruta),
        huella: None,
        nombre: nombre.into_owned(),
        idiomas,
    }
}

/// Busca con lo que haya escrito.
pub fn buscar(s: &mut State) {
    let sitios = sitios(s);
    let Some(v) = s.viendo.as_ref().filter(|v| se_puede(v)) else {
        return;
    };
    let titulo = s.cine.traer.titulo.text.trim().to_owned();
    if titulo.is_empty() || sitios.is_empty() {
        return;
    }
    let mut pedido = pedido(&v.ruta, Some(&titulo), idiomas(s));
    // De uno a medio bajar aún no se puede saber cuál es.
    let entero = entero(v).then(|| v.en_disco()).flatten();
    let pide = s.entorno.numero();
    let t = &mut s.cine.traer;
    t.pide = pide;
    t.estado = Estado::Buscando;
    (t.trayendo, t.fallo) = (None, None);
    t.traidos.clear();
    let (fuera, buzon) = (Fuera::de(s), s.entorno.buzon());
    s.entorno.lanzar(async move {
        if let Some(video) = entero {
            let huella = tokio::task::spawn_blocking(move || ajuste::huella(&video)).await;
            pedido.huella = huella.ok().and_then(Result::ok);
        }
        let fin = preguntar(&fuera, &sitios, &pedido).await;
        buzon.enviar(Evento::Cine(Noticia::Traer(pide, Llega::Lista(fin))));
    });
}

pub(super) fn entero(v: &Viendo) -> bool {
    let este = v.archivos.iter().find(|a| a.indice == v.indice);
    este.is_some_and(|a| a.bajado >= a.tamano)
}

/// Pregunta a todos a la vez. Con que conteste uno, vale.
async fn preguntar(
    fuera: &Fuera,
    sitios: &[Sitio],
    pedido: &Pedido,
) -> Result<(Vec<Hallado>, Option<String>), String> {
    let uno = async |sitio: Sitio| {
        let clave = fuera
            .cuentas
            .clave_de(sitio)
            .ok_or_else(|| tf!("Falta tu clave de {}", sitio.nombre()))?;
        subtitulos::buscar(&fuera.red, sitio, &clave, pedido).await
    };
    let quizas = async |i: usize| match sitios.get(i) {
        Some(sitio) => Some(uno(*sitio).await),
        None => None,
    };
    let (a, b) = tokio::join!(quizas(0), quizas(1));
    let (mut listas, mut fallos) = (Vec::new(), Vec::new());
    for r in [a, b].into_iter().flatten() {
        match r {
            Ok(lista) => listas.push(lista),
            Err(motivo) => fallos.push(motivo),
        }
    }
    let fallo = (!fallos.is_empty()).then(|| fallos.join(". "));
    match (listas.is_empty(), fallo) {
        (true, Some(fallo)) => Err(fallo),
        (_, fallo) => Ok((subtitulos::juntar(listas, pedido), fallo)),
    }
}

/// Trae uno y lo pone.
pub fn traer(s: &mut State, i: usize) {
    let Some(v) = s.viendo.as_ref().filter(|v| se_puede(v)) else {
        return;
    };
    let t = &s.cine.traer;
    let Estado::Hay(lista, _) = &t.estado else {
        return;
    };
    let (Some(suyo), None) = (lista.get(i).cloned(), t.trayendo) else {
        return;
    };
    let Some(video) = v.en_disco() else { return };
    let (episodio, entero) = (episodio_de(&v.ruta), entero(v));
    let pide = t.pide;
    let t = &mut s.cine.traer;
    (t.trayendo, t.fallo) = (Some(i), None);
    let (fuera, buzon) = (Fuera::de(s), s.entorno.buzon());
    let componentes = s.entorno.componentes().filter(|_| entero).cloned();
    s.entorno.lanzar(async move {
        let fin = uno(&fuera, &suyo, &video, episodio, componentes.as_ref(), true).await;
        buzon.enviar(Evento::Cine(Noticia::Traer(pide, Llega::Uno(i, fin))));
    });
}

/// Baja unos, los pone a su hora si no son de este mismo archivo y los deja junto al vídeo.
async fn uno(
    fuera: &Fuera,
    h: &Hallado,
    video: &Path,
    episodio: Option<(u32, u32)>,
    componentes: Option<&GestorComponentes>,
    prisa: bool,
) -> Result<Traido, String> {
    let clave = fuera
        .cuentas
        .clave_de(h.sitio)
        .ok_or_else(|| tf!("Falta tu clave de {}", h.sitio.nombre()))?;
    let bajado = subtitulos::bajar(&fuera.red, &clave, h, episodio).await?;
    let mut texto = bajado.texto;
    let mut ajuste = None;
    // Por esto no se baja nada: sin el conversor, van como vengan.
    let con_que = componentes
        .filter(|c| !h.exactos && !h.forzados && c.detectar(Componente::Conversor).is_some());
    if let Some(c) = con_que {
        ajuste = ajuste::buscar(video, &texto, c, prisa).await.ok().flatten();
        if let Some(a) = ajuste.filter(|a| !a.nada()) {
            texto = ajuste::mover(&texto, a);
        }
    }
    let (suyo, idioma, extension) = (video.to_owned(), h.idioma.clone(), bajado.extension);
    let guardado = tokio::task::spawn_blocking(move || {
        ajuste::guardar_al_lado(&suyo, &idioma, extension, &texto)
    })
    .await
    .diciendo("subtítulos", t!("No se han podido guardar"))?;
    Ok(Traido {
        ruta: guardado.map_err(|e| {
            tf!(
                "No se han podido guardar junto al vídeo: {}",
                undaload_engines::fallos::en_frase(e)
            )
        })?,
        video: video.to_owned(),
        quedan: bajado.quedan,
        ajuste,
        exactos: h.exactos,
    })
}

/// El archivo de los subtítulos puestos, si van sueltos y se pueden comparar con el sonido.
fn los_puestos(v: &Viendo) -> Option<PathBuf> {
    let puesta = v.de(Tipo::Subtitulos).find(|p| p.puesta && !p.segunda)?;
    let url = puesta.origen.as_deref()?;
    let m = v.material.as_ref()?;
    let (emision, _) = m.subtitulos.iter().find(|(e, _)| e.url() == url)?;
    emision.origen().ruta()
}

/// Los que hay puestos se pueden poner a su hora: van sueltos y el vídeo está entero.
pub fn se_ajustan(s: &State, v: &Viendo) -> bool {
    let conversor = |c: &GestorComponentes| c.detectar(Componente::Conversor).is_some();
    se_puede(v)
        && entero(v)
        && los_puestos(v).is_some()
        && s.entorno.componentes().is_some_and(conversor)
}

/// Compara los que hay puestos con el sonido y los pone a su hora. El archivo de la persona no se toca.
pub fn ajustar(s: &mut State) {
    /// Más no son subtítulos.
    const TOPE: u64 = 4 * 1024 * 1024;
    let componentes = s.entorno.componentes().cloned();
    let (buzon, numero) = (s.entorno.buzon(), s.viendo.as_ref().map(|v| v.numero));
    let Some(v) = &mut s.viendo else { return };
    let (Some(suyos), Some(video), Some(componentes), Some(numero)) =
        (los_puestos(v), v.en_disco(), componentes, numero)
    else {
        return;
    };
    v.lista = None;
    v.decir(t!("Comparando los subtítulos con el sonido"));
    s.entorno.lanzar(async move {
        let fin = async {
            let ruta = suyos.clone();
            let texto = tokio::task::spawn_blocking(move || {
                let datos = ruta.symlink_metadata().ok()?;
                let vale = datos.is_file() && datos.len() <= TOPE;
                vale.then(|| std::fs::read(&ruta).ok()).flatten()
            })
            .await
            .ok()
            .flatten()
            .ok_or(t!("No se han podido leer esos subtítulos"))?;
            let (texto, extension) = subtitulos::comprobar(&texto)
                .diciendo("subtítulos", t!("Esos subtítulos no se entienden"))?;
            let ajuste = ajuste::buscar(&video, &texto, &componentes, true)
                .await
                .diciendo("subtítulos", t!("No se ha podido escuchar el vídeo"))?
                .ok_or(t!("No se sabe a qué hora van: quizá no son de este vídeo"))?;
            if ajuste.ritmo == 1.0 {
                return Ok::<_, String>((ajuste, None));
            }
            // Van a otra velocidad: con moverlos no basta, y se hace una copia.
            let nuevo = ajuste::mover(&texto, ajuste);
            let copia = tokio::task::spawn_blocking(move || {
                ajuste::guardar_al_lado(&video, "ajustados", extension, &nuevo)
            })
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(t!("No se ha podido guardar la copia ajustada"))?;
            Ok((ajuste, Some(copia)))
        }
        .await;
        buzon.enviar(Evento::Cine(Noticia::Traer(numero, Llega::Ajustados(fin))));
    });
}

/// Ya se sabe a qué hora van los que había puestos.
fn ajustados(s: &mut State, numero: u64, fin: Result<(Ajuste, Option<PathBuf>), String>) {
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    match fin {
        Err(motivo) => v.decir(motivo),
        Ok((_, Some(copia))) => {
            let video = v.en_disco().unwrap_or_default();
            super::subtitulos::poner_ya(
                s,
                &video,
                &copia,
                t!("Subtítulos ajustados: iban a otra velocidad").into(),
            );
        }
        Ok((a, None)) => {
            // Lo que se compara es el archivo: el retraso que hubiera puesto se cambia por el bueno.
            let falta = if a.nada() { 0.0 } else { a.segundos } - v.retraso;
            super::mover_subtitulos(s, falta);
            if let Some(v) = &mut s.viendo {
                v.decir(if a.nada() {
                    t!("Los subtítulos ya iban a su hora").to_owned()
                } else {
                    tf!(
                        "Subtítulos ajustados: salen {}",
                        super::retraso_escrito(v.retraso)
                    )
                });
            }
        }
    }
}

/// Lo que se dice al ponerlos.
fn dicho(t: &Traido) -> String {
    match t.ajuste {
        _ if t.exactos => t!("Subtítulos puestos: son de este mismo archivo").to_owned(),
        None => t!("Subtítulos puestos. Si no van a su hora, con Z y X se mueven").to_owned(),
        Some(a) if a.nada() => t!("Subtítulos puestos: ya iban a su hora").to_owned(),
        Some(a) if a.ritmo != 1.0 => {
            t!("Subtítulos puestos y ajustados: iban a otra velocidad").to_owned()
        }
        Some(a) => tf!(
            "Subtítulos puestos y ajustados: iban {} s {}",
            formato::decimal((a.segundos.abs() * 10.0).round() / 10.0),
            if a.segundos > 0.0 {
                t!("antes")
            } else {
                t!("tarde")
            }
        ),
    }
}

/// Ha llegado algo de lo que se pidió. Si entre tanto se ha pedido otra cosa, solo cuenta lo que ya está en el disco.
pub(super) fn recibir(s: &mut State, pide: u64, llega: Llega) {
    let suya = s.cine.traer.pide == pide;
    match llega {
        Llega::Ajustados(fin) => ajustados(s, pide, fin),
        Llega::Lista(_) if !suya => {}
        Llega::Lista(Ok((lista, fallo))) => s.cine.traer.estado = Estado::Hay(lista, fallo),
        Llega::Lista(Err(motivo)) => s.cine.traer.estado = Estado::Fallo(motivo),
        Llega::Uno(i, fin) => {
            if suya {
                let t = &mut s.cine.traer;
                t.trayendo = None;
                match &fin {
                    Ok(x) => {
                        t.traidos.push(i);
                        t.quedan = x.quedan.or(t.quedan);
                    }
                    Err(motivo) => t.fallo = Some(motivo.clone()),
                }
            }
            match fin {
                Ok(x) => super::subtitulos::poner_ya(s, &x.video, &x.ruta, dicho(&x)),
                Err(motivo) if s.cine.panel != Some(Panel::Traer) => {
                    s.avisar(Tono::Mal(Sujeto::puesto(s)), motivo)
                }
                Err(_) => {}
            }
        }
    }
}

/// ¿Se le buscan solos? Con una VPN o un proxy elegidos no se pide nada que no se haya pedido, como con las letras.
fn solos(s: &State, id: &str) -> bool {
    let puede = s.preferencias.cine.subtitulos_solos && !s.preferencias.sale_por_algo();
    puede && !sitios(s).is_empty() && se_sigue(s, id)
}

/// Ha llegado y está limpio algo que se sigue: si no trae subtítulos en el idioma de la persona, se le buscan.
pub(crate) fn al_llegar(s: &State, id: &str) {
    let sitios = sitios(s);
    if !solos(s, id) {
        return;
    }
    let Some(f) = s.fila_por_id(id).filter(|f| f.terminada()) else {
        return;
    };
    let suyo = crate::descarga::lo_suyo(s, &f);
    let componentes = s
        .entorno
        .componentes()
        .filter(|c| c.detectar(Componente::Conversor).is_some())
        .cloned();
    // Sin poder mirar lo que ya trae, se bajarían de más.
    let (Some(componentes), false) = (componentes, suyo.is_empty()) else {
        return;
    };
    let fuera = Fuera::de(s);
    let Some(idioma) = los_suyos(s).into_iter().next() else {
        return;
    };
    s.entorno.lanzar(async move {
        let videos = tokio::task::spawn_blocking(move || {
            let mut hay = crate::visor::recorrer(&suyo, 3);
            hay.retain(|(r, _)| es_video(r) && !super::seguir::es_muestra(r));
            hay.into_iter()
                .map(|(r, _)| r)
                .take(DE_UNA_VEZ)
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        for video in videos {
            if let Err(motivo) = solo(&fuera, &sitios, &video, &idioma, &componentes).await {
                undaload_sistema::diario::anotar("subtítulos de lo que se sigue", motivo);
                // El tope de hoy, o la clave: con los demás pasaría lo mismo.
                return;
            }
        }
    });
}

async fn solo(
    fuera: &Fuera,
    sitios: &[Sitio],
    video: &Path,
    idioma: &str,
    componentes: &GestorComponentes,
) -> Result<(), String> {
    let trae = undaload_engines::tecnica::mirar(video, componentes).await;
    let en_el_suyo =
        |i: &Option<String>| i.as_deref().and_then(super::idiomas::codigo) == Some(idioma);
    let sobra = trae.is_ok_and(|t| {
        t.textos.iter().any(|x| en_el_suyo(&x.idioma))
            || t.sonidos.iter().any(|x| en_el_suyo(&x.idioma))
    });
    if sobra || super::subtitulos::hay_en(video, idioma) {
        return Ok(());
    }
    let mut pedido = pedido(video, None, vec![idioma.to_owned()]);
    pedido.huella = ajuste::huella(video).ok();
    let (lista, _) = preguntar(fuera, sitios, &pedido).await?;
    // Sin nadie mirando, solo los que son de fiar.
    let Some(mejor) = lista.iter().find(|h| !h.automaticos && !h.forzados) else {
        return Ok(());
    };
    uno(
        fuera,
        mejor,
        video,
        pedido.episodio,
        Some(componentes),
        false,
    )
    .await
    .map(drop)
}

/// ¿Hay dónde buscar?
///
/// # Errors
/// Qué falta para que lo haya.
pub(crate) fn hay_donde(s: &State) -> Result<(), String> {
    if sitios(s).is_empty() {
        return Err(
            "Aún no hay ninguna web en la que buscar subtítulos. Al verlo, la persona puede poner los de otro archivo o \
             sacarlos del sonido, que lo hace macOS sin que nada salga del Mac."
                .to_owned(),
        );
    }
    Ok(())
}

/// Con qué título se preguntaría por los de este archivo: es lo que sale de este Mac.
pub(crate) fn lo_que_se_pregunta(ruta: &Path) -> String {
    titulo_de(ruta).0
}

/// Busca los de un vídeo que está en el disco, los ajusta y los deja junto a él, sin abrirlo. `ruta` puede ser
/// la carpeta de una descarga: entonces, los de su vídeo mayor.
///
/// # Errors
/// Si no hay dónde buscar.
pub(crate) fn para_un_archivo(
    s: &State,
    ruta: PathBuf,
    idioma: String,
) -> Result<impl Future<Output = Result<String, String>> + Send + 'static, String> {
    hay_donde(s)?;
    let (fuera, sitios) = (Fuera::de(s), sitios(s));
    let componentes = s.entorno.componentes().cloned();
    Ok(async move {
        let video = tokio::task::spawn_blocking(move || {
            let mut hay = crate::visor::recorrer(&[ruta], 3);
            hay.retain(|(r, _)| es_video(r) && !super::seguir::es_muestra(r));
            hay.into_iter().max_by_key(|(_, m)| m.len()).map(|(r, _)| r)
        })
        .await
        .ok()
        .flatten()
        .ok_or(t!("Ahí no hay ningún vídeo."))?;
        let mut pedido = pedido(&video, None, vec![idioma.clone()]);
        pedido.huella = ajuste::huella(&video).ok();
        let (lista, _) = preguntar(&fuera, &sitios, &pedido).await?;
        let mejor = lista
            .iter()
            .filter(|h| h.idioma == idioma && !h.forzados)
            .min_by_key(|h| h.automaticos)
            .ok_or(t!("No hay subtítulos en ese idioma para este vídeo."))?;
        let puestos = uno(
            &fuera,
            mejor,
            &video,
            pedido.episodio,
            componentes.as_ref(),
            true,
        )
        .await?;
        Ok(match puestos.ajuste {
            Some(_) => t!("Encontrados, puestos a su hora y guardados junto al vídeo."),
            None if puestos.exactos => t!("Encontrados y guardados junto al vídeo: son de este mismo archivo."),
            None => t!("Encontrados y guardados junto al vídeo, pero no se ha podido comprobar si van a su hora."),
        }
        .to_owned())
    })
}

/// La descarga es de algo que se sigue.
fn se_sigue(s: &State, id: &str) -> bool {
    let registro = crate::seguidos::abrir(&s.entorno.seguidos);
    registro.episodios.values().any(|e| {
        let suya = |c: &crate::seguidos::Copia| c.id.as_deref() == Some(id);
        e.copia.as_ref().is_some_and(suya)
            || matches!(&e.mejora, crate::seguidos::Mejora::EnCurso(c) if suya(c))
    })
}

/// Lo que se dice de unos: de dónde son y qué tienen de particular.
pub fn detalle(h: &Hallado) -> String {
    let mut partes = Vec::new();
    if h.exactos {
        partes.push(t!("De este mismo archivo").to_owned());
    }
    if h.de_america {
        partes.push(t!("Español de América").to_owned());
    }
    if h.para_sordos {
        partes.push(t!("Para personas sordas").to_owned());
    }
    if h.forzados {
        partes.push(t!("Solo lo que va en otro idioma").to_owned());
    }
    if h.automaticos {
        partes.push(t!("Traducción automática").to_owned());
    }
    if h.paquete {
        partes.push(t!("De la temporada entera").to_owned());
    }
    partes.push(h.sitio.nombre().to_owned());
    partes.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_busca_por_la_obra_y_no_por_el_nombre_del_archivo() {
        let p = pedido(
            Path::new("Metropolis.1927.1080p.BluRay.x264-GRUPO.mkv"),
            None,
            Vec::new(),
        );
        assert_eq!(
            (p.titulo.as_str(), p.año, p.episodio),
            ("Metropolis", Some(1927), None)
        );
        let p = pedido(Path::new("Pioneer.One.S01E02.720p.mkv"), None, Vec::new());
        assert_eq!(
            (p.titulo.as_str(), p.episodio),
            ("Pioneer One", Some((1, 2)))
        );
        // Corregido a mano, el año del nombre ya no vale.
        let p = pedido(
            Path::new("Metropolis.1927.mkv"),
            Some("Metrópolis restaurada"),
            Vec::new(),
        );
        assert_eq!(p.año, None);
    }

    #[test]
    fn se_piden_en_los_idiomas_de_la_persona_y_el_que_elija_se_recuerda() {
        let mut s = State::default();
        assert_eq!(idiomas(&s), ["es", "en"]);
        s.cine.idiomas = super::super::Mios::de(&["sv-SE".into(), "en-US".into(), "fr-FR".into()]);
        assert_eq!(idiomas(&s), ["sv", "en", "fr"]);
        // En dos de tres obras se pusieron en danés: es lo que suele.
        for (obra, idioma) in [("a", "dan"), ("b", "da"), ("c", "fr")] {
            let suyos = serde_json::json!({"subtitulos": {"Con": {"idioma": idioma}}});
            let como = serde_json::from_value(suyos).expect("se lee");
            s.como_se_ve.insert(obra.into(), como);
        }
        assert_eq!(idiomas(&s), ["da", "sv", "en", "fr"]);
        assert_eq!(en_cuales(&idiomas(&s)), "danés, sueco, inglés y francés");
        buscar_en(&mut s, Some("fi".into()));
        assert_eq!(idiomas(&s), ["fi"]);
        let guardado = serde_json::to_string(&s.preferencias.cine).expect("escribir");
        let vuelve: super::super::cine::Gustos = serde_json::from_str(&guardado).expect("leer");
        assert_eq!(vuelve.buscar_en.as_deref(), Some("fi"));
        buscar_en(&mut s, None);
        assert_eq!(idiomas(&s)[0], "da");
    }

    #[test]
    fn se_dice_lo_que_se_les_ha_hecho() {
        let con = |ajuste, exactos| {
            dicho(&Traido {
                ruta: PathBuf::new(),
                video: PathBuf::new(),
                quedan: None,
                ajuste,
                exactos,
            })
        };
        let a = |ritmo, segundos| Some(Ajuste { ritmo, segundos });
        assert!(con(None, true).contains("este mismo archivo"));
        assert!(con(a(1.0, -7.3), false).ends_with("iban 7,3 s tarde"));
        assert!(con(a(1.0, 2.0), false).ends_with("iban 2 s antes"));
        assert!(con(a(1.0, 0.05), false).ends_with("a su hora"));
        assert!(con(None, false).contains("Z y X"));
    }

    #[test]
    fn lo_que_llega_tarde_no_pisa_otra_busqueda() {
        let mut s = State::default();
        s.cine.traer.pide = 2;
        s.cine.traer.estado = Estado::Buscando;
        recibir(&mut s, 1, Llega::Lista(Err("viejo".into())));
        assert!(matches!(s.cine.traer.estado, Estado::Buscando));
        recibir(&mut s, 2, Llega::Lista(Ok((Vec::new(), None))));
        assert!(matches!(&s.cine.traer.estado, Estado::Hay(l, None) if l.is_empty()));
    }
}
