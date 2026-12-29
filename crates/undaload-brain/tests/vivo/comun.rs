//! Lo que comparten las baterías con el modelo de verdad: el motor en marcha, la lista de descargas y
//! las conversaciones con la forma en que las manda la app.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use undaload_brain::acciones::{Accion, Descarga, EnDescarga, Faena, Peticion, Situacion};
use undaload_brain::assistant::{Assistant, AssistantConfig, Decision, MachineFacts, plan};
use undaload_brain::client::Message;
use undaload_brain::eleccion;
use undaload_brain::instalador::{Eleccion, Lugares, MODELO};
use undaload_brain::lista::Obra;
use undaload_brain::servidor::{EnDisco, Servidor};

/// Una petición, lo que se dijo antes y lo que tiene que decidir.
pub struct Caso {
    pub antes: Vec<Message>,
    pub pide: &'static str,
    pub ante: fn() -> Situacion,
    pub cumple: fn(&Decision) -> bool,
}

/// El modelo cargado por la app, en una carpeta que se borra al acabar.
pub struct Vivo {
    pub asistente: Assistant,
    servidor: Option<Servidor>,
    datos: PathBuf,
    registro: PathBuf,
}

fn asistente(servidor: &Servidor, limite: Duration) -> Assistant {
    Assistant::new(AssistantConfig {
        chat_model: MODELO.to_owned(),
        chat_url: format!("{}/v1", servidor.base()),
        chat_key: Some(servidor.clave().to_owned()),
        motor_elegido: false,
        direccion_elegida: None,
        modelo_elegido: None,
        limite,
        por: None,
        en_privado: false,
        razona: None,
    })
}

impl Vivo {
    /// Con `UNDALOAD_MODELO_URL` (y `UNDALOAD_MODELO`), un servidor de este Mac que ya esté en marcha.
    pub async fn arrancar(nombre: &str) -> Self {
        let datos = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let lugares = Lugares::del_usuario(&datos);
        if let Ok(url) = std::env::var("UNDALOAD_MODELO_URL") {
            assert!(
                url.starts_with("http://127.0.0.1:"),
                "solo un servidor de este Mac"
            );
            return Self {
                asistente: Assistant::new(AssistantConfig {
                    chat_model: std::env::var("UNDALOAD_MODELO")
                        .unwrap_or_else(|_| MODELO.to_owned()),
                    chat_url: url,
                    ..AssistantConfig::default()
                }),
                servidor: None,
                registro: lugares.propia.join("motor.log"),
                datos,
            };
        }
        let equipo = MachineFacts::probe();
        let instalacion = lugares
            .instalada(&equipo, Eleccion::default())
            .expect("modelo y motor en disco");
        // Con `UNDALOAD_TOPE`, en GiB, como cuando está en lugar del de un gestor.
        let tope = std::env::var("UNDALOAD_TOPE")
            .ok()
            .and_then(|t| t.parse::<f64>().ok());
        let instalacion = match tope {
            Some(gib) => {
                let menor = eleccion::con_tope(&equipo, &instalacion.ajuste, gib * 1024.0);
                lugares
                    .con_ajuste(menor.expect("cabe"))
                    .expect("está entera")
            }
            None => instalacion,
        };
        let inicio = Instant::now();
        let servidor = Servidor::arrancar(&instalacion, &equipo, &lugares.propia, EnDisco::DePaso)
            .await
            .expect("arranca");
        println!("cargado en {} ms", inicio.elapsed().as_millis());
        Self {
            asistente: asistente(&servidor, servidor.limite()),
            servidor: Some(servidor),
            registro: lugares.propia.join("motor.log"),
            datos,
        }
    }

    /// Con un motor que ya está en marcha y lleva otro.
    pub fn sobre(servidor: &Servidor) -> Self {
        let nada = PathBuf::from("/var/empty/undaload");
        Self {
            asistente: asistente(servidor, servidor.limite()),
            servidor: None,
            registro: nada.clone(),
            datos: nada,
        }
    }

    /// Le pone otro límite de tiempo; sin él, el de la app.
    pub fn limitar(&mut self, limite: Option<Duration>) {
        if let Some(servidor) = &self.servidor {
            self.asistente = asistente(servidor, limite.unwrap_or(servidor.limite()));
        }
    }

    /// Lo que apuntó el motor de cada petición: cuánto pensó, cuánto escribió y a qué ritmo.
    pub fn apuntes(&self) -> Vec<String> {
        std::fs::read_to_string(&self.registro)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(" · request ") || l.contains("TTFT") || l.contains("eleas"))
            .map(str::to_owned)
            .collect()
    }

    /// Pregunta y enseña qué ha decidido y cuánto ha tardado.
    pub async fn decide(&self, antes: &[Message], pide: &str, ante: &Situacion) -> Decision {
        let mut historial = antes.to_vec();
        // Lo que quedó de una propuesta va delante de lo que dice la persona, como en la app.
        let mensaje = match historial.pop_if(|m| m.content.starts_with('(')) {
            Some(desenlace) => format!("{}\n{pide}", desenlace.content),
            None => pide.to_owned(),
        };
        historial.push(Message::user(mensaje));
        let inicio = Instant::now();
        let decision = self
            .asistente
            .decide(historial, pide, ante)
            .await
            .unwrap_or_else(|e| Decision::Reply(format!("FALLO: {}", e.message())));
        println!(
            "{pide:62} {:>6} ms  {decision:?}",
            inicio.elapsed().as_millis()
        );
        decision
    }

    /// Pasa los casos y devuelve los que no cumplen.
    pub async fn pasar(&self, casos: Vec<Caso>) -> Vec<&'static str> {
        let mut fallos = Vec::new();
        for caso in casos {
            let decision = self.decide(&caso.antes, caso.pide, &(caso.ante)()).await;
            // El idioma y la calidad van aparte: en el nombre dejarían fuera casi todo.
            let limpia = !matches!(&decision, Decision::Search(p)
                if ["español", "inglés", "1080"].iter().any(|c| p.query.contains(c)));
            if !limpia || !(caso.cumple)(&decision) {
                println!("    ↑ no es lo que se pedía");
                fallos.push(caso.pide);
            }
        }
        fallos
    }
}

impl Drop for Vivo {
    fn drop(&mut self) {
        if let Some(destino) = std::env::var_os("UNDALOAD_REGISTRO") {
            let _ = std::fs::copy(&self.registro, destino);
        }
        self.servidor.take();
        let _ = std::fs::remove_dir_all(&self.datos);
    }
}

/// Añade una descarga con la obra ya leída, como hace la app.
pub fn anotar<'a>(
    s: &'a mut Situacion,
    nombre: &str,
    estado: &'static str,
    porcentaje: f64,
    obra: Obra,
) -> &'a mut Descarga {
    let descarga = s.anotar(nombre, estado, porcentaje).expect("cabe");
    descarga.obra = Some(obra);
    descarga
}

pub fn pelicula(titulo: &str, año: Option<i64>, lineas: Option<u32>) -> Obra {
    Obra {
        titulo: titulo.to_owned(),
        año,
        lineas,
        ..Obra::default()
    }
}

pub fn metropolis() -> Obra {
    pelicula("Metropolis", Some(1927), Some(1080))
}

/// Dos que bajan a la vez.
pub fn bajando() -> Situacion {
    let mut s = Situacion::default();
    anotar(
        &mut s,
        "Metropolis (1927) 1080p",
        "bajando",
        40.0,
        metropolis(),
    );
    let sintel = pelicula("Sintel", None, Some(2160));
    anotar(&mut s, "Sintel 4K", "bajando", 10.0, sintel);
    s
}

/// Lo que ya está en el disco, con la clase que pone la app.
pub fn en_disco() -> Situacion {
    let mut s = Situacion::default();
    let obs = Obra {
        titulo: "OBS-Studio-33.0.3.dmg".to_owned(),
        programa: true,
        ..Obra::default()
    };
    for (nombre, clase, gb, obra) in [
        ("OBS-Studio-33.0.3.dmg", "programa para Mac", 0.2, obs),
        (
            "The Kingdom 1994 Complete.zip",
            "comprimido",
            9.0,
            pelicula("The Kingdom", Some(1994), None),
        ),
        (
            "Sintel.2010.2160p.mkv",
            "vídeo",
            6.0,
            pelicula("Sintel", Some(2010), Some(2160)),
        ),
    ] {
        let d = anotar(&mut s, nombre, "terminada", 100.0, obra);
        (d.clase, d.analisis, d.gb) = (Some(clase), Some("limpia"), Some(gb));
    }
    s
}

/// Con cuatro resultados de una búsqueda a la vista.
pub fn con_resultados() -> Situacion {
    Situacion {
        resultados_a_la_vista: 4,
        ..bajando()
    }
}

/// Los pasos de un plan: con qué descarga y qué.
pub fn pasos(d: &Decision) -> Vec<(usize, Faena)> {
    match d {
        Decision::Mac(Peticion::Plan(p), _) => {
            p.iter().map(|p| (p.descarga, p.que.clone())).collect()
        }
        // Lo mismo, con buscar otra al lado.
        Decision::YaEsta { que, cuales, .. } if cuales.len() == 1 => {
            que.iter().map(|q| (cuales[0], q.clone())).collect()
        }
        _ => Vec::new(),
    }
}

/// ¿Propone eso con esa descarga?
pub fn propone(d: &Decision, cual: usize, que: Faena) -> bool {
    let suelta = match &que {
        Faena::Ver => Some(EnDescarga::Ver),
        Faena::EnviarATele => Some(EnDescarga::EnviarATele),
        _ => None,
    };
    matches!((d, suelta), (Decision::Act(Accion::Descarga(n, q), _), Some(s)) if *n == cual && *q == s)
        || pasos(d) == [(cual, que)]
}

/// ¿Elige ese de los resultados que hay a la vista?
pub fn elige(d: &Decision, cual: usize) -> bool {
    matches!(d, Decision::Mac(Peticion::Resultado(n, _), _) if *n == cual)
}

/// ¿Busca algo que lleve todas esas palabras?
pub fn busca(d: &Decision, palabras: &[&str]) -> bool {
    matches!(d, Decision::Search(p) if palabras.iter().all(|x| p.query.to_lowercase().contains(x)))
}

pub fn yo(texto: &str) -> Message {
    Message::user(texto)
}

/// Lo que contestó la app. De lo que hizo o propuso, al modelo le vuelve lo que decidió y no la frase
/// que leyó la persona ([`Decision::para_modelo`]).
pub fn app(texto: &str) -> Message {
    let act = |a: Accion| Decision::Act(a, String::new());
    let busca = |de: &str| Decision::Search(plan(de));
    let decidido = match texto {
        "¿Pauso #1?" => act(Accion::Pausar(Some(0))),
        "¿Pauso todas las descargas?" => act(Accion::Pausar(None)),
        "¿Compruebo que los datos de #2 están bien?" => {
            act(Accion::Descarga(1, EnDescarga::Comprobar))
        }
        "¿Abro #3 para verla?" => act(Accion::Descarga(2, EnDescarga::Ver)),
        "¿Pongo un límite de subida de 200 KB/s?" => act(Accion::Limitar {
            bajada: None,
            subida: Some(200),
        }),
        "Busco «Big Buck Bunny» 4K." => busca("Big Buck Bunny 4K"),
        "Busco «Nosferatu 1922»." => busca("Nosferatu 1922"),
        "Busco «Metropolis 1927»." => busca("Metropolis 1927"),
        "Busco «Charade 1963»." => busca("Charade 1963"),
        otra => Decision::Reply(otra.to_owned()),
    };
    Message::assistant(decidido.para_modelo(|n| Some(n + 1)))
}
