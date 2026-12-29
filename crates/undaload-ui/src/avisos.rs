//! Lo que la app cuenta sin que se lo pidan: junta los hechos para las reglas de
//! [`undaload_brain::avisos`], recuerda lo ya contado y busca otra copia de lo que se ha quedado sin
//! nadie. Nada de esto entra en la conversación: sus nombres los escribe cualquiera y el modelo no
//! tiene que verlos.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use undaload_brain::avisos::{Hechos, ProactiveHint, SinNadie, hints};
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_sources::SourceKind;

use crate::consultor::{self, InfraRed};
use crate::descarga;
use crate::runtime::{self, Evento};
use crate::seguimiento::Vistos;
use crate::state::{Dialogo, Fila, Pantalla, Resultado, State};

/// Tiempo sin nadie antes de darlo por atascado.
const RATO_SIN_NADIE: Duration = Duration::from_secs(10 * 60);
/// Con menos gente que esta no es una alternativa.
const GENTE_MINIMA: u64 = 3;
/// Fuentes generales en las que se busca otra copia.
const DONDE_BUSCAR: [SourceKind; 0] = [];
/// Plazo de cada una.
const PLAZO: Duration = Duration::from_secs(45);
/// Donde acaba el título de una obra y empiezan los datos de la copia.
const DATOS_DE_LA_COPIA: [&str; 21] = [
    "2160p", "1080p", "720p", "480p", "4k", "uhd", "bluray", "brrip", "bdrip", "webrip", "web",
    "webdl", "hdtv", "dvdrip", "remux", "x264", "x265", "h264", "h265", "hevc", "av1",
];

/// Memoria de los avisos.
#[derive(Default)]
pub struct Avisos {
    /// Lo ya atendido o descartado; se guarda en disco.
    pub vistos: Vistos,
    /// Terminadas en esta sesión y aún sin mirar.
    pub recientes: Vec<String>,
    /// Torrents que ahora mismo no tienen a nadie.
    pub sin_nadie: HashMap<String, Atasco>,
}

/// Un torrent sin gente.
pub struct Atasco {
    /// Desde cuándo.
    pub desde: Instant,
    /// Ya se ha buscado otra copia: solo se hace una vez.
    pub buscada: bool,
    /// La copia encontrada.
    pub otra: Option<Resultado>,
}

/// Los motores han contado cómo va todo.
pub(crate) fn al_listar(s: &mut State, terminadas: &HashSet<String>) {
    if s.pantalla != Pantalla::Descargas {
        for id in terminadas {
            if !s.avisos.recientes.contains(id) {
                s.avisos.recientes.push(id.clone());
            }
        }
    }
    let parados: HashSet<&str> = s
        .transferencias
        .iter()
        .filter(|t| {
            t.motor == EngineKind::Rqbit
                && t.estado == EstadoDescarga::Descargando
                && t.pares == Some(0)
                && t.velocidad.unwrap_or(0) == 0
        })
        .map(|t| t.infohash.as_str())
        .collect();
    s.avisos
        .sin_nadie
        .retain(|id, _| parados.contains(id.as_str()));
    for id in parados {
        s.avisos
            .sin_nadie
            .entry(id.to_owned())
            .or_insert_with(|| Atasco {
                desde: Instant::now(),
                buscada: false,
                otra: None,
            });
    }
}

/// ¿Lleva un rato sin nadie que la tenga?
pub(crate) fn esta_atascada(s: &State, id: &str) -> bool {
    let suyo = s.avisos.sin_nadie.get(id);
    suyo.is_some_and(|a| a.desde.elapsed() >= RATO_SIN_NADIE)
}

/// Cada cierto tiempo: lo que lleva un rato sin nadie merece que se busque otra copia.
pub(crate) fn al_pasar_el_rato(s: &mut State, ahora: Instant) {
    // Con una VPN elegida no se busca nada que nadie haya pedido.
    let puede = !s.preferencias.sale_por_algo() || s.preferencias.privada;
    let tocan: Vec<String> = s
        .avisos
        .sin_nadie
        .iter()
        .filter(|(_, a)| !a.buscada && ahora.duration_since(a.desde) >= RATO_SIN_NADIE)
        .map(|(id, _)| id.clone())
        .collect();
    for id in tocan {
        let Some(nombre) = nombre(&s.filas(), &id) else {
            continue;
        };
        if let Some(atasco) = s.avisos.sin_nadie.get_mut(&id) {
            atasco.buscada = true;
        }
        let consulta = titulo_de_obra(&nombre).join(" ");
        if puede && !consulta.is_empty() && !contado(s, &format!("sin-nadie:{id}")) {
            buscar_otra(s, id, nombre, consulta);
        }
    }
}

fn buscar_otra(s: &State, id: String, nombre: String, consulta: String) {
    let infra = s.entorno.infra();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let otra = mejor_copia(&infra, &id, &nombre, &consulta).await;
        buzon.enviar(Evento::Alternativa(id, otra.map(Box::new)));
    });
}

async fn mejor_copia(
    infra: &InfraRed,
    id: &str,
    nombre: &str,
    consulta: &str,
) -> Option<Resultado> {
    let mut brutos = Vec::new();
    for kind in DONDE_BUSCAR {
        let pedida = consultor::consultar(kind, consulta, None, infra);
        if let Ok(Ok(mas)) = tokio::time::timeout(PLAZO, pedida).await {
            brutos.extend(mas);
        }
    }
    elegir(brutos, id, nombre)
}

/// De lo que dan las fuentes, la copia de la misma obra con más gente.
fn elegir(candidatos: Vec<Resultado>, id: &str, nombre: &str) -> Option<Resultado> {
    let obra = titulo_de_obra(nombre);
    candidatos
        .into_iter()
        .filter(|r| {
            r.hit.magnet.is_some()
                && r.hit.infohash.as_ref().is_some_and(|h| h.to_hex() != id)
                && r.hit.seeders.is_some_and(|n| n >= GENTE_MINIMA)
                && titulo_de_obra(&r.hit.title) == obra
        })
        .max_by_key(|r| r.hit.seeders)
}

/// Las palabras del título, con año y episodio, sin lo que describe la copia.
fn titulo_de_obra(nombre: &str) -> Vec<String> {
    nombre
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .take_while(|p| !DATOS_DE_LA_COPIA.contains(p))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn recibir_otra(s: &mut State, id: &str, otra: Option<Resultado>) {
    if let Some(atasco) = s.avisos.sin_nadie.get_mut(id) {
        atasco.otra = otra;
    }
}

/// En Descargas se ve lo terminado y lo nuevo: ya no hace falta contarlo.
pub(crate) fn visto_descargas(s: &mut State) {
    s.avisos.recientes.clear();
    let novedades: Vec<String> = s
        .novedades
        .iter()
        .map(|r| format!("novedad:{}", r.clave()))
        .collect();
    apuntar(s, novedades);
}

/// Lo que se arregló puede volver a contarse si se estropea otra vez.
pub(crate) fn rearmar(s: &mut State) {
    let ahora = hechos(s);
    let hay_sitio = ahora.libre.is_some()
        && hints(&Hechos {
            libre: ahora.libre,
            pendiente: ahora.pendiente,
            ..Hechos::default()
        })
        .is_empty();
    let mut olvidar = Vec::new();
    if hay_sitio {
        olvidar.push("disco");
    }
    if s.puertos.as_ref().is_some_and(|p| p.bien) {
        olvidar.push("sin-entrada");
    }
    for clave in olvidar {
        if s.avisos.vistos.olvidar(clave) {
            guardar(s);
        }
    }
}

fn contado(s: &State, clave: &str) -> bool {
    s.avisos.vistos.contiene(clave)
}

/// En la cola: la ventana no espera al disco.
pub(crate) fn guardar(s: &mut State) {
    if let Some(escribir) = s.avisos.vistos.por_guardar() {
        s.entorno.en_fila(escribir);
    }
}

fn apuntar(s: &mut State, claves: impl IntoIterator<Item = String>) {
    let mut nuevas = false;
    for clave in claves {
        nuevas |= s.avisos.vistos.apuntar(clave);
    }
    if nuevas {
        guardar(s);
    }
}

fn nombre(filas: &[Fila], id: &str) -> Option<String> {
    filas
        .iter()
        .find(|f| f.id == id && f.nombre != f.id)
        .map(|f| f.nombre.clone())
}

/// Cómo se enseña esa descarga.
fn titulo(filas: &[Fila], id: &str) -> Option<String> {
    let f = filas.iter().find(|f| f.id == id && f.nombre != f.id)?;
    Some(f.titulo())
}

/// Lo que se sabe ahora y aún no se ha contado.
fn hechos(s: &State) -> Hechos {
    let pendiente = s
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Descargando)
        .filter_map(|t| {
            let falta = (100.0 - t.progreso).clamp(0.0, 100.0) / 100.0;
            t.tamano.map(|n| (n as f64 * falta) as u64)
        })
        .sum();
    // Esto se mira en cada fotograma: la lista entera solo se arma si hay algo que nombrar.
    let filas = if s.avisos.recientes.is_empty() && s.avisos.sin_nadie.is_empty() {
        Vec::new()
    } else {
        s.filas()
    };
    let sin_ver = s
        .avisos
        .recientes
        .iter()
        .filter(|id| !contado(s, &format!("terminada:{id}")))
        // Hasta que no se ha mirado y está bien, no se invita a abrirlo.
        .filter(|id| {
            let suya = filas.iter().find(|f| f.id == **id);
            suya.is_some_and(|f| descarga::acceso(s, f) == descarga::Acceso::Libre)
        })
        .filter_map(|id| Some((id.clone(), titulo(&filas, id)?)))
        .collect();
    let mut sin_nadie: Vec<SinNadie> = s
        .avisos
        .sin_nadie
        .iter()
        .filter_map(|(id, a)| {
            let otra = &a.otra.as_ref()?.hit;
            Some(SinNadie {
                id: id.clone(),
                nombre: titulo(&filas, id)?,
                comparten: otra.seeders.unwrap_or(0),
                tamano: otra.size,
            })
        })
        .filter(|a| !contado(s, &format!("sin-nadie:{}", a.id)))
        .collect();
    sin_nadie.sort_by(|a, b| a.id.cmp(&b.id));
    let novedades = s
        .novedades
        .iter()
        .filter(|r| !contado(s, &format!("novedad:{}", r.clave())))
        .filter(|r| !s.altas.contains_key(&r.clave()) && s.descarga_de(r).is_none())
        .map(|r| (r.clave(), crate::obra::de_resultado(r)))
        .collect();
    Hechos {
        libre: s.disco.map(|(libre, _)| libre),
        pendiente,
        sin_ver,
        sin_nadie,
        novedades,
        sin_entrada: s.puertos.as_ref().is_some_and(|p| {
            !p.bien && (p.guia.is_some() || p.falta_permiso.is_some() || p.partes.ocupado.is_some())
        }),
    }
}

/// El aviso que se enseña: uno cada vez, y ninguno mientras la persona escribe o está en otra cosa.
pub(crate) fn actual(s: &State) -> Option<ProactiveHint> {
    if !s.borrador.text.is_empty() || s.pensando || s.dialogo.is_some() {
        return None;
    }
    // Si la conversación ya cuenta qué pasa con el router y cómo se arregla, aquí sería decirlo dos veces.
    let dicho = s.mensajes.iter().any(|m| m.guia);
    hints(&hechos(s))
        .into_iter()
        .filter(|a| !(dicho && matches!(a, ProactiveHint::SinEntrada)))
        .find(|a| !contado(s, &a.clave()))
}

/// La persona no quiere saber de ello: lo agrupado se descarta entero.
pub(crate) fn descartar(s: &mut State, aviso: &ProactiveHint) {
    let claves = match aviso {
        ProactiveHint::Terminada { .. } => hechos(s)
            .sin_ver
            .into_iter()
            .map(|(id, _)| {
                crate::sin_ver::visto(s, &id);
                format!("terminada:{id}")
            })
            .collect(),
        ProactiveHint::Novedad { .. } => hechos(s)
            .novedades
            .into_iter()
            .map(|(clave, _)| format!("novedad:{clave}"))
            .collect(),
        _ => vec![aviso.clave()],
    };
    apuntar(s, claves);
}

/// Hace lo que ofrece el aviso y no lo vuelve a contar.
pub(crate) fn atender(s: &mut State, aviso: &ProactiveHint) {
    match aviso {
        ProactiveHint::PocoDisco { .. } => crate::sitio::hacer(s),
        ProactiveHint::SinNadie(parado) => {
            let otra = s
                .avisos
                .sin_nadie
                .get(&parado.id)
                .and_then(|a| a.otra.clone());
            if let Some(otra) = otra {
                crate::fuera::heredar(s, &parado.id, &otra.clave());
                runtime::descargar(s, &otra);
            }
        }
        ProactiveHint::SinEntrada => s.abrir(Dialogo::Puertos { comprobado: false }),
        ProactiveHint::Terminada { id, .. } => {
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, Some(id.clone()));
        }
        ProactiveHint::Novedad { clave, .. } => {
            let novedad = s.novedades.iter().find(|r| r.clave() == *clave).cloned();
            if let Some(r) = novedad {
                runtime::descargar(s, &r);
            }
        }
    }
    apuntar(s, [aviso.clave()]);
}

#[cfg(test)]
mod tests {
    use undaload_engines::Transferencia;
    use undaload_engines::verificacion::Resumen;
    use undaload_sources::Category;

    use super::*;
    use crate::escenas::resultado;
    use crate::state::Verificacion;

    const GIB: u64 = 1 << 30;

    fn parada(id: &str, nombre: &str) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: nombre.into(),
            progreso: 50.0,
            estado: EstadoDescarga::Descargando,
            tamano: Some(2 * GIB),
            motor: EngineKind::Rqbit,
            velocidad: Some(0),
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: Some(0),
            comprobando: false,
        }
    }

    fn copia(titulo: &str, gente: u64) -> Resultado {
        resultado(titulo, SourceKind::DE_MUESTRA, Category::Movies, 2, gente)
    }

    #[test]
    fn solo_sirve_otra_copia_de_la_misma_obra_y_con_gente() {
        let propia = copia("Sintel 2010 720p", 90);
        let id = propia.clave();
        let candidatos = vec![
            propia,
            copia("Sintel 2010 1080p BluRay", 2),
            copia("Sintel 2 2016 1080p", 500),
            copia("Sintel.2010.2160p.WEB", 40),
            copia("Sintel 2010 480p", 12),
        ];
        let otra = elegir(candidatos, &id, "Sintel.2010.1080p.x265").unwrap();
        assert_eq!(otra.hit.title, "Sintel.2010.2160p.WEB");
        assert_eq!(
            elegir(vec![copia("Cosmos 2015", 90)], &id, "Sintel 2010"),
            None
        );
    }

    /// Red real, con una película libre de Blender.
    #[tokio::test]
    #[ignore = "usa la red"]
    async fn en_vivo_encuentra_otra_copia_de_sintel() {
        let infra = InfraRed::nueva();
        let otra = mejor_copia(&infra, "ninguno", "Sintel.2010.1080p", "sintel 2010")
            .await
            .expect("alguna fuente tiene Sintel");
        println!("{} · {:?} compartiendo", otra.hit.title, otra.hit.seeders);
        assert_eq!(titulo_de_obra(&otra.hit.title), ["sintel", "2010"]);
    }

    #[test]
    fn se_busca_otra_copia_una_vez_y_pasado_un_rato() {
        let mut s = State {
            transferencias: vec![parada("aa", "Sintel 2010 1080p")],
            // Con una VPN elegida no se busca solo: así la prueba no toca la red.
            ..State::default()
        };
        s.preferencias.interfaz = "utun4".to_owned();
        al_listar(&mut s, &HashSet::new());
        let desde = s.avisos.sin_nadie["aa"].desde;
        al_pasar_el_rato(&mut s, desde + Duration::from_secs(60));
        assert!(!s.avisos.sin_nadie["aa"].buscada, "aún es pronto");
        al_pasar_el_rato(&mut s, desde + RATO_SIN_NADIE);
        assert!(s.avisos.sin_nadie["aa"].buscada);
        assert_eq!(actual(&s), None, "sin otra copia no hay nada que ofrecer");
        recibir_otra(&mut s, "aa", Some(copia("Sintel 2010 720p", 30)));
        assert!(matches!(
            actual(&s),
            Some(ProactiveHint::SinNadie(SinNadie { comparten: 30, .. }))
        ));
        s.transferencias[0].pares = Some(4);
        al_listar(&mut s, &HashSet::new());
        assert_eq!(actual(&s), None, "ha vuelto a haber gente");
    }

    #[test]
    fn lo_terminado_se_cuenta_si_esta_limpio_y_no_se_repite() {
        let mut s = State::default();
        let mut hecha = parada("aa", "Sintel");
        hecha.estado = EstadoDescarga::Completada;
        s.transferencias = vec![hecha];
        al_listar(&mut s, &HashSet::from(["aa".to_owned()]));
        assert_eq!(actual(&s), None, "sin analizar no se invita a abrirlo");
        let limpio = Resumen {
            analizados: 1,
            motores: vec!["ClamAV".to_owned()],
            ..Resumen::default()
        };
        let sin_mirar = Resumen {
            sin_analizar: vec!["sintel.mkv".to_owned()],
            parcial: true,
            ..limpio.clone()
        };
        s.verificaciones
            .insert("aa".to_owned(), Verificacion::Hecha(sin_mirar));
        assert_eq!(actual(&s), None, "lo que no se pudo mirar no está limpio");
        s.verificaciones
            .insert("aa".to_owned(), Verificacion::Hecha(limpio));
        let aviso = actual(&s).expect("terminada");
        assert!(matches!(&aviso, ProactiveHint::Terminada { otras: 0, .. }));

        s.borrador = rune::TextEdit::new("pausa");
        assert_eq!(actual(&s), None, "mientras escribe no asoma");
        s.borrador = rune::TextEdit::new("");
        s.pensando = true;
        assert_eq!(actual(&s), None);
        s.pensando = false;

        descartar(&mut s, &aviso);
        assert_eq!(actual(&s), None);
        al_listar(&mut s, &HashSet::from(["aa".to_owned()]));
        assert_eq!(actual(&s), None, "descartado queda");
    }

    #[test]
    fn mirar_descargas_da_por_visto_lo_terminado() {
        let mut s = State::default();
        al_listar(&mut s, &HashSet::from(["aa".to_owned()]));
        s.ir_a(Pantalla::Descargas);
        assert!(s.avisos.recientes.is_empty());
        al_listar(&mut s, &HashSet::from(["bb".to_owned()]));
        assert!(s.avisos.recientes.is_empty(), "se está viendo");
    }

    #[test]
    fn el_disco_vuelve_a_avisar_solo_si_se_arreglo_entre_medias() {
        let mut s = State {
            disco: Some((GIB, 500 * GIB)),
            ..State::default()
        };
        let aviso = actual(&s).expect("poco disco");
        descartar(&mut s, &aviso);
        rearmar(&mut s);
        assert_eq!(actual(&s), None, "sigue igual: no se repite");
        s.disco = Some((100 * GIB, 500 * GIB));
        rearmar(&mut s);
        s.disco = Some((GIB, 500 * GIB));
        assert!(actual(&s).is_some());
    }
}
