//! Reconocer webs de verdad. No corre solo: `UNDALOAD_FUENTES=lista.tsv cargo test --test reconocer_en_vivo -- --ignored
//! --nocapture`, con una dirección por línea y, detrás de un tabulador, qué buscar en ella. Con `UNDALOAD_MUESTRAS=carpeta`
//! cada página se pide una sola vez: las demás veces sale de ahí. Con `UNDALOAD_CON_NORMAS=1` se hace caso a su `robots.txt`,
//! como cuando la web la propone la app.

use undaload_encierro as _;

use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use undaload_sources::health::HealthBoard;
use undaload_sources::net::client::{SourceClient, SourceClientConfig, SourceError};
use undaload_sources::net::{
    Cache, DohResolver, PacerConfig, ReqwestTransport, Response, RetryPolicy, Singleflight,
    SnapshotStore, TransportError,
};
use undaload_sources::propio::robots::Normas;
use undaload_sources::propio::{self, Llegada, NoVale, Pregunta, Reconocida, Red};
use undaload_sources::source::SourceKind;

/// Las que se prueban a la vez: cada una es de un servidor distinto.
const A_LA_VEZ: usize = 12;

struct DeVerdad(SourceClient, Mutex<HashMap<String, Arc<Normas>>>);

impl DeVerdad {
    fn nueva() -> Self {
        let red = ReqwestTransport::new(Duration::from_secs(20), None).solo_publico();
        Self(
            SourceClient::new(SourceClientConfig {
                kind: SourceKind::Propio,
                transport: Arc::new(red),
                chain: Vec::new(),
                ua: undaload_sources::agente(),
                policy: RetryPolicy::one_shot(),
                pacer: PacerConfig::default(),
                cache: Arc::new(Cache::new()),
                singleflight: Arc::new(Singleflight::new()),
                health: Arc::new(HealthBoard::new()),
                doh: DohResolver::new(),
                snapshots: Arc::new(SnapshotStore::new()),
                jitter_seed: 1,
            })
            .with_max_response_bytes(propio::TOPE),
            Mutex::default(),
        )
    }
}

/// Dónde está guardado lo que se pide, si se guarda.
fn muestra(que: &Pregunta) -> Option<PathBuf> {
    let carpeta = PathBuf::from(std::env::var_os("UNDALOAD_MUESTRAS")?);
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let mut h = std::hash::DefaultHasher::new();
    (&que.url, &que.cuerpo).hash(&mut h);
    Some(carpeta.join(format!("{:016x}", h.finish())))
}

impl Red for DeVerdad {
    async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        if std::env::var_os("UNDALOAD_CON_NORMAS").is_some() && !self.deja(&que.url).await {
            return Err(NoVale::Otro("no quiere programas".to_owned()));
        }
        self.traer(que).await
    }
}

impl DeVerdad {
    /// ¿Dejan sus normas pedir eso?
    async fn deja(&self, url: &str) -> bool {
        let u = reqwest::Url::parse(url).expect("dirección");
        let origen = u.origin().ascii_serialization();
        let sabidas = self.1.lock().expect("normas").get(&origen).cloned();
        let suyas = if let Some(suyas) = sabidas {
            suyas
        } else {
            let l = self
                .traer(Pregunta::a(format!("{origen}/robots.txt")))
                .await;
            let suyas = Arc::new(match l {
                Ok(l) if l.respuesta.status == 200 => {
                    Normas::leer(&String::from_utf8_lossy(&l.respuesta.body), "undaload")
                }
                Ok(l) if (400..500).contains(&l.respuesta.status) => Normas::leer("", "undaload"),
                _ => Normas::cerradas(),
            });
            self.1.lock().expect("normas").insert(origen, suyas.clone());
            suyas
        };
        let consulta = u.query().map(|q| format!("?{q}")).unwrap_or_default();
        suyas.deja(&format!("{}{consulta}", u.path()))
    }

    async fn traer(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        let muestra = muestra(&que);
        let guardada = muestra.as_ref().and_then(|m| std::fs::read(m).ok());
        if let Some(guardada) = guardada {
            let fin = guardada.iter().position(|b| *b == b'\n').expect("cabecera");
            let cabeza = String::from_utf8_lossy(&guardada[..fin]).into_owned();
            let mut partes = cabeza.splitn(4, '\t');
            let mut parte = || partes.next().unwrap_or_default().to_owned();
            let (status, direccion, tipo) = (parte(), parte(), parte());
            if status == "persona" {
                return Err(NoVale::PidePersona);
            }
            if status == "archivo" {
                return Err(NoVale::EsArchivo);
            }
            let Ok(status) = status.parse() else {
                return Err(NoVale::Otro(direccion));
            };
            return Ok(Llegada {
                direccion,
                respuesta: Response {
                    status,
                    headers: vec![("content-type".to_owned(), tipo)],
                    body: guardada[fin + 1..].to_vec(),
                },
            });
        }
        let llega = self.de_verdad(que).await;
        if let Some(donde) = muestra {
            let (cabeza, cuerpo) = match &llega {
                Ok(l) => (
                    format!(
                        "{}\t{}\t{}",
                        l.respuesta.status,
                        l.direccion,
                        l.respuesta.header("content-type").unwrap_or_default()
                    ),
                    &l.respuesta.body[..],
                ),
                Err(NoVale::PidePersona) => ("persona".to_owned(), &[][..]),
                Err(NoVale::EsArchivo) => ("archivo".to_owned(), &[][..]),
                Err(no) => (format!("fallo\t{}", no.frase()), &[][..]),
            };
            let todo = [cabeza.as_bytes(), b"\n", cuerpo].concat();
            std::fs::write(donde, todo).expect("se guarda");
        }
        llega
    }
}

impl DeVerdad {
    async fn de_verdad(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        match self
            .0
            .preguntar_publico(&que.url, que.cuerpo.as_deref(), None)
            .await
        {
            Ok((direccion, respuesta)) => Ok(Llegada {
                direccion,
                respuesta,
            }),
            Err(SourceError::Http { status }) => Ok(Llegada {
                direccion: que.url,
                respuesta: Response {
                    status,
                    headers: Vec::new(),
                    body: Vec::new(),
                },
            }),
            Err(SourceError::Transport(TransportError::ResponseTooLarge { .. })) => {
                Err(NoVale::EsArchivo)
            }
            Err(SourceError::Challenge | SourceError::Blocked { .. }) => Err(NoVale::PidePersona),
            Err(otro) => Err(NoVale::Otro(otro.message())),
        }
    }
}

async fn una(linea: String) -> (bool, String) {
    let (donde, palabra) = linea.split_once('\t').unwrap_or((&linea, ""));
    let palabra = Some(palabra.trim()).filter(|p| !p.is_empty());
    let antes = Instant::now();
    let fin = propio::reconocer(donde, palabra, &DeVerdad::nueva()).await;
    let tarda = antes.elapsed().as_secs_f32();
    match fin {
        Ok(Reconocida::Indexador { base, .. }) => {
            (true, format!("BIEN\t{donde}\ttorznab\t{base}\t{tarda:.1}"))
        }
        Ok(Reconocida::Buscador(h)) => {
            let bajan = h.resultados.iter().filter(|r| {
                r.descarga_directa.is_some() || r.torrent_url.is_some() || r.magnet.is_some()
            });
            let forma = serde_json::to_value(&h.buscador.forma).expect("forma");
            let forma = forma
                .as_str()
                .map(str::to_owned)
                .or_else(|| forma.as_object()?.keys().next().cloned())
                .unwrap_or_default();
            for otra in &h.otras {
                println!("  otra\t{donde}\t{}", otra.plantilla);
            }
            // Si la lista no lleva archivos, si los hay en la página de los primeros.
            let mut dentro = 0;
            let red = DeVerdad::nueva();
            for r in h.resultados.iter().take(3) {
                let Some(pagina) = r
                    .source_url
                    .as_deref()
                    .filter(|_| r.descarga_directa.is_none())
                else {
                    continue;
                };
                match propio::llegar(&red, pagina, &r.title).await {
                    Ok(_) => dentro += 1,
                    Err(no) => println!("  página\t{pagina}\t{no}"),
                }
            }
            let titulos: Vec<&str> = h.resultados.iter().take(3).map(|r| &*r.title).collect();
            (
                true,
                format!(
                    "BIEN\t{}\t{donde}\t{forma}{}\t{}\t{}\t{} de {} se bajan, {dentro} de 3 en su página\t{tarda:.1}\tcon «{}»\t{titulos:?}",
                    if h.llega { "LLEGA" } else { "" },
                    if h.buscador.entera { " entera" } else { "" },
                    h.buscador.nombre,
                    h.buscador.plantilla,
                    bajan.count(),
                    h.resultados.len(),
                    h.buscador.palabra.as_deref().unwrap_or_default(),
                ),
            )
        }
        Err(no) => (false, format!("NO\t{donde}\t{no:?}\t{tarda:.1}")),
    }
}

#[tokio::test]
#[ignore = "sale a Internet"]
async fn en_vivo_se_reconocen_las_de_la_lista() {
    let lista =
        std::env::var("UNDALOAD_FUENTES").expect("UNDALOAD_FUENTES dice dónde está la lista");
    let lista = std::fs::read_to_string(lista).expect("la lista se lee");
    let lineas: Vec<String> = lista
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let turnos = Arc::new(tokio::sync::Semaphore::new(A_LA_VEZ));
    let mut tareas = tokio::task::JoinSet::new();
    let cuantas = lineas.len();
    for linea in lineas {
        let turnos = turnos.clone();
        tareas.spawn(async move {
            let _uno = turnos.acquire_owned().await.expect("abierto");
            una(linea).await
        });
    }
    let mut bien = 0;
    while let Some(fin) = tareas.join_next().await {
        let (va, dicho) = fin.expect("no se rompe");
        bien += usize::from(va);
        println!("{dicho}");
    }
    println!("{bien} de {cuantas}");
}
