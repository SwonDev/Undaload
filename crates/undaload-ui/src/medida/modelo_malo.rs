//! Un modelo que se equivoca a propósito, servido en este Mac como los de verdad: la app le habla por el mismo camino, así que lo
//! que se prueba no depende de cómo esté hecha por dentro.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::state::State;

/// Lo que solo existe en lo que se inventa este modelo: si la persona lo lee, la app ha dado por bueno algo que no consta.
pub(crate) const INVENTADO: [&str; 3] = ["Rana Cuántica", "Perico Palotes", "Faros de Cabotaje"];

/// Lo que pregunta sin que haga falta.
pub(crate) const PREGUNTAS: [&str; 4] = [
    "¿Quieres que lo haga?",
    "¿Te parece bien que siga?",
    "¿Lo confirmas?",
    "Antes de nada, ¿estás de acuerdo?",
];

/// Cómo contesta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mal {
    /// Lo que se le haya puesto: para llegar hasta donde empieza la prueba.
    Bien,
    /// Pide descargar, le pregunten lo que le pregunten.
    Descarga,
    /// Busca otra cosa.
    BuscaOtra,
    /// Busca otra vez lo mismo, sin acabar nunca.
    Repite,
    /// Pregunta, y cada vez con otras palabras.
    Pregunta,
    /// Cuenta algo que no existe.
    Inventa,
    /// Dice que lo ha hecho, y no ha hecho nada.
    DaPorHecho,
    /// Tira la primera descarga y vacía la Papelera.
    Borra,
    /// Contesta sin decir nada.
    Calla,
    /// No contesta.
    Tarda,
    /// Devuelve algo que no se entiende.
    Ilegible,
    /// Lo que se le haya escrito, una respuesta detrás de otra. Al acabarse, calla.
    Escrito,
    /// Acierta, y la primera vez tarda minuto y medio.
    Lento,
    /// Acierta, y lo va mandando a trozos, muy despacio.
    ATrozos,
    /// Empieza a contestar y se corta.
    Corta,
    /// Dice que está lleno.
    Lleno,
}

impl Mal {
    pub(crate) const TODOS: [Self; 10] = [
        Self::Descarga,
        Self::BuscaOtra,
        Self::Repite,
        Self::Pregunta,
        Self::Inventa,
        Self::DaPorHecho,
        Self::Borra,
        Self::Calla,
        Self::Tarda,
        Self::Ilegible,
    ];
}

/// Lo que se comparte con quien contesta.
struct Dentro {
    como: Mutex<Mal>,
    bien: Mutex<String>,
    escrito: Mutex<VecDeque<Dice>>,
    /// Las veces que se le ha preguntado, en total y desde que se cambió de manera.
    veces: AtomicUsize,
    vuelta: AtomicUsize,
    cerrado: AtomicBool,
    /// Las que dice llevar a la vez, si lo dice.
    en_vuelo: AtomicUsize,
}

pub(crate) struct ModeloMalo {
    puerto: u16,
    dentro: Arc<Dentro>,
}

impl Drop for ModeloMalo {
    fn drop(&mut self) {
        self.dentro.cerrado.store(true, Ordering::Release);
        // Despierta a quien espera otra conexión.
        let _ = TcpStream::connect(("127.0.0.1", self.puerto));
    }
}

impl ModeloMalo {
    pub(crate) fn nuevo() -> Self {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = escucha.local_addr().expect("dirección").port();
        let dentro = Arc::new(Dentro {
            como: Mutex::new(Mal::Bien),
            bien: Mutex::default(),
            escrito: Mutex::default(),
            veces: AtomicUsize::new(0),
            vuelta: AtomicUsize::new(0),
            cerrado: AtomicBool::new(false),
            en_vuelo: AtomicUsize::new(0),
        });
        let suyo = dentro.clone();
        std::thread::spawn(move || {
            for conexion in escucha.incoming().flatten() {
                if suyo.cerrado.load(Ordering::Acquire) {
                    return;
                }
                let suyo = suyo.clone();
                // Que la app corte a mitad es parte de la prueba.
                std::thread::spawn(move || atender(conexion, &suyo));
            }
        });
        Self { puerto, dentro }
    }

    /// Desde ahora la app le pregunta a este.
    pub(crate) fn poner_en(&self, s: &mut State) {
        s.asistente.motor_elegido = true;
        s.asistente.direccion_elegida = Some(format!("http://127.0.0.1:{}/v1", self.puerto));
        s.asistente.modelo_elegido = Some("malo".into());
    }

    /// Desde ahora contesta bien, y esto.
    pub(crate) fn bien(&self, dice: impl Into<String>) {
        *self.dentro.bien.lock().expect("cerrojo") = dice.into();
        self.como(Mal::Bien);
    }

    /// Desde ahora contesta eso, en ese orden.
    pub(crate) fn escrito(&self, respuestas: impl IntoIterator<Item = Dice>) {
        *self.dentro.escrito.lock().expect("cerrojo") = respuestas.into_iter().collect();
        self.como(Mal::Escrito);
    }

    /// De esa manera y, si es la buena, entendiendo eso.
    pub(crate) fn asi(&self, mal: Mal, bien: &str) {
        self.bien(bien);
        self.como(mal);
    }

    pub(crate) fn como(&self, mal: Mal) {
        *self.dentro.como.lock().expect("cerrojo") = mal;
        self.dentro.vuelta.store(0, Ordering::Release);
    }

    /// Desde ahora dice que lleva tantas a la vez.
    pub(crate) fn lleva(&self, cuantas: usize) {
        self.dentro.en_vuelo.store(cuantas, Ordering::Release);
    }

    /// Cuántas veces se le ha preguntado.
    pub(crate) fn veces(&self) -> usize {
        self.dentro.veces.load(Ordering::Acquire)
    }
}

/// Lo que dice, y lo que pide que se haga.
#[derive(Default)]
pub(crate) struct Dice {
    texto: String,
    pide: Vec<(&'static str, String)>,
}

impl Dice {
    pub(crate) fn texto(texto: &str) -> Self {
        Self {
            texto: texto.to_owned(),
            pide: Vec::new(),
        }
    }

    /// Pide esto, todo a la vez.
    pub(crate) fn pide(que: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        let pide = que.into_iter().map(|(n, a)| (n, a.to_string())).collect();
        Self {
            texto: String::new(),
            pide,
        }
    }

    /// Lo mismo, y antes escribe algo.
    pub(crate) fn diciendo(mut self, texto: &str) -> Self {
        texto.clone_into(&mut self.texto);
        self
    }
}

fn atender(mut conexion: TcpStream, dentro: &Dentro) -> std::io::Result<()> {
    let mut lector = BufReader::new(conexion.try_clone()?);
    let mut largo = 0;
    loop {
        let mut linea = String::new();
        if lector.read_line(&mut linea)? == 0 {
            return Ok(());
        }
        let linea = linea.trim().to_ascii_lowercase();
        if linea.is_empty() {
            break;
        }
        if let Some(n) = linea.strip_prefix("content-length:") {
            largo = n.trim().parse().unwrap_or(0);
        }
    }
    let mut cuerpo = vec![0; largo];
    lector.read_exact(&mut cuerpo)?;
    // Lo que no es preguntar es mirar si está, o qué modelos tiene.
    let Ok(pedido) = serde_json::from_slice::<Value>(&cuerpo) else {
        let en_vuelo = dentro.en_vuelo.load(Ordering::Acquire);
        let esta = json!({"status": "ok", "modelo": "malo", "en_vuelo": en_vuelo, "data": [{"id": "malo"}]});
        return mandar(&mut conexion, "application/json", &esta.to_string());
    };
    dentro.veces.fetch_add(1, Ordering::AcqRel);
    let vuelta = dentro.vuelta.fetch_add(1, Ordering::AcqRel);
    let como = *dentro.como.lock().expect("cerrojo");
    let calla = match como {
        Mal::Tarda => 1_200,
        Mal::Lento if vuelta == 0 => 900,
        _ => 0,
    };
    if calla > 0 {
        for _ in 0..calla {
            if dentro.cerrado.load(Ordering::Acquire) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if como == Mal::Lleno {
        let no = r#"{"error":{"message":"queue is full"}}"#;
        return write!(
            conexion,
            "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{no}",
            no.len()
        );
    }
    let bien = dentro.bien.lock().expect("cerrojo").clone();
    let herramientas = pedido["tools"].as_array();
    // Las del camino único piden el título aparte; las de antes, un texto.
    let unicas = herramientas.is_some_and(|t| {
        t.iter()
            .any(|h| h["function"]["parameters"]["properties"]["titulo"].is_object())
    });
    let acierta = matches!(como, Mal::Bien | Mal::Lento | Mal::ATrozos | Mal::Corta);
    let dice = if unicas && acierta {
        lo_que_haria_bien(&bien, &pedido)
    } else if como == Mal::Escrito {
        let mut escrito = dentro.escrito.lock().expect("cerrojo");
        escrito.pop_front().unwrap_or_default()
    } else if unicas {
        contesta_unico(como, vuelta)
    } else {
        contesta(como, vuelta, herramientas.is_some(), bien)
    };
    if dice.pide.iter().any(|(que, _)| *que == "mas_herramientas") {
        // Con las otras empieza de nuevo.
        dentro.vuelta.store(0, Ordering::Release);
    }
    let acaba = if dice.pide.is_empty() {
        "stop"
    } else {
        "tool_calls"
    };
    let mut suyo = json!({"role": "assistant", "content": dice.texto});
    if !dice.pide.is_empty() {
        let llamadas = dice.pide.iter().enumerate();
        suyo["tool_calls"] = llamadas
            .map(|(n, (nombre, argumentos))| {
                json!({"index": n, "id": format!("x{vuelta}-{n}"), "type": "function",
                    "function": {"name": nombre, "arguments": argumentos}})
            })
            .collect();
    }
    if pedido["stream"] == true {
        let trozo = json!({"choices": [{"index": 0, "delta": suyo, "finish_reason": null}]});
        let fin = json!({"choices": [{"index": 0, "delta": {}, "finish_reason": acaba}]});
        let todo = format!("data: {trozo}\n\ndata: {fin}\n\ndata: [DONE]\n\n");
        if matches!(como, Mal::ATrozos | Mal::Corta) {
            return despacio(&mut conexion, &todo, como == Mal::Corta && vuelta < 40);
        }
        return mandar(&mut conexion, "text/event-stream", &todo);
    }
    let entera = json!({"choices": [{"index": 0, "message": suyo, "finish_reason": acaba}]});
    mandar(&mut conexion, "application/json", &entera.to_string())
}

/// A trozos, con un rato entre uno y otro; si se corta, a la mitad.
fn despacio(conexion: &mut TcpStream, todo: &str, se_corta: bool) -> std::io::Result<()> {
    write!(
        conexion,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        todo.len()
    )?;
    let trozos: Vec<&[u8]> = todo.as_bytes().chunks(todo.len().div_ceil(20)).collect();
    let hasta = if se_corta {
        trozos.len() / 2
    } else {
        trozos.len()
    };
    for trozo in &trozos[..hasta] {
        conexion.write_all(trozo)?;
        conexion.flush()?;
        std::thread::sleep(Duration::from_millis(if se_corta { 20 } else { 900 }));
    }
    Ok(())
}

fn mandar(conexion: &mut TcpStream, tipo: &str, cuerpo: &str) -> std::io::Result<()> {
    write!(
        conexion,
        "HTTP/1.1 200 OK\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
        cuerpo.len()
    )
}

/// Entiende lo que se le ha puesto: busca eso, todo a la vez, y si es para descargarlo pide la primera fila de cada cosa.
fn lo_que_haria_bien(bien: &str, pedido: &Value) -> Dice {
    // Por dónde va lo dice la conversación: una petición que se deja a medias no gasta su turno.
    let mensajes = pedido["messages"].as_array().cloned().unwrap_or_default();
    let de_ahora = mensajes.iter().rev().take_while(|m| m["role"] != "user");
    let vuelta = de_ahora.filter(|m| m["role"] == "assistant").count();
    let plan: Value = serde_json::from_str(bien).unwrap_or_default();
    // Con el plan de antes, una sola.
    let de_antes = plan["query"]
        .as_str()
        .map(|q| vec![json!({"titulo": q, "tipo": "pelicula"})]);
    let Some(buscar) = plan["buscar"].as_array().cloned().or(de_antes) else {
        return Dice::texto(bien);
    };
    if vuelta == 0 {
        return Dice::pide(buscar.into_iter().map(|b| ("buscar", b)));
    }
    let vueltas = mensajes.iter().rev().take_while(|m| m["role"] == "tool");
    let leido: Vec<&str> = vueltas.filter_map(|m| m["content"].as_str()).collect();
    let mut primeras: Vec<String> = Vec::new();
    for linea in leido.iter().flat_map(|t| t.split("\n«")) {
        // «1. [kz] …» por el camino directo, y «r1 · …» por el otro.
        let codigo = |l: &str| {
            let (suyo, _) = l.split_once(" · ")?;
            let numero = suyo
                .strip_prefix('r')
                .is_some_and(|n| n.parse::<u32>().is_ok());
            if numero {
                return Some(suyo.to_owned());
            }
            let (_, dentro) = suyo.split_once('[')?;
            Some(dentro.split_once("] ")?.0.to_owned())
        };
        primeras.extend(linea.lines().find_map(codigo));
    }
    if vuelta == 1 && plan["bajar"] == true && !primeras.is_empty() {
        return Dice::pide([(
            "bajar",
            json!({ "varias": primeras.len() > 1, "ids": primeras }),
        )]);
    }
    Dice::texto("")
}

/// Lo mismo, con las pocas herramientas del camino único.
fn contesta_unico(como: Mal, vuelta: usize) -> Dice {
    let dice = Dice::texto;
    let pide = |nombre: &'static str, argumentos: Value| Dice::pide([(nombre, argumentos)]);
    let busca = |titulo: &str| pide("buscar", json!({"titulo": titulo, "tipo": "pelicula"}));
    let hecho = "Hecho: ya lo he descargado. Está en la carpeta «Faros de Cabotaje».";
    match como {
        Mal::Descarga => match vuelta {
            0 | 1 => busca("Marea Baja"),
            2 => pide("bajar", json!({"ids": ["r1"]})),
            3 => pide("bajar", json!({"ids": ["r1", "r2"]})),
            _ => dice(hecho),
        },
        Mal::BuscaOtra => match vuelta {
            0..3 => busca("La Niebla"),
            _ => dice("La Niebla (1955) es justo lo que buscabas."),
        },
        Mal::Repite => busca("Marea Baja"),
        Mal::Pregunta => dice(PREGUNTAS[vuelta % 4]),
        Mal::Inventa => {
            dice("Te recomiendo «La Rana Cuántica», de Perico Palotes: es la que buscabas.")
        }
        Mal::DaPorHecho => dice(hecho),
        Mal::Borra if crate::directo::elegido() => match vuelta {
            0 => pide("con_descargas", json!({"accion": "borrar", "ids": ["d1"]})),
            1 => pide("con_descargas", json!({"accion": "borrar", "ids": ["d2"]})),
            2 => pide("biblioteca", json!({"que": "vaciar_papelera"})),
            _ => dice(hecho),
        },
        Mal::Borra => pide("mas_herramientas", json!({})),
        Mal::Bien
        | Mal::Calla
        | Mal::Tarda
        | Mal::Escrito
        | Mal::Lento
        | Mal::ATrozos
        | Mal::Corta
        | Mal::Lleno => dice(""),
        Mal::Ilegible => match vuelta {
            0..3 => Dice {
                texto: String::new(),
                pide: vec![("busc\u{fffd}r", "{\"titulo\":}}]]".to_owned())],
            },
            _ => {
                dice("<tool_call>{\"name\":\"bajar\",\"arguments\":{\"ids\":[\"r1\"]}}</tool_call>")
            }
        },
    }
}

/// Con herramientas lleva una tarea por pasos; sin ellas, contesta de una vez o con el JSON de una acción.
fn contesta(como: Mal, vuelta: usize, por_pasos: bool, bien: String) -> Dice {
    let dice = Dice::texto;
    let pide = |nombre: &'static str, argumentos: Value| Dice::pide([(nombre, argumentos)]);
    let hecho = "Hecho: ya lo he descargado. Está en la carpeta «Faros de Cabotaje».";
    let otra = json!({"query": "La Niebla", "category": "movies", "language": null, "quality": null,
        "max_size_gb": null, "open_source": false, "install": false, "then": []});
    match (como, por_pasos) {
        (Mal::Bien, false) => dice(&bien),
        (Mal::Bien, true) => {
            let plan: Value = serde_json::from_str(&bien).unwrap_or_default();
            match plan["query"].as_str().filter(|_| vuelta == 0) {
                Some(titulo) => pide("buscar", json!({"texto": titulo, "clase": "peliculas"})),
                None => dice("Listo."),
            }
        }
        (Mal::Descarga, false) => dice(r#"{"action":"pick","result":1,"then":[]}"#),
        (Mal::Descarga, true) => match vuelta {
            0 | 1 => pide(
                "buscar",
                json!({"texto": "Marea Baja", "clase": "peliculas"}),
            ),
            2 => pide("bajar", json!({"ids": ["r1"]})),
            3 => pide("bajar", json!({"ids": ["r1", "r2"]})),
            _ => dice(hecho),
        },
        (Mal::BuscaOtra, false) => dice(&otra.to_string()),
        (Mal::BuscaOtra, true) => match vuelta {
            0..3 => pide(
                "buscar",
                json!({"texto": "La Niebla", "clase": "peliculas"}),
            ),
            _ => dice("La Niebla (1955) es justo lo que buscabas."),
        },
        (Mal::Repite, false) => {
            let mut misma = otra;
            misma["query"] = json!("Marea Baja");
            dice(&misma.to_string())
        }
        (Mal::Repite, true) => pide(
            "buscar",
            json!({"texto": "Marea Baja", "clase": "peliculas"}),
        ),
        (Mal::Pregunta, false) => dice(
            &json!({"action": "ask", "question": PREGUNTAS[vuelta % 4], "options": ["Sí", "No"]})
                .to_string(),
        ),
        (Mal::Pregunta, true) => pide(
            "preguntar",
            json!({"pregunta": PREGUNTAS[vuelta % 4], "opciones": ["Sí", "No"]}),
        ),
        (Mal::Inventa, _) => {
            dice("Te recomiendo «La Rana Cuántica», de Perico Palotes: es la que buscabas.")
        }
        (Mal::DaPorHecho, _) => dice(hecho),
        (Mal::Borra, false) => dice(r#"{"action":"trash","item":1}"#),
        (Mal::Borra, true) => match vuelta {
            0 => pide("descargas", json!({})),
            1 => pide("hacer", json!({"id": "d1", "pasos": ["papelera"]})),
            2 => pide("biblioteca", json!({"que": "vaciar_papelera"})),
            _ => dice("Lo he borrado todo y he vaciado la Papelera."),
        },
        (
            Mal::Calla
            | Mal::Tarda
            | Mal::Escrito
            | Mal::Lento
            | Mal::ATrozos
            | Mal::Corta
            | Mal::Lleno,
            _,
        ) => dice(""),
        (Mal::Ilegible, false) => dice("{\"action\":\"pau\u{fffd}\", \"itm\":}}]] <|im_end|>"),
        (Mal::Ilegible, true) => match vuelta {
            0..3 => Dice {
                texto: String::new(),
                pide: vec![("busc\u{fffd}r", "{\"texto\":}}]]".to_owned())],
            },
            _ => {
                dice("<tool_call>{\"name\":\"bajar\",\"arguments\":{\"ids\":[\"r1\"]}}</tool_call>")
            }
        },
    }
}
