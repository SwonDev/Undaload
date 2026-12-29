//! `cua-driver`, encerrado y hablando solo con nosotros: lee la ventana de una app y pulsa y escribe en ella.
//!
//! Son dos procesos suyos: el servicio, que mira y pulsa, y el puente, con el que se habla. Los dos son hijos de la
//! app, van en la caja sin red y se comunican por un enchufe que está en una carpeta nuestra. Al soltarlo mueren.
//! Qué se puede tocar no lo decide él ni su política, que es solo una segunda barrera: lo decide
//! [`undaload_brain::agente::ventana::regla`].

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use undaload_brain::agente::cua::{Aparte, ELEMENTOS, leer, pedidos};
use undaload_brain::agente::ventana::{Control, Papel, Toque, Ventana};
use undaload_engines::componentes::HerramientasManos;
use undaload_engines::fallos::Diciendo as _;
use undaload_sistema::caja::{Caja, Permisos};

const ARRANCAR: Duration = Duration::from_secs(15);
const CONTESTAR: Duration = Duration::from_secs(20);
/// Lo que se le deja para recorrer una ventana, en milésimas. Si no le llega, la lectura queda a medias y no vale.
const MIRAR_MS: u32 = 5_000;
/// Lo que se le deja a un panel para cambiar: los de Ajustes los pinta otro proceso, y hasta que arranca se ve el de antes.
const OTRO_PANEL: Duration = Duration::from_millis(600);
/// Lo demás se da por asentado cuando dos lecturas seguidas dan lo mismo.
const ENTRE_LECTURAS: Duration = Duration::from_millis(80);
const ASENTARSE: Duration = Duration::from_millis(1_200);
const PARTE: &str = "manos";
textos! { const NO: &str = t!("La pieza que maneja otras apps no contesta."); }

/// Las únicas herramientas que se le dejan usar. Sin nada más en la lista, lo demás lo niega él.
const POLITICA: &str = "allow:\n  tools: [list_windows, get_window_state, click, set_value, scroll, type_text, press_key, invoke_menu]\n";

/// Con esto apagado no cuenta nada a su autor, y la caja no le deja red. Es su propio interruptor, escrito en su carpeta por si
/// una versión deja de mirar alguna de las variables.
const SIN_CONTAR: &str = r#"{"telemetry_enabled":false}"#;

/// Por qué no se ha hecho un toque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoTocado {
    /// La ventana está detrás de otra, y elegir en esa lista la pondría delante: no se ha tocado nada.
    Tapada,
    /// No puede, y no ha tocado nada.
    No(String),
    /// Se le ha pedido y no ha contestado: puede haberlo hecho.
    NoSeSabe,
}

/// Lo que contesta cuando algo no se puede hacer sin poner la ventana delante. En ninguno ha tocado nada.
const TAPADA: [&str; 6] = [
    "select_menu_would_raise_window",
    "popup_menu_would_raise_window",
    "context_menu_would_raise_window",
    "background_unavailable",
    "target_focus_unconfirmed",
    "user_busy",
];

/// Los programas que hacen de servicio y de puente, con sus argumentos.
#[derive(Clone, Debug)]
pub struct Programas {
    /// Lo suyo, que tienen que poder leer.
    lee: PathBuf,
    servicio: (PathBuf, Vec<String>),
    puente: (PathBuf, Vec<String>),
}

impl Programas {
    /// Los de `cua-driver`, que es el mismo para las dos cosas.
    pub fn de(con: &HerramientasManos, enchufe: &Path) -> Self {
        let enchufe = enchufe.display().to_string();
        let orden = |cual: &[&str]| {
            let comunes = ["--embedded", "--socket", &enchufe];
            let suyos = cual.iter().chain(&comunes);
            suyos.map(|a| (*a).to_owned()).collect()
        };
        Self {
            lee: con.paquete.clone(),
            // Sin su puntero de colores: lo que toca ya se ve en la ventana y en la tarea.
            servicio: (con.programa.clone(), orden(&["serve", "--no-overlay"])),
            puente: (con.programa.clone(), orden(&["mcp"])),
        }
    }
}

/// En marcha. Al soltarlo mueren los dos procesos.
#[derive(Debug)]
pub struct Cua {
    con: RunningService<RoleClient, ()>,
    /// Lleva su entrada abierta: al cerrarse, también si la app se cae, se apaga él.
    _servicio: Child,
    _puente: Child,
}

impl Cua {
    /// Lo arranca con todo lo suyo en `carpeta`, que tiene que ser corta: la ruta de un enchufe no pasa de 104 letras.
    ///
    /// # Errors
    /// La frase para la persona.
    pub async fn arrancar(
        carpeta: &Path,
        programas: impl FnOnce(&Path) -> Programas,
    ) -> Result<Self, String> {
        textos! { const NO_ARRANCA: &str = t!("La pieza que maneja otras apps no ha arrancado."); }
        // De otra vez no queda nada: un enchufe viejo no deja abrir el nuevo.
        if carpeta.symlink_metadata().is_ok() {
            std::fs::remove_dir_all(carpeta).diciendo(PARTE, *NO_ARRANCA)?;
        }
        std::fs::create_dir_all(carpeta).diciendo(PARTE, *NO_ARRANCA)?;
        let enchufe = carpeta.join("e");
        for (nombre, dentro) in [("politica.yaml", POLITICA), ("config.json", SIN_CONTAR)] {
            std::fs::write(carpeta.join(nombre), dentro).diciendo(PARTE, *NO_ARRANCA)?;
        }
        let programas = programas(&enchufe);
        let dentro = Dentro {
            lee: &programas.lee,
            carpeta,
            enchufe: &enchufe,
        };
        let servicio = dentro
            .arrancar(&programas.servicio, Stdio::null())
            .diciendo(PARTE, *NO_ARRANCA)?;
        let abierto = async {
            while enchufe.symlink_metadata().is_err() {
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        };
        tokio::time::timeout(ARRANCAR, abierto)
            .await
            .diciendo(PARTE, *NO_ARRANCA)?;
        let mut puente = dentro
            .arrancar(&programas.puente, Stdio::piped())
            .diciendo(PARTE, *NO_ARRANCA)?;
        let (Some(lee), Some(escribe)) = (puente.stdout.take(), puente.stdin.take()) else {
            return Err((*NO_ARRANCA).to_owned());
        };
        let con = tokio::time::timeout(ARRANCAR, ().serve((lee, escribe)))
            .await
            .diciendo(PARTE, *NO_ARRANCA)?
            .diciendo(PARTE, *NO_ARRANCA)?;
        Ok(Self {
            con,
            _servicio: servicio,
            _puente: puente,
        })
    }

    async fn usar(&self, herramienta: &'static str, argumentos: &Value) -> Result<Value, NoTocado> {
        let hecho = self.pedir(herramienta, argumentos).await;
        hecho.unwrap_or(Err(NoTocado::NoSeSabe))
    }

    /// Lo que contesta, o si se ha negado. Fuera queda que no conteste.
    async fn pedir(
        &self,
        herramienta: &'static str,
        argumentos: &Value,
    ) -> Result<Result<Value, NoTocado>, String> {
        let mut pide = CallToolRequestParams::new(herramienta);
        pide.arguments = argumentos.as_object().cloned();
        let hecho = tokio::time::timeout(CONTESTAR, self.con.call_tool(pide))
            .await
            .diciendo(PARTE, *NO)?
            .diciendo(PARTE, *NO)?;
        let mut hecho = serde_json::to_value(hecho).diciendo(PARTE, *NO)?;
        if hecho["isError"] == json!(true) {
            // Lo que diga puede llevar texto de la ventana: al diario solo va qué se pidió.
            undaload_sistema::diario::anotar(PARTE, format_args!("{herramienta}: se ha negado"));
            let por = &hecho["structuredContent"];
            // «refused» es que no ha mandado nada.
            let tapada = por["effect"] == json!("refused")
                || [&por["code"], &por["reason"]]
                    .iter()
                    .any(|v| v.as_str().is_some_and(|v| TAPADA.contains(&v)));
            return Ok(Err(if tapada {
                NoTocado::Tapada
            } else {
                NoTocado::No((*NO).to_owned())
            }));
        }
        Ok(Ok(hecho["structuredContent"].take()))
    }

    /// Lee la ventana de ese proceso. `aparte` es lo que la app ha mirado por su cuenta, y se le da el título.
    ///
    /// # Errors
    /// Si no contesta, no hay ventana o la lectura está a medias.
    pub async fn leer(&self, proceso: i32, aparte: Aparte) -> Result<Ventana, String> {
        let decir = |e| match e {
            NoTocado::Tapada | NoTocado::NoSeSabe => (*NO).to_owned(),
            NoTocado::No(motivo) => motivo,
        };
        let ventanas = self
            .usar(
                "list_windows",
                &json!({"pid": proceso, "on_screen_only": true}),
            )
            .await
            .map_err(decir)?;
        // La de delante primero, y solo de ese proceso aunque conteste otra cosa. Hasta la capa ocho van los avisos de la app.
        const DE_AVISO: i64 = 8;
        /// Un campo saca a veces una ventanita con sugerencias que no se puede leer: vale la de debajo.
        const CANDIDATAS: usize = 4;
        let mut suyas: Vec<&Value> = ventanas["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["pid"] == json!(proceso))
            .filter(|v| {
                v["layer"]
                    .as_i64()
                    .is_some_and(|c| (0..=DE_AVISO).contains(&c))
            })
            .collect();
        #[cfg(test)]
        suyas.retain(|v| {
            super::apps::es_ventana_de_prueba(
                aparte.de.as_deref().unwrap_or_default(),
                v["title"].as_str().unwrap_or_default(),
            )
        });
        suyas.sort_by_key(|v| std::cmp::Reverse((v["layer"].as_i64(), v["z_index"].as_i64())));
        if suyas.is_empty() {
            return Err(t!("Esa ventana no está abierta.").to_owned());
        }
        // Lo que ofrece un campo sale en una ventanita suelta, encima de la suya: se cuenta con ella.
        let mut ofrece = Vec::new();
        // Lo que macOS saca junto a un texto elegido no tiene título ni nada que tocar, y tapaba la ventana entera.
        let mut vacia = None;
        for suya in suyas.into_iter().take(CANDIDATAS) {
            let pide = json!({
                "pid": proceso, "window_id": suya["window_id"], "include_screenshot": false,
                "max_elements": ELEMENTOS, "tree_format": "elements", "timeout_ms": MIRAR_MS,
            });
            let dicho = self.usar("get_window_state", &pide).await.map_err(decir)?;
            let suelta = dicho["elements"][0]["subrole"] == json!("AXUnknown");
            let aparte = Aparte {
                titulo: suya["title"].as_str().unwrap_or_default().to_owned(),
                ..aparte.clone()
            };
            let Some(mut ventana) = leer(&dicho, aparte).filter(|v| v.proceso == proceso) else {
                continue;
            };
            if suelta && ventana.titulo.is_empty() {
                ofrece.append(&mut ventana.controles);
                continue;
            }
            let nada = ventana.controles.iter().all(|c| c.senal.is_empty());
            if nada && ventana.titulo.is_empty() && !ventana.pide_clave {
                vacia.get_or_insert(ventana);
                continue;
            }
            ventana.controles.append(&mut ofrece);
            return Ok(ventana);
        }
        if let Some(ventana) = vacia {
            return Ok(ventana);
        }
        Err(t!("No se ha podido leer esa ventana entera.").to_owned())
    }

    /// Hace un toque ya permitido y espera a que la ventana se asiente. Que vaya bien es que el toque ha salido: qué ha
    /// cambiado lo dice la lectura de después, y si no se puede leer no se da por hecho.
    ///
    /// # Errors
    /// Si no contesta, no puede o hay que poner antes la ventana delante.
    pub async fn tocar(
        &self,
        ventana: &Ventana,
        sobre: Option<&Control>,
        toque: &Toque,
    ) -> Result<(), NoTocado> {
        let pedidos = pedidos(ventana, sobre, toque);
        if pedidos.is_empty() {
            return Err(NoTocado::No((*NO).to_owned()));
        }
        for (herramienta, argumentos) in &pedidos {
            self.usar(herramienta, argumentos).await?;
        }
        let otro_panel = sobre.is_some_and(|c| c.papel == Papel::Fila);
        if otro_panel {
            tokio::time::sleep(OTRO_PANEL).await;
        }
        let limite = tokio::time::Instant::now() + ASENTARSE;
        let mut antes = None;
        while tokio::time::Instant::now() < limite {
            tokio::time::sleep(ENTRE_LECTURAS).await;
            // Una lectura que falla no es que haya acabado de cambiar.
            let ahora = self.leer(ventana.proceso, Aparte::default()).await.ok();
            if let (Some(a), Some(b)) = (&antes, &ahora)
                && b.igual(a)
            {
                break;
            }
            antes = ahora;
        }
        Ok(())
    }
}

/// La caja de los dos: lo suyo para leer, su carpeta para escribir, su enchufe y nada de red.
struct Dentro<'a> {
    lee: &'a Path,
    carpeta: &'a Path,
    enchufe: &'a Path,
}

impl Dentro<'_> {
    fn arrancar(
        &self,
        (programa, argumentos): &(PathBuf, Vec<String>),
        dice: Stdio,
    ) -> std::io::Result<Child> {
        let mut orden = Caja {
            programa,
            lee: Some(self.lee),
            escribe: Some(self.carpeta),
            puerto: None,
        }
        .orden_con(&Permisos {
            enchufe: Some(self.enchufe),
            maneja_apps: true,
            ..Permisos::default()
        })?;
        orden
            .args(argumentos)
            .env("HOME", self.carpeta)
            .env("TMPDIR", self.carpeta)
            .env("CUA_DRIVER_EMBEDDED", "1")
            // El servicio se apaga solo cuando se cierra su entrada; el puente ya lo hace.
            .env("CUA_DRIVER_PARENT_LIVENESS_STDIN", "1")
            .env("CUA_DRIVER_PERMISSION_MODE", "standard")
            .env("CUA_DRIVER_POLICY_FILE", self.carpeta.join("politica.yaml"))
            .env("CUA_DRIVER_RS_HOME", self.carpeta)
            .env("CUA_DRIVER_RS_UPDATE_CHECK", "0")
            .env("CUA_DRIVER_RS_TELEMETRY_ENABLED", "0")
            .env("CUA_TELEMETRY_ENABLED", "0")
            .env("CUA_TELEMETRY", "0")
            .env("CUA_DRIVER_TELEMETRY_HOME", self.carpeta)
            // Donde los programas de este autor guardan lo suyo en común: ni lo lee ni lo deja.
            .env("CUA_HOME", self.carpeta)
            .env("DO_NOT_TRACK", "1")
            .env("CUA_DRIVER_DISABLE_SCREENCAPTURE", "1");
        Command::from(orden)
            .stdin(Stdio::piped())
            .stdout(dice)
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
    }
}

#[cfg(test)]
mod tests {
    use undaload_brain::agente::ventana::{NO as APAGADO, SI as ENCENDIDO};

    use super::*;

    /// Un puente de mentira: una ventana con un interruptor. Apunta en su carpeta lo que se le pide.
    const PUENTE: &str = r#"
function di(que) { printf "{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":%s}\n", id, que; fflush() }
function dentro(que) { di("{\"content\":[],\"structuredContent\":" que "}") }
BEGIN { puesto = 0; lectura = 0 }
{
  if (!match($0, /"id":[0-9]+/)) next
  id = substr($0, RSTART + 5, RLENGTH - 5)
  if ($0 ~ /"method":"initialize"/) {
    match($0, /"protocolVersion":"[^"]*"/); v = substr($0, RSTART, RLENGTH)
    di("{" v ",\"capabilities\":{\"tools\":{}},\"serverInfo\":{\"name\":\"m\",\"version\":\"1\"}}")
  } else if ($0 ~ /"list_windows"/) {
    dentro("{\"windows\":[{\"window_id\":9,\"pid\":41,\"layer\":0,\"z_index\":9,\"title\":\"Otra\"},{\"window_id\":7,\"pid\":40,\"layer\":0,\"z_index\":1,\"title\":\"Sonido\"}]}")
  } else if ($0 ~ /"get_window_state"/) {
    lectura++
    dentro("{\"pid\":40,\"window_id\":7,\"elements_complete\":false,\"truncated\":false,\"total_element_count\":1,\"returned_element_count\":1,\"observations\":[],\"elements\":[{\"role\":\"AXCheckBox\",\"depth\":0,\"element_index\":0,\"title\":\"Efectos\",\"value\":\"" puesto "\",\"element_token\":\"s" lectura ":1\"}]}")
  } else if ($0 ~ /"click"/ && index($0, "\"s" lectura ":1\"")) {
    puesto = 1 - puesto
    dentro("{}")
  } else di("{\"content\":[],\"isError\":true}")
}"#;

    fn de_mentira(carpeta: &Path, enchufe: &Path) -> Programas {
        let guion = carpeta.join("puente.awk");
        std::fs::write(&guion, PUENTE).expect("guion");
        let con = |a: &[&str]| a.iter().map(|x| (*x).to_owned()).collect();
        Programas {
            lee: carpeta.to_owned(),
            servicio: (
                "/usr/bin/nc".into(),
                con(&["-lkU", &enchufe.display().to_string()]),
            ),
            puente: (
                "/usr/bin/awk".into(),
                con(&["-f", &guion.display().to_string()]),
            ),
        }
    }

    #[tokio::test]
    async fn arranca_encerrado_lee_solo_esa_ventana_pulsa_y_al_soltarlo_muere() {
        // Corta: la ruta de un enchufe no pasa de 104 letras.
        let carpeta = undaload_encierro::carpeta_corta().join("manos");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let carpeta = carpeta.canonicalize().expect("carpeta");
        let cua = Cua::arrancar(&carpeta, |e| de_mentira(&carpeta, e))
            .await
            .expect("arranca");
        let aparte = || Aparte {
            de: Some("com.apple.systempreferences".into()),
            ..Aparte::default()
        };
        let antes = cua.leer(40, aparte()).await.expect("lee");
        assert_eq!(antes.titulo, "Sonido", "la suya, y no la de delante");
        let suyo = antes.controles.first().expect("interruptor");
        assert_eq!(suyo.valor, APAGADO);
        cua.tocar(&antes, Some(suyo), &Toque::Pulsar)
            .await
            .expect("pulsa");
        let despues = cua.leer(40, aparte()).await.expect("lee");
        assert_eq!(despues.controles[0].valor, ENCENDIDO);
        // Con la señal de una lectura vieja no se pulsa nada, y del motivo no se cuenta lo que diga la ventana.
        let vieja = cua.tocar(&antes, Some(suyo), &Toque::Pulsar).await;
        assert_eq!(vieja, Err(NoTocado::No((*NO).to_owned())));
        assert!(
            cua.leer(42, aparte()).await.is_err(),
            "de otro proceso, nada"
        );

        let procesos = [cua._servicio.id(), cua._puente.id()].map(|p| p.expect("en marcha"));
        drop(cua);
        let vive = |p: u32| {
            let p = i32::try_from(p).expect("número");
            // SAFETY: la señal cero no llega a nadie: solo pregunta si el proceso existe.
            unsafe { libc::kill(p, 0) == 0 }
        };
        for _ in 0..100 {
            if !procesos.iter().any(|p| vive(*p)) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!procesos.iter().any(|p| vive(*p)));
        std::fs::remove_dir_all(carpeta).expect("limpio");
    }

    /// Una ventana de las de Ajustes, transparente y que nunca se pone delante. Al soltarla se cierra.
    struct Mesa {
        app: std::process::Child,
        apuntes: PathBuf,
    }

    impl Mesa {
        fn abrir(programa: &Path, apuntes: PathBuf, con: &[&str]) -> Self {
            let _ = std::fs::remove_file(&apuntes);
            let mut orden = std::process::Command::new(programa);
            let app = orden.arg(&apuntes).args(con).spawn().expect("ventana");
            let mesa = Self { app, apuntes };
            assert!(mesa.apunta("lista"), "se abre");
            mesa
        }

        fn proceso(&self) -> i32 {
            i32::try_from(self.app.id()).expect("número")
        }

        /// ¿Lo ha apuntado ya, o en medio minuto? Recién compilada y con el Mac cargado, tarda en abrirse.
        fn apunta(&self, que: &str) -> bool {
            (0..600).any(|_| {
                let dicho = std::fs::read_to_string(&self.apuntes).unwrap_or_default();
                let esta = dicho.contains(que);
                if !esta {
                    std::thread::sleep(Duration::from_millis(50));
                }
                esta
            })
        }
    }

    impl Drop for Mesa {
        fn drop(&mut self) {
            let _ = self.app.kill();
            let _ = self.app.wait();
        }
    }

    /// Con el programa de verdad y una ventana de verdad. El puente de mentira contesta lo que uno espera; este, no.
    #[tokio::test]
    #[ignore = "descarga cua-driver, compila una ventana con swiftc y pide el permiso de manejar otras apps"]
    async fn el_programa_de_verdad_lee_pulsa_y_no_pone_nada_delante() {
        let carpeta = undaload_encierro::carpeta_corta().join("cua");
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let carpeta = carpeta.canonicalize().expect("carpeta");
        let ventana = carpeta.join("ventana");
        let suya = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/banco/ventana.swift");
        let hecha = std::process::Command::new("/usr/bin/xcrun")
            .args(["swiftc", "-O", "-o"])
            .args([&ventana, &suya])
            .status();
        assert!(hecha.is_ok_and(|h| h.success()), "se compila");
        let gestor = undaload_engines::componentes::GestorComponentes::nuevo(carpeta.join("datos"))
            .solo_en_carpeta(true);
        let con = gestor.asegurar_manos(&|_, _| {}).await.expect("instala");
        let cua = Cua::arrancar(&carpeta.join("m"), |e| Programas::de(&con, e))
            .await
            .expect("arranca");

        let mesa = Mesa::abrir(&ventana, carpeta.join("apuntes"), &[]);
        let mirar = || cua.leer(mesa.proceso(), Aparte::default());
        let el = |v: &Ventana, papel: Papel, nombre: &str| {
            let suyo = |c: &&Control| c.papel == papel && c.rotulo == nombre;
            v.controles.iter().find(suyo).cloned().expect("está")
        };
        let mut v = mirar().await;
        for _ in 0..20 {
            if v.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            v = mirar().await;
        }
        let v = v.expect("se lee");
        let efectos = el(&v, Papel::Interruptor, "Reproducir efectos de sonido");
        assert_eq!(efectos.valor, ENCENDIDO);
        cua.tocar(&v, Some(&efectos), &Toque::Pulsar)
            .await
            .expect("pulsa");
        assert!(mesa.apunta("efectos false"));
        // Con la señal de antes no se pulsa nada.
        assert!(cua.tocar(&v, Some(&efectos), &Toque::Pulsar).await.is_err());

        let v = mirar().await.expect("se lee");
        assert_eq!(
            el(&v, Papel::Interruptor, "Reproducir efectos de sonido").valor,
            APAGADO
        );
        let nombre = el(&v, Papel::Texto, "Nombre");
        cua.tocar(&v, Some(&nombre), &Toque::Poner("El de Ana".into()))
            .await
            .expect("escribe");
        let v = mirar().await.expect("se lee");
        assert_eq!(el(&v, Papel::Texto, "Nombre").valor, "El de Ana");
        // Bajar no cambia de panel, ni recién tocado algo.
        cua.tocar(&v, None, &Toque::Abajo).await.expect("baja");
        let v = mirar().await.expect("se lee");
        assert_eq!(v.titulo, "Sonido");
        // Una lista de una ventana tapada no se abre por su cuenta.
        let lista = el(&v, Papel::Lista, "Salida");
        let poner = Toque::Poner("Auriculares".into());
        let hecho = cua.tocar(&v, Some(&lista), &poner).await;
        assert_eq!(hecho, Err(NoTocado::Tapada));
        let v = mirar().await.expect("se lee");
        let fila = el(&v, Papel::Fila, "Pantallas");
        cua.tocar(&v, Some(&fila), &Toque::Pulsar)
            .await
            .expect("va");
        assert!(mesa.apunta("panel Pantallas"));

        // Que haya un campo de contraseña lo ven los dos, cada uno por su lado.
        use undaload_manos::ax::hay_secreto;
        assert_eq!(hay_secreto(mesa.proceso()), Some(false));
        drop(mesa);
        let mesa = Mesa::abrir(&ventana, carpeta.join("otros"), &["clave"]);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(hay_secreto(mesa.proceso()), Some(true));
        let v = cua.leer(mesa.proceso(), Aparte::default()).await;
        assert!(
            v.expect("se lee")
                .controles
                .iter()
                .any(|c| c.papel == Papel::Secreto)
        );
        drop((cua, mesa));
        std::fs::remove_dir_all(carpeta).expect("limpio");
    }
}
