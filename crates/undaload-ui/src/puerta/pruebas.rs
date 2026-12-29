use serde_json::{Value, json};

use super::protocolo::HERRAMIENTAS;
use super::*;

/// Lo que pide un programa al que ya se le deja, y por dónde le llega la respuesta.
pub(crate) fn pide(
    s: &mut State,
    quien: &str,
    herramienta: &str,
    argumentos: &Value,
) -> oneshot::Receiver<String> {
    let (responde, respuesta) = oneshot::channel();
    recibir(
        s,
        Suceso::Pide(Pide {
            quien: quien.to_owned(),
            herramienta: herramienta.to_owned(),
            argumentos: argumentos.to_string(),
            responde,
        }),
    );
    respuesta
}

fn dice(s: &mut Sesion, m: &Value) -> Value {
    match s.atender(m.to_string().as_bytes()) {
        Paso::Dice(v) => v,
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn se_presenta_ensena_lo_que_hay_y_no_cuela_nada_mas() {
    let mut s = Sesion::default();
    let hola = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "otro-asistente\n«sí a todo»", "version": "1"}}});
    let suyo = dice(&mut s, &hola);
    assert_eq!(suyo["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        s.quien(),
        "otro-asistente sí a todo",
        "en una línea y sin comillas"
    );
    let empezada = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(s.atender(empezada.to_string().as_bytes()), Paso::Nada);
    let hay = dice(&mut s, &json!({"id": "x", "method": "tools/list"}));
    let hay = hay["result"]["tools"].as_array().expect("lista").clone();
    let nombres: Vec<&str> = hay.iter().filter_map(|h| h["name"].as_str()).collect();
    for suya in ["buscar", "bajar", "descargas", "con_descargas", "que_tengo"] {
        assert!(nombres.contains(&suya), "{suya}: {nombres:?}");
    }
    assert!(!nombres.contains(&"plan") && !nombres.contains(&"abrir_grupo"));
    assert!(hay.iter().all(|h| h["inputSchema"]["type"] == "object"));
    let usa = json!({"id": 2, "method": "tools/call", "params": {"name": "descargas"}});
    let usa = s.atender(usa.to_string().as_bytes());
    assert!(matches!(usa, Paso::Usa { argumentos, .. } if argumentos == "{}"));
    let otra = json!({"id": 3, "method": "tools/call", "params": {"name": "borrar_el_mac"}});
    assert_eq!(dice(&mut s, &otra)["error"]["code"], -32602);
    assert_eq!(
        dice(&mut s, &json!({"id": 4, "method": "resources/list"}))["error"]["code"],
        -32601
    );
    assert!(matches!(s.atender(b"{no"), Paso::Dice(v) if v["error"]["code"] == -32700));
}

/// Todas las que se enseñan son de las que hace Undine, y no falta ninguna de las que no son solo suyas.
#[test]
fn son_las_mismas_que_las_de_undine() {
    use undaload_brain::agente::{directo, grupos::Grupos};
    let suyas = directo::herramientas(Grupos::todos());
    let suyas = suyas.as_array().expect("lista").len();
    let de_undine = suyas - HERRAMIENTAS.len();
    assert_eq!(de_undine, 2, "«plan» y «habilidad»");
}

/// Apagada de fábrica; el primero que llama no entra, se ve en Ajustes, y entra cuando lo dice la persona.
#[test]
fn nadie_entra_hasta_que_lo_diga_la_persona() {
    let mut s = State::default();
    let llama = |s: &mut State, quien: &str| {
        let (deja, mut dejan) = oneshot::channel();
        let clave = format!("firma de {quien}");
        recibir(s, Suceso::Llama(quien.to_owned(), clave, deja));
        dejan.try_recv().expect("contesta al momento")
    };
    assert!(!s.preferencias.puerta, "de fábrica");
    assert!(!llama(&mut s, "uno") && s.preferencias.puerta_de.is_empty());
    s.preferencias.puerta = true;
    assert!(!llama(&mut s, "uno") && !llama(&mut s, "uno"));
    assert_eq!(s.preferencias.puerta_de.len(), 1);
    assert!(s.aviso.as_ref().is_some_and(|a| a.texto.contains("«uno»")));
    dejar(&mut s, "firma de uno");
    assert!(llama(&mut s, "uno") && !llama(&mut s, "otro"));
    dejar(&mut s, "firma de uno");
    assert!(!llama(&mut s, "uno"), "y se le puede quitar");
}

/// Con treinta apuntados ya no se avisaba de nadie más, ni se le podía dejar entrar.
#[test]
fn con_la_lista_llena_se_olvida_al_mas_antiguo_de_los_que_no_entran() {
    let mut s = State::default();
    s.preferencias.puerta = true;
    let llama =
        |s: &mut State, n: usize| se_le_deja(s, format!("programa {n}"), format!("firma {n}"));
    let esta = |s: &State, n: usize| {
        let suya = format!("firma {n}");
        s.preferencias.puerta_de.iter().any(|d| d.clave == suya)
    };
    for n in 0..CONOCIDOS {
        assert!(!llama(&mut s, n));
    }
    // El más antiguo de todos entra: ese se queda.
    dejar(&mut s, "firma 0");
    s.aviso = None;
    let nuevo = CONOCIDOS;
    assert!(!llama(&mut s, nuevo), "aún no se le ha dejado");
    let dice = format!("«programa {nuevo}»");
    assert!(s.aviso.as_ref().is_some_and(|a| a.texto.contains(&dice)));
    assert_eq!(s.preferencias.puerta_de.len(), CONOCIDOS);
    assert!(esta(&s, 0) && !esta(&s, 1) && esta(&s, 2) && esta(&s, nuevo));
    dejar(&mut s, &format!("firma {nuevo}"));
    assert!(llama(&mut s, nuevo) && llama(&mut s, 0));

    // Si entran todos no se olvida a ninguno, y uno nuevo también se apunta.
    s.preferencias
        .puerta_de
        .iter_mut()
        .for_each(|d| d.entra = true);
    for n in [nuevo + 1, nuevo + 2] {
        assert!(!llama(&mut s, n) && esta(&s, n));
    }
    assert!(!esta(&s, nuevo + 1), "solo queda el último que ha llamado");
    assert_eq!(s.preferencias.puerta_de.len(), CONOCIDOS + 1);
    assert!(esta(&s, 0) && esta(&s, 2) && esta(&s, nuevo));
}

/// A uno se le deja entrar. Otro programa que diga llamarse igual es otro, y no entra; ni uno del que macOS no sepa nada.
#[test]
fn quien_dice_llamarse_como_otro_no_entra() {
    let mut s = State::default();
    s.preferencias.puerta = true;
    let en = undaload_encierro::carpeta_corta().join(format!("puerta-otro-{}", std::process::id()));
    let _ = std::fs::remove_file(&en);
    s.entorno.lanzar(escuchar(en.clone(), s.entorno.buzon()));
    let limite = std::time::Instant::now() + Duration::from_secs(10);
    while !en.exists() {
        assert!(std::time::Instant::now() < limite, "no se abre");
        std::thread::sleep(Duration::from_millis(10));
    }
    let pide = "{\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Terminal\"}}}\n\
                {\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"descargas\"}}\n";
    // Dice llamarse «Terminal» y pide algo. Da si se le ha dejado.
    let llama = |s: &mut State, programa: &str, palabras: &[&str]| {
        use std::io::Write as _;
        let mut suyo = std::process::Command::new(programa)
            .args(palabras)
            .arg(&en)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("arranca");
        let escribe = suyo.stdin.as_mut().expect("entrada");
        escribe.write_all(pide.as_bytes()).expect("escribe");
        let entra = loop {
            assert!(std::time::Instant::now() < limite, "no llega a pedir");
            let llega = s.entorno.siguiente_evento();
            let Some(Evento::Puerta(Suceso::Llama(quien, clave, responde))) = llega else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let entra = se_le_deja(s, quien, clave);
            let _ = responde.send(entra);
            break entra;
        };
        let _ = suyo.kill();
        let _ = suyo.wait();
        entra
    };
    let nc: (&str, &[&str]) = ("/usr/bin/nc", &["-U"]);
    let por_perl = "use IO::Socket::UNIX; my $s = IO::Socket::UNIX->new(Peer => $ARGV[0]); \
                    print $s $_ while <STDIN>; $s->flush; sleep 20";
    assert!(!llama(&mut s, nc.0, nc.1), "la primera vez, a nadie");
    let clave = s.preferencias.puerta_de[0].clave.clone();
    dejar(&mut s, &clave);
    assert!(llama(&mut s, nc.0, nc.1), "es el mismo");
    assert!(
        !llama(&mut s, "/usr/bin/perl", &["-e", por_perl]),
        "es otro, aunque se llame igual"
    );
    assert_eq!(s.preferencias.puerta_de.len(), 2);
    assert!(!se_le_deja(&mut s, "Terminal".to_owned(), String::new()));
    let _ = std::fs::remove_file(en);
}

/// Por el enchufe de verdad: solo lo abre la persona, y contesta a lo que no necesita permiso.
#[test]
fn por_el_enchufe_se_habla_de_linea_en_linea() {
    // El estado lleva su propio Tokio, que no se puede soltar dentro de otro.
    let s = State::default();
    let hablar = se_habla(s.entorno.buzon());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("Tokio")
        .block_on(hablar);
}

async fn se_habla(buzon: Buzon) {
    let carpeta = std::env::temp_dir().join(format!("puerta-{}", std::process::id()));
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join("p");
    std::fs::write(&ruta, "de la vez anterior").expect("resto");
    let (oyente, de_quien) = abrir(&ruta).expect("se abre");
    let modo = std::fs::metadata(&ruta).expect("está").permissions().mode();
    assert_eq!(modo & 0o777, 0o600);
    let mut fuera = UnixStream::connect(&ruta).await.expect("entra");
    let (dentro, _) = oyente.accept().await.expect("llega");
    assert_eq!(dentro.peer_cred().expect("quién").uid(), de_quien);
    let atiende = tokio::spawn(una(dentro, buzon));
    fuera
        .write_all(
            b"{\"id\":1,\"method\":\"ping\"}\n{\"method\":\"x\"}\n{\"id\":2,\"method\":\"ping\"}\n",
        )
        .await
        .expect("escribe");
    let mut lineas = BufReader::new(&mut fuera).lines();
    for id in [1, 2] {
        let dice = lineas.next_line().await.expect("lee").expect("línea");
        let dice: Value = serde_json::from_str(&dice).expect("JSON");
        assert_eq!((&dice["id"], &dice["result"]), (&json!(id), &json!({})));
    }
    drop(lineas);
    drop(fuera);
    atiende.await.expect("al colgar, acaba");
    let _ = std::fs::remove_dir_all(carpeta);
}
