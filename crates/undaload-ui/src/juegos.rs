//! Juegos: lo que se pregunta a cada fuente cuando se buscan juegos y el escaparate que se ve antes de
//! buscar nada, con los regalos de las tiendas y las aventuras que se abren desde aquí.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use undaload_engines::fallos::Diciendo as _;
use undaload_sources::abierto::{self, Proyecto, Version};
use undaload_sources::adaptadores::{self, tiendas};
use undaload_sources::category::Category;
use undaload_sources::homebrew;
use undaload_sources::idioma::Idioma;
use undaload_sources::juego::{Encaje, Juego, Permiso};
use undaload_sources::source::SourceKind;

use crate::consultor::{self, COMPROBACION, InfraRed, SATURADA, pedir};
use crate::embudo::Lote;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Resultado, State};

/// Proyectos a los que se les mira la última versión en una búsqueda. GitHub contesta sesenta preguntas
/// por hora a quien no tiene cuenta.
const CANDIDATOS: usize = 5;

/// Lo que se espera antes de volver a mirar los regalos.
const FRESCO: Duration = Duration::from_secs(60 * 60);

/// La versión mayor de este macOS; se mira una vez.
static MACOS: OnceLock<Option<u32>> = OnceLock::new();

async fn macos() -> Option<u32> {
    if let Some(sabida) = MACOS.get() {
        return *sabida;
    }
    let version = tokio::task::spawn_blocking(undaload_sistema::detectar_version)
        .await
        .ok()
        .flatten()
        .map(|v| v.mayor);
    *MACOS.get_or_init(|| version)
}

/// Pregunta por juegos a una fuente que necesita más de una respuesta para saber si lo suyo sirve;
/// `None` si no es una de ellas.
pub(crate) async fn consultar(
    kind: SourceKind,
    texto: &str,
    infra: &InfraRed,
) -> Option<Result<Vec<Resultado>, String>> {
    match kind {
        SourceKind::GitHub | SourceKind::GitLab => Some(de_forja(kind, texto, infra).await),
        SourceKind::Homebrew => Some(de_homebrew(texto, infra).await),
        SourceKind::HomebrewHub => Some(de_homebrew_hub(texto, infra).await),
        SourceKind::MsxDev => Some(de_msxdev(texto, infra).await),
        SourceKind::Mame => Some(de_mame(texto)),
        SourceKind::Aventuras if texto.is_empty() => Some(Ok(para_jugar(infra).await)),
        SourceKind::Aventuras => Some(de_aventuras(texto, infra).await),
        SourceKind::Tiendas => Some(regalos(texto, infra).await),
        _ => None,
    }
}

async fn de_homebrew_hub(texto: &str, infra: &InfraRed) -> Result<Vec<Resultado>, String> {
    let cliente = infra
        .cliente(SourceKind::HomebrewHub)
        .ok_or(t!("Homebrew Hub no se puede consultar ahora"))?;
    let body = consultor::pedir(&cliente, &ruta_homebrew_hub(texto))
        .await
        .map_err(sin_cupo)?;
    let hits = adaptadores::parsear_juegos(SourceKind::HomebrewHub, &body, texto)
        .ok_or(t!("Ahora no se puede buscar en Homebrew Hub"))?
        .diciendo("juegos", t!("Homebrew Hub: su respuesta no se entiende"))?;
    Ok(hits.into_iter().map(consultor::de_juego).collect())
}

pub(crate) fn ruta_homebrew_hub(texto: &str) -> String {
    let q = undaload_sources::magnet::encode_component(texto);
    format!("/api/search?title={q}&type=homebrew&page=1&page_elements=10")
}

pub(crate) const fn ruta_msxdev() -> &'static str {
    "/wp-json/wp/v2/pages?search=MSXdev&per_page=20&orderby=modified&order=desc"
}

async fn de_msxdev(texto: &str, infra: &InfraRed) -> Result<Vec<Resultado>, String> {
    let cliente = infra
        .cliente(SourceKind::MsxDev)
        .ok_or(t!("MSXdev no se puede consultar ahora"))?;
    let body = consultor::pedir(&cliente, ruta_msxdev())
        .await
        .map_err(sin_cupo)?;
    let mut hits = adaptadores::parsear_juegos(SourceKind::MsxDev, &body, texto)
        .ok_or(t!("Ahora no se puede buscar en MSXdev"))?
        .diciendo("juegos", t!("MSXdev: su respuesta no se entiende"))?;
    if hits.is_empty() {
        for variante in consultor::variantes_en_ingles(texto, Some(Category::Games), infra).await {
            hits = adaptadores::parsear_juegos(SourceKind::MsxDev, &body, &variante)
                .ok_or(t!("Ahora no se puede buscar en MSXdev"))?
                .diciendo("juegos", t!("MSXdev: su respuesta no se entiende"))?;
            if !hits.is_empty() {
                break;
            }
        }
    }
    Ok(hits.into_iter().map(consultor::de_juego).collect())
}

fn de_mame(texto: &str) -> Result<Vec<Resultado>, String> {
    let hits = adaptadores::parsear_juegos(SourceKind::Mame, "", texto)
        .ok_or(t!("Ahora no se puede buscar en MAME"))?
        .diciendo("juegos", t!("MAME: su catálogo no se entiende"))?;
    Ok(hits.into_iter().map(consultor::de_juego).collect())
}

/// Un proyecto con una versión que se puede bajar en este Mac.
fn con_version(p: Proyecto, version: &Version) -> Option<Resultado> {
    let archivo = abierto::para_este_mac(&p, version).or(abierto::para_mac_intel(&p, version))?;
    let tamano = archivo.tamano;
    let juego = Juego {
        permiso: p.licencia.clone().map_or(Permiso::NoConsta, |l| {
            Permiso::Dado(tf!("{l} (el programa)"))
        }),
        encaje: Encaje::SegunSuAutor,
        ..Juego::default()
    };
    let mut r = consultor::de_proyecto(p);
    r.hit.category = Category::Games;
    r.hit.size = tamano;
    r.juego = Some(juego);
    Some(r)
}

/// Los juegos de GitHub o GitLab que publican una versión para Mac y dicen su licencia. Lo que no la
/// tiene no se enseña: «compílalo tú» no es un juego que se pueda jugar.
async fn de_forja(
    kind: SourceKind,
    texto: &str,
    infra: &InfraRed,
) -> Result<Vec<Resultado>, String> {
    let cliente = infra
        .cliente(kind)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    let cuerpo = pedir(&cliente, &abierto::ruta_busqueda(kind, texto))
        .await
        .map_err(sin_cupo)?;
    let candidatos = abierto::parse_juegos(kind, &cuerpo, texto)
        .diciendo("juegos", t!("La fuente respondió algo que no se entiende"))?;
    let (mut juegos, mut fallo, mut adelantado) = (Vec::new(), None, false);
    let ajenos = candidatos.into_iter();
    for mut p in ajenos.take(CANDIDATOS) {
        if kind == SourceKind::GitLab {
            match pedir(&cliente, &abierto::ruta_licencia(&p)).await {
                Ok(ficha) => p.licencia = abierto::parse_licencia(&ficha),
                Err(e) => fallo = Some(sin_cupo(e)),
            }
            if p.licencia.is_none() {
                continue;
            }
        }
        match consultor::version_con(&cliente, &p, infra).await {
            // De cada uno hay que preguntar su versión: el primero no espera a los demás.
            Ok(Some(version)) => {
                if let Some(juego) = con_version(p, &version) {
                    let mut parte = Lote::default();
                    parte.libro.de(kind).llegaron = 1;
                    parte.resultados.push(juego);
                    match consultor::adelantar(parte) {
                        Some(suya) => juegos.extend(suya.resultados),
                        None => adelantado = true,
                    }
                }
            }
            Ok(None) => {}
            Err(e) => {
                let e = sin_cupo(e);
                let agotada = e == SATURADA
                    || e.strip_prefix(SATURADA)
                        .is_some_and(|resto| resto.starts_with(';'));
                fallo = Some(e);
                // Las demás contestarían lo mismo.
                if agotada {
                    break;
                }
            }
        }
    }
    match fallo {
        Some(e) if juegos.is_empty() && !adelantado => Err(e),
        _ => Ok(juegos),
    }
}

/// Estas dos no piden comprobaciones a nadie: un «no pasas» es que se ha agotado el cupo de la hora.
pub(crate) fn sin_cupo(motivo: String) -> String {
    if motivo == COMPROBACION {
        SATURADA.to_owned()
    } else {
        motivo
    }
}

async fn de_homebrew(texto: &str, infra: &InfraRed) -> Result<Vec<Resultado>, String> {
    let cliente = infra
        .cliente(SourceKind::Homebrew)
        .ok_or(t!("Esta fuente no se puede consultar"))?;
    let macos = macos().await;
    let (mut juegos, mut fallo) = (Vec::new(), None);
    for ruta in homebrew::rutas_de_juegos(texto) {
        match pedir(&cliente, &ruta).await {
            Ok(cuerpo) => juegos.extend(de_cask(&cuerpo, macos)),
            Err(e) => fallo = Some(e),
        }
    }
    match fallo {
        Some(e) if juegos.is_empty() => Err(e),
        _ => Ok(juegos),
    }
}

/// El juego de una ficha de Homebrew, si se puede instalar.
fn de_cask(cuerpo: &str, macos: Option<u32>) -> Option<Resultado> {
    let p = abierto::parse_busqueda(SourceKind::Homebrew, cuerpo)
        .ok()?
        .pop()?;
    let version = abierto::parse_version(&p, cuerpo).ok()??;
    let (genero, graficos) = homebrew::de_juego(&p.id)?;
    let mut r = con_version(p, &version)?;
    if let Some(j) = &mut r.juego {
        j.genero = Some(genero.to_owned());
        j.temas = vec![t!("juego libre").to_owned()];
        j.graficos = graficos.map(str::to_owned);
        j.encaje = homebrew::encaje(cuerpo, macos);
    }
    Some(r)
}

/// Que funcionen aquí depende de `ScummVM`, y eso lo dice su ficha.
async fn con_su_encaje(juegos: &mut [Resultado], infra: &InfraRed) {
    if !juegos.is_empty()
        && let Some(cliente) = infra.cliente(SourceKind::Homebrew)
        && let Ok(ficha) = pedir(&cliente, &abierto::ruta_version(&homebrew::motor_scummvm())).await
    {
        let encaje = homebrew::encaje(&ficha, macos().await);
        for j in juegos.iter_mut().filter_map(|r| r.juego.as_mut()) {
            j.encaje = encaje;
        }
    }
}

/// Las de la lista propia que no trae ya otra fuente.
async fn de_aventuras(texto: &str, infra: &InfraRed) -> Result<Vec<Resultado>, String> {
    let hits =
        adaptadores::parsear_juegos(SourceKind::Aventuras, "", texto).unwrap_or(Ok(vec![]))?;
    let mut juegos: Vec<Resultado> = hits.into_iter().map(consultor::de_juego).collect();
    con_su_encaje(&mut juegos, infra).await;
    Ok(juegos)
}

/// Lo que se juega desde aquí sin buscar nada: siempre están las de la lista propia.
async fn para_jugar(infra: &InfraRed) -> Vec<Resultado> {
    let de_alli = Vec::new();
    let mut propias = las_que_faltan(&de_alli);
    con_su_encaje(&mut propias, infra).await;
    de_alli.into_iter().chain(propias).collect()
}

/// Las de la lista propia que no están ya en `hay`.
fn las_que_faltan(hay: &[Resultado]) -> Vec<Resultado> {
    adaptadores::aventuras::buscar("", |titulo| hay.iter().any(|r| r.hit.title == titulo))
        .into_iter()
        .map(consultor::de_juego)
        .collect()
}

/// Los regalos vigentes. Con una tienda caída se enseñan los de la otra.
async fn regalos(texto: &str, infra: &InfraRed) -> Result<Vec<Resultado>, String> {
    let ahora = consultor::ahora();
    let no_se_entiende = |_| t!("La tienda respondió algo que no se entiende").to_owned();
    let epic = async {
        let cliente = infra.cliente_de_tienda(tiendas::EPIC);
        let cuerpo = pedir(&cliente, &tiendas::ruta_de_epic()).await?;
        tiendas::de_epic(&cuerpo, texto, ahora).map_err(no_se_entiende)
    };
    let partes = [epic.await];
    let (mut juegos, mut fallo) = (Vec::new(), None);
    for parte in partes {
        match parte {
            Ok(mas) => juegos.extend(mas.into_iter().map(consultor::de_juego)),
            Err(e) => fallo = Some(e),
        }
    }
    // Primero lo que antes se acaba.
    juegos.sort_by_key(hasta);
    match fallo {
        Some(e) if juegos.is_empty() => Err(e),
        _ => Ok(juegos),
    }
}

fn hasta(r: &Resultado) -> Option<i64> {
    Some(r.juego.as_ref()?.regalo.as_ref()?.hasta)
}

/// Una de las partes del escaparate: `None` mientras se pregunta.
pub type Estante = Option<Result<Vec<Resultado>, String>>;

/// Lo que se enseña al elegir «Juegos» sin haber buscado nada.
#[derive(Clone, Debug, Default)]
pub struct Escaparate {
    /// Cuándo se preguntó.
    pub pedido: Option<Instant>,
    /// Lo que regalan las tiendas.
    pub regalos: Estante,
    /// Lo que se juega desde aquí.
    pub jugables: Estante,
}

impl Escaparate {
    /// Lo que ya se veía se queda hasta que llegue lo nuevo: vaciarlo para volver a llenarlo sería un parpadeo. Lo que
    /// falló guarda su sitio.
    fn mientras_se_pregunta(self, ahora: Instant) -> Self {
        let queda = |e: Estante| e.filter(Result::is_ok);
        Self {
            pedido: Some(ahora),
            regalos: queda(self.regalos),
            jugables: queda(self.jugables),
        }
    }
}

/// Pregunta por lo que hay, si no se acaba de hacer.
pub fn mirar(s: &mut State) {
    let fresco = s.escaparate.pedido.is_some_and(|p| p.elapsed() < FRESCO);
    let fallo = [&s.escaparate.regalos, &s.escaparate.jugables]
        .iter()
        .any(|e| matches!(e, Some(Err(_))));
    if fresco && !fallo {
        return;
    }
    let antes = std::mem::take(&mut s.escaparate);
    s.escaparate = antes.mientras_se_pregunta(Instant::now());
    let cuales = [SourceKind::Tiendas, SourceKind::Aventuras];
    for kind in cuales {
        let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
        s.entorno.lanzar(async move {
            let fin = consultar(kind, "", &infra)
                .await
                .unwrap_or_else(|| Ok(Vec::new()))
                .map(preparar);
            buzon.enviar(Evento::Escaparate { kind, fin });
        });
    }
}

/// Llega una de las partes. Si falla y ya había algo que enseñar, eso sigue valiendo.
pub fn recibir(s: &mut State, kind: SourceKind, fin: Result<Vec<Resultado>, String>) {
    let estante = match kind {
        SourceKind::Tiendas => &mut s.escaparate.regalos,
        _ => &mut s.escaparate.jugables,
    };
    if fin.is_ok() || !matches!(estante, Some(Ok(_))) {
        *estante = Some(fin);
    }
}

fn preparar(mut lista: Vec<Resultado>) -> Vec<Resultado> {
    consultor::limpiar(&mut lista);
    for r in &mut lista {
        r.ficha = undaload_sources::obra::leer(&r.hit.title, r.hit.category);
    }
    lista
}

/// De cada juego, la copia que se ofrece: en español si la hay y, si no, en inglés; con voces antes que
/// sin ellas.
pub fn uno_de_cada(lista: &[Resultado]) -> Vec<&Resultado> {
    let mut elegidos: Vec<&Resultado> = Vec::new();
    let gusto = |r: &Resultado| {
        let idioma = match r.hit.idioma {
            Idioma::Castellano => 0,
            Idioma::NoDice => 1,
            Idioma::Ingles => 2,
            _ => 3,
        };
        let voces = r.juego.as_ref().and_then(|j| j.edicion);
        (idioma, voces.is_none_or(|e| !e.contains("con voces")))
    };
    for r in lista {
        match elegidos.iter_mut().find(|e| e.hit.title == r.hit.title) {
            Some(e) if gusto(r) < gusto(e) => *e = r,
            Some(_) => {}
            None => elegidos.push(r),
        }
    }
    elegidos
}

/// «Hasta hoy a las 17:00», «Hasta el 31 dic. 2026».
pub fn cuando_acaba(hasta: i64, ahora: i64) -> String {
    let (dia, hora) = formato::dia_y_hora(hasta);
    if hasta <= ahora {
        return t!("Ya se ha acabado").to_owned();
    }
    if dia == formato::dia_y_hora(ahora).0 {
        tf!("Hasta hoy a las {hora}")
    } else if dia == formato::dia_y_hora(ahora + 86_400).0 {
        tf!("Hasta mañana a las {hora}")
    } else {
        tf!("Hasta el {}", formato::fecha(hasta))
    }
}

/// Lo que se cuenta de un juego en su ficha. Lo que nadie dice se dice que no consta.
pub fn datos(r: &Resultado) -> Vec<(&'static str, String)> {
    textos! { const NO_CONSTA: &str = t!("No consta"); }
    let nada = Juego::default();
    let j = r.juego.as_ref().unwrap_or(&nada);
    let o_nada = |v: Option<String>| v.unwrap_or_else(|| (*NO_CONSTA).to_owned());
    let mut datos = vec![(t!("En tu Mac"), o_nada(crate::aqui::en_este_mac(r)))];
    datos.extend(crate::aqui::version(r).map(|v| (t!("Versión"), v)));
    if let Some(regalo) = &j.regalo {
        datos.push((
            t!("Regalo"),
            tf!(
                "{}, en {}",
                cuando_acaba(regalo.hasta, consultor::ahora()),
                regalo.tienda
            ),
        ));
    }
    datos.push((t!("Género"), o_nada(j.genero.clone())));
    let idioma = j
        .idioma
        .as_deref()
        .map(idiomas_dichos)
        .or_else(|| idioma_dicho(r.hit.idioma));
    datos.push((t!("Idioma"), o_nada(idioma)));
    datos.extend(
        j.edicion
            .map(|e| (t!("Edición"; "de un juego"), e.to_owned())),
    );
    datos.push((t!("Tamaño"), o_nada(r.hit.size.map(formato::tamano))));
    datos.push((t!("Permiso"), permiso(&j.permiso).to_owned()));
    // En una tienda, los gráficos van con el juego.
    if j.permiso != Permiso::EnSuTienda {
        datos.push((t!("Gráficos y sonido"), o_nada(j.graficos.clone())));
    }
    datos
}

/// El permiso, dicho a la persona.
pub fn permiso(p: &Permiso) -> &str {
    match p {
        Permiso::NoConsta => t!("No consta"),
        Permiso::SinComprobar => t!("Permiso sin comprobar"),
        Permiso::Dado(cual) => cual,
        Permiso::EnSuTienda => t!("Lo da su tienda, con tu cuenta de allí"),
    }
}

/// «Español, Inglés», como lo guarda quien los trae, en el idioma de la app.
pub(crate) fn idiomas_dichos(suyos: &str) -> String {
    let union = match undaload_idioma::actual() {
        undaload_idioma::Idioma::Chino => "、",
        _ => ", ",
    };
    suyos
        .split(", ")
        .map(undaload_idioma::rotulo)
        .collect::<Vec<_>>()
        .join(union)
}

fn idioma_dicho(idioma: Idioma) -> Option<String> {
    match idioma {
        Idioma::NoDice => None,
        otro => Some(formato::mayuscula(otro.label())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::escenas;

    #[test]
    fn de_cada_juego_se_ofrece_el_espanol_y_con_voces() {
        let copia = |titulo: &str, idioma, edicion| {
            let mut r = escenas::resultado(
                titulo,
                SourceKind::DE_MUESTRA_DE_JUEGOS,
                Category::Games,
                0,
                0,
            );
            r.hit.idioma = idioma;
            r.juego = Some(Juego {
                edicion,
                ..Juego::default()
            });
            r
        };
        let (cd, disco) = (Some("En CD, con voces"), Some("En disquete, sin voces"));
        let lista = [
            copia("Uno", Idioma::Ingles, cd),
            copia("Uno", Idioma::Castellano, disco),
            copia("Uno", Idioma::Castellano, cd),
            copia("Dos", Idioma::Otro, cd),
            copia("Dos", Idioma::Ingles, disco),
        ];
        let elegidos: Vec<_> = uno_de_cada(&lista)
            .iter()
            .map(|r| (r.hit.title.as_str(), r.hit.idioma))
            .collect();
        assert_eq!(
            elegidos,
            [("Uno", Idioma::Castellano), ("Dos", Idioma::Ingles)]
        );
        assert_eq!(uno_de_cada(&lista)[0].juego, lista[2].juego);
    }

    /// Al volver al rato se vaciaba entero y se llenaba otra vez.
    #[test]
    fn al_volver_a_preguntar_no_se_vacia_lo_que_ya_se_veia() {
        let uno = escenas::resultado(
            "Faro",
            SourceKind::DE_MUESTRA_DE_JUEGOS,
            Category::Games,
            0,
            0,
        );
        let antes = Escaparate {
            jugables: Some(Ok(vec![uno])),
            regalos: Some(Err("sin red".into())),
            ..Escaparate::default()
        };
        let mut s = State {
            escaparate: antes.mientras_se_pregunta(Instant::now()),
            ..State::default()
        };
        let hay = |s: &State| matches!(&s.escaparate.jugables, Some(Ok(l)) if l.len() == 1);
        assert!(hay(&s));
        assert!(s.escaparate.regalos.is_none(), "lo que falló se pregunta");
        recibir(
            &mut s,
            SourceKind::DE_MUESTRA_DE_JUEGOS,
            Err("sin red".into()),
        );
        assert!(hay(&s), "que falle ahora no quita lo de antes");
        recibir(&mut s, SourceKind::Tiendas, Err("sin red".into()));
        assert!(matches!(&s.escaparate.regalos, Some(Err(_))), "y se dice");
        recibir(&mut s, SourceKind::DE_MUESTRA_DE_JUEGOS, Ok(Vec::new()));
        assert!(!hay(&s), "lo nuevo manda");
    }

    #[test]
    fn el_fin_de_un_regalo_se_dice_con_su_hora() {
        let ahora = 1_797_994_800;
        assert!(cuando_acaba(ahora + 3_600, ahora).starts_with("Hasta hoy a las "));
        assert!(cuando_acaba(ahora + 86_400, ahora).starts_with("Hasta mañana a las "));
        assert!(cuando_acaba(ahora + 9 * 86_400, ahora).starts_with("Hasta el "));
        assert_eq!(cuando_acaba(ahora, ahora), "Ya se ha acabado");
    }

    #[test]
    fn de_github_solo_vale_lo_que_trae_algo_para_mac() {
        let p = || Proyecto {
            forja: SourceKind::GitHub,
            id: "a/faro".to_owned(),
            autor: "a".to_owned(),
            nombre: "faro".to_owned(),
            descripcion: "A game".to_owned(),
            estrellas: 1,
            licencia: Some("GPL-3.0".to_owned()),
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: "https://github.com/a/faro".to_owned(),
            rama: "main".to_owned(),
        };
        let version = |nombre: &str| Version {
            etiqueta: "v1".to_owned(),
            fecha: None,
            archivos: vec![abierto::Adjunto {
                nombre: nombre.to_owned(),
                url: format!("https://github.com/a/faro/{nombre}"),
                tamano: Some(7),
                sha256: None,
                git: None,
            }],
        };
        assert!(con_version(p(), &version("faro-windows.zip")).is_none());
        let r = con_version(p(), &version("faro-macos-arm64.dmg")).expect("es para Mac");
        assert_eq!((r.hit.size, r.hit.category), (Some(7), Category::Games));
        let j = r.juego.expect("con ficha");
        // El nombre dice el procesador, pero no el sistema.
        assert_eq!(j.encaje, Encaje::SegunSuAutor);
        assert_eq!(permiso(&j.permiso), "GPL-3.0 (el programa)");
        assert_eq!(j.graficos, None);
    }

    /// `cargo test -p undaload-ui --lib juegos::tests::en_vivo -- --ignored --nocapture`
    /// La lista propia va dentro de la app: si la otra no contesta, la fila la llena ella, y si contesta no se repite nada.
    #[test]
    fn la_fila_de_aventuras_se_completa_con_la_lista_propia() {
        let solas = las_que_faltan(&[]);
        assert!(solas.len() > 1 && solas.iter().all(|r| r.partida().is_some()));
        let quedan = las_que_faltan(&solas[..solas.len() - 1]);
        assert_eq!(quedan.len(), 1);
        assert_eq!(quedan[0].hit.title, solas[solas.len() - 1].hit.title);
    }
}
