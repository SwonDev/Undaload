use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;

use super::*;
use crate::ed2k::Pregunta;

/// Un amuled de mentira que, como el de verdad, guarda cada búsqueda de Kad por su palabra y no admite otra con
/// la misma hasta un rato después de borrarla.
#[derive(Default)]
struct Mentira {
    /// Palabra y cuándo se suelta; nada mientras sigue.
    ocupadas: HashMap<String, (u64, Option<std::time::Instant>)>,
    pedidas: Vec<String>,
    rechazos: usize,
    siguiente: u64,
    /// Las que ya no buscan.
    acabadas: Vec<u64>,
}

/// Lo que aMule tarda en soltar una palabra tras borrar su búsqueda.
const LINGER: Duration = Duration::from_millis(2_500);

/// La palabra por la que la guarda: la primera sin comillas.
fn palabra(texto: &str) -> String {
    let mut sueltas = texto.split(' ').filter(|p| !p.starts_with('"'));
    sueltas.next().unwrap_or_default().to_lowercase()
}

fn contestar(m: &Mutex<Mentira>, primera: &str, cuerpo: &str) -> (u16, String) {
    let mut m = m.lock().expect("mentira");
    let partes: Vec<&str> = primera.split([' ', '/', '?']).collect();
    let id = || partes.iter().rev().find_map(|p| p.parse::<u64>().ok());
    if primera.starts_with("POST") && primera.contains("api/v1/search ") {
        let pedido: serde_json::Value = serde_json::from_str(cuerpo).expect("json");
        let texto = pedido["query"].as_str().expect("texto").to_owned();
        let suya = palabra(&texto);
        let ahora = std::time::Instant::now();
        m.ocupadas
            .retain(|_, (_, suelta)| suelta.is_none_or(|t| t > ahora));
        if m.ocupadas.contains_key(&suya) {
            m.rechazos += 1;
            let no = format!("la palabra de búsqueda ya está en la lista: {suya}");
            let no = serde_json::json!({"error": {"code": "amuled_rejected", "message": no}});
            return (400, no.to_string());
        }
        m.siguiente += 1;
        let id = m.siguiente;
        m.ocupadas.insert(suya, (id, None));
        m.pedidas.push(texto);
        return (202, format!(r#"{{"search_id":{id},"state":"running"}}"#));
    }
    let Some(id) = id() else {
        return (404, "{}".into());
    };
    if primera.starts_with("DELETE") {
        for (de, suelta) in m.ocupadas.values_mut() {
            if *de == id {
                *suelta = Some(std::time::Instant::now() + LINGER);
            }
        }
        return (204, String::new());
    }
    let estado = if m.acabadas.contains(&id) {
        "finished"
    } else {
        "running"
    };
    let fila = format!(
        r#"{{"results":[{{"hash":"{id:032x}","name":"de la {id}.avi","size_bytes":9,"sources":{{"total":2}}}}],"progress":{{"state":"{estado}"}}}}"#
    );
    (200, fila)
}

fn levantar() -> (AmlueapiClient, Arc<Mutex<Mentira>>) {
    let mentira = Arc::new(Mutex::new(Mentira::default()));
    let escucha = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", escucha.local_addr().expect("puerto"));
    let suya = mentira.clone();
    std::thread::spawn(move || {
        for flujo in escucha.incoming().flatten() {
            let suya = suya.clone();
            std::thread::spawn(move || atender(&flujo, &suya));
        }
    });
    (AmlueapiClient::nueva_con_token(&url, "tok"), mentira)
}

fn atender(mut flujo: &TcpStream, mentira: &Mutex<Mentira>) {
    let mut lee = BufReader::new(flujo);
    let (mut primera, mut largo) = (String::new(), 0);
    if lee.read_line(&mut primera).is_err() {
        return;
    }
    loop {
        let mut linea = String::new();
        if lee.read_line(&mut linea).is_err() || linea.trim().is_empty() {
            break;
        }
        if let Some(n) = linea.to_lowercase().strip_prefix("content-length:") {
            largo = n.trim().parse().unwrap_or(0);
        }
    }
    let mut cuerpo = vec![0; largo];
    let _ = lee.read_exact(&mut cuerpo);
    let (estado, dice) = contestar(mentira, &primera, &String::from_utf8_lossy(&cuerpo));
    let _ = write!(
        flujo,
        "HTTP/1.1 {estado} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{dice}",
        dice.len()
    );
}

/// Las formas de preguntar lo que se ha escrito, con la palabra más larga primero.
fn formas(texto: &str) -> Vec<Forma> {
    let p = Pregunta::leer(texto).expect("pregunta");
    p.claves_de_kad()
        .into_iter()
        .map(|palabra| Forma {
            texto: p.para_amule(Some(&palabra)),
            palabra,
        })
        .collect()
}

async fn hasta(que: impl Fn() -> bool) {
    let limite = Instant::now() + Duration::from_secs(8);
    while !que() {
        assert!(Instant::now() < limite, "no llega");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn la_misma_pregunta_se_comparte_y_sigue_aunque_se_vaya_quien_la_hizo() {
    let (cliente, m) = levantar();
    let pedidas = || m.lock().expect("mentira").pedidas.len();
    let suya = formas("one punch español");
    let primera = {
        let (cliente, suya) = (cliente.clone(), suya.clone());
        tokio::spawn(async move { cliente.buscar_en_kad(&suya, None, |_| {}).await })
    };
    hasta(|| pedidas() == 1).await;
    let segunda = {
        let (cliente, suya) = (cliente.clone(), suya.clone());
        tokio::spawn(async move { cliente.buscar_en_kad(&suya, None, |_| {}).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Se repite la búsqueda en la app: la de antes se suelta.
    primera.abort();
    tokio::time::sleep(Duration::from_millis(300)).await;
    m.lock().expect("mentira").acabadas.push(1);
    assert_eq!(segunda.await.expect("acaba").expect("da"), 1);
    let m = m.lock().expect("mentira");
    assert_eq!((m.pedidas.len(), m.rechazos), (1, 0), "{:?}", m.pedidas);
}

#[tokio::test]
async fn otra_que_solo_comparte_palabra_pregunta_por_otra_de_las_suyas() {
    let (cliente, m) = levantar();
    // «punch» es la más larga de las dos.
    let una = formas("one punch");
    let otra = formas("One Punch Man");
    assert_eq!(
        (una[0].palabra.as_str(), otra[0].palabra.as_str()),
        ("punch", "punch")
    );
    let primera = {
        let cliente = cliente.clone();
        tokio::spawn(async move { cliente.buscar_en_kad(&una, None, |_| {}).await })
    };
    hasta(|| m.lock().expect("mentira").pedidas.len() == 1).await;
    m.lock().expect("mentira").acabadas.push(2);
    let antes = Instant::now();
    let dadas = cliente.buscar_en_kad(&otra, None, |_| {}).await;
    assert_eq!(dadas.expect("da"), 1);
    assert!(antes.elapsed() < Duration::from_secs(2), "sin esperar");
    let m = m.lock().expect("mentira");
    assert_eq!(m.rechazos, 0);
    assert_eq!(palabra(&m.pedidas[1]), "one");
    assert!(
        m.pedidas[1].contains("\"Punch\"") || m.pedidas[1].contains("\"punch\""),
        "{:?}",
        m.pedidas
    );
    drop(m);
    primera.abort();
}

/// La anterior se cierra, pero Kad tarda en soltar la palabra: se espera lo que haga falta, no tres intentos.
#[tokio::test]
async fn sin_otra_palabra_se_espera_a_que_kad_la_suelte() {
    let (cliente, m) = levantar();
    let primera = {
        let cliente = cliente.clone();
        let suya = formas("ubuntu -server");
        tokio::spawn(async move { cliente.buscar_en_kad(&suya, None, |_| {}).await })
    };
    hasta(|| m.lock().expect("mentira").pedidas.len() == 1).await;
    primera.abort();
    m.lock().expect("mentira").acabadas.push(2);
    let dadas = cliente.buscar_en_kad(&formas("ubuntu"), None, |_| {}).await;
    assert_eq!(dadas.expect("da"), 1);
    let m = m.lock().expect("mentira");
    assert!(
        m.pedidas.len() == 2 && m.rechazos >= 1,
        "{} rechazos",
        m.rechazos
    );
}

#[test]
fn solo_es_ocupada_la_palabra_que_ya_se_busca() {
    assert!(es_ocupada(
        "[amuled_rejected] la palabra de búsqueda ya está en la lista: punch"
    ));
    assert!(es_ocupada(
        "[amuled_rejected] Kademlia: Search keyword is already on search list: punch"
    ));
    assert!(!es_ocupada("[amuled_rejected] no hay conexión con Kad"));
    assert!(!es_ocupada("[bad_request] ya está"));
}
