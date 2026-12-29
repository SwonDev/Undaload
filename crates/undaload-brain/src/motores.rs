//! Las versiones de los motores: Splash, que sirve el asistente, y llama.cpp, que sirve el índice y el asistente en
//! los Mac donde Splash no va. Cada versión está en su carpeta, así que cambiar de una a otra no toca a la que esté
//! en marcha: la nueva es la que arranca la próxima vez.
//!
//! Qué versión toca y cuáles no valen lo sabe [`Estante`]. Una nueva se despliega en `probando`, contesta de verdad
//! con el modelo que haya, y entonces pasa a ser la que se usa.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;
use undaload_piezas::{Aviso, Entrega, Estante, Parte, Pieza as Programa, numeros};
use undaload_sistema::SistemaMac;

use crate::assistant::MachineFacts;
use crate::eleccion::Motor;
use crate::instalador::{self, Eleccion, Fallo, Instalacion, Lugares, Pieza, Red};
use crate::servidor::{EnDisco, Servidor};
use crate::significado;

/// Donde se despliega la que aún no se ha visto contestar.
const PROBANDO: &str = "probando";
/// Lo que está a prueba uno recién cambiado, en segundos.
const A_PRUEBA: u64 = 24 * 60 * 60;
/// Lo que se espera a que un motor recién arrancado conteste a una pregunta corta.
const CONTESTAR: Duration = Duration::from_secs(120);

/// El programa que es cada motor.
#[must_use]
pub const fn programa(motor: Motor) -> Programa {
    match motor {
        Motor::Splash => Programa::Splash,
        Motor::Llama => Programa::Llama,
    }
}

/// La versión que trae escrita la app.
#[must_use]
pub fn de_fabrica(motor: Motor) -> Entrega {
    let (version, archivo, bytes, sha256) = match motor {
        Motor::Splash => (
            "1.9.2",
            "1.9.2/splash-1.9.2-arm64-macos26.tar.gz",
            127_448_180,
            "1fd96f5e4d5b213935544f7e42aefe32bd24be57c0cc1a780292638e532b419c",
        ),
        Motor::Llama => (
            "b13583",
            "b13583/llama-b13583-bin-macos-arm64.tar.gz",
            17_884_890,
            "53c7825272a4b4ef0b6798d346a8f0112a17866ae5ba1e3eab2dc1d95df36c55",
        ),
    };
    let sitio = programa(motor).sitios().concat();
    Entrega {
        version: version.to_owned(),
        procesador: None,
        macos: None,
        partes: vec![Parte {
            url: format!("{sitio}{archivo}"),
            bytes,
            sha256: sha256.to_owned(),
        }],
    }
}

const fn prefijo(motor: Motor) -> &'static str {
    match motor {
        Motor::Splash => "splash-",
        Motor::Llama => "llama-",
    }
}

/// ¿Está entero?
pub(crate) fn sirve(motor: Motor, carpeta: &Path) -> bool {
    match motor {
        Motor::Splash => {
            instalador::lanzador(carpeta).is_file() && instalador::interprete(carpeta).is_file()
        }
        Motor::Llama => carpeta.join("llama-server").is_file(),
    }
}

/// Uno que ha instalado la persona por su cuenta vale si es la versión que trae la app, que es con la que se ha comprobado
/// qué escribe en el disco con nuestras opciones. Otra puede guardar lo que se le dice: entonces se usa el de la app.
pub(crate) fn probada(carpeta: &Path) -> bool {
    let datos = std::fs::read(carpeta.join("release.json")).unwrap_or_default();
    let datos: serde_json::Value = serde_json::from_slice(&datos).unwrap_or_default();
    datos["version"]
        .as_str()
        .is_some_and(|v| v == de_fabrica(Motor::Splash).version)
}

/// `splash-1.9.2-arm64-macos26` es la 1.9.2; `llama-b13583`, la b13583.
fn version_de(motor: Motor, carpeta: &Path) -> Option<String> {
    let nombre = carpeta
        .file_name()?
        .to_str()?
        .strip_prefix(prefijo(motor))?;
    let version = nombre.split('-').next()?;
    numeros(version).map(|_| version.to_owned())
}

/// Un motor en la carpeta donde lo instala la app.
#[derive(Clone, Copy, Debug)]
pub struct Taller<'a> {
    /// Cuál.
    pub motor: Motor,
    /// Dónde están sus versiones.
    pub carpeta: &'a Path,
    /// Cuál se usa.
    pub estante: Option<&'a Estante>,
}

impl Taller<'_> {
    fn hay(&self) -> Vec<(String, PathBuf)> {
        let mut hay: Vec<(String, PathBuf)> = std::fs::read_dir(self.carpeta)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|ruta| sirve(self.motor, ruta))
            .filter_map(|ruta| Some((version_de(self.motor, &ruta)?, ruta)))
            .collect();
        hay.sort_by_key(|(v, _)| std::cmp::Reverse(numeros(v)));
        hay
    }

    fn apuntada(&self) -> Option<String> {
        self.estante?
            .puesta(programa(self.motor))
            .map(|p| p.version)
    }

    /// La que se usa y su versión: la apuntada, o la más nueva que valga.
    #[must_use]
    pub fn puesto(&self) -> Option<(String, PathBuf)> {
        let hay = self.hay();
        let apuntada = self.apuntada();
        let vale = |v: &str| {
            !self
                .estante
                .is_some_and(|e| e.no_vale(programa(self.motor), v))
        };
        hay.iter()
            .find(|(v, _)| Some(v) == apuntada.as_ref())
            .or_else(|| hay.iter().find(|(v, _)| vale(v)))
            .or(hay.first())
            .cloned()
    }

    /// La que se instala si falta.
    pub(crate) fn elegida(&self) -> Entrega {
        let fabrica = de_fabrica(self.motor);
        self.estante
            .zip(SistemaMac::detectar())
            .and_then(|(e, mac)| e.mejor(programa(self.motor), mac, Some(fabrica.clone())))
            .unwrap_or(fabrica)
    }

    /// La que habría que poner en lugar de la que hay.
    #[must_use]
    pub fn pendiente(&self) -> Option<(Entrega, Aviso)> {
        self.estante?.pendiente(
            programa(self.motor),
            SistemaMac::detectar()?,
            Some(de_fabrica(self.motor)),
        )
    }

    /// Apunta la que hay si no se sabía.
    pub fn reconocer(&self) {
        let (Some(estante), Some((version, _))) = (self.estante, self.puesto()) else {
            return;
        };
        if self.apuntada().as_ref() != Some(&version) {
            anotar(estante.apuntar(programa(self.motor), &version, ""));
        }
    }

    /// Recuerda la que se acaba de instalar.
    pub(crate) fn apuntar_instalada(&self, entrega: &Entrega) {
        if let Some(estante) = self.estante {
            let pieza = programa(self.motor);
            anotar(estante.apuntar(pieza, &entrega.version, &entrega.huella()));
        }
    }

    /// La versión a la que se puede volver y su carpeta.
    #[must_use]
    pub fn anterior(&self) -> Option<(String, PathBuf)> {
        let anterior = self
            .estante?
            .puesta(programa(self.motor))
            .and_then(|p| p.anterior)?;
        self.hay().into_iter().find(|(v, _)| *v == anterior)
    }

    /// Una más nueva que se ha dejado aparte.
    #[must_use]
    pub fn apartada(&self) -> Option<String> {
        self.estante?.apartada(programa(self.motor))
    }

    /// Baja una versión y la deja desplegada en `probando`, sin que nadie la use. La que ya estaba allí no se repite.
    ///
    /// # Errors
    /// Si no hay sitio, no se puede bajar o no es lo que dice ser.
    pub async fn armar(&self, nueva: &Entrega, red: &Red) -> Result<PathBuf, Fallo> {
        let probando = self.carpeta.join(PROBANDO);
        let (marca, suya) = (probando.join("lista"), nueva.huella());
        if tokio::fs::read_to_string(&marca)
            .await
            .is_ok_and(|m| m == suya)
            && let Some(armada) = desplegada(&probando, self.motor, &nueva.version)
        {
            return Ok(armada);
        }
        let paquete = paquete(nueva)?;
        let destino = self.carpeta.join(&paquete.destino);
        // Bajada, desplegada y con la de antes al lado.
        let hacen_falta = nueva.bytes().saturating_mul(6) + (1 << 30);
        if instalador::libre_en(self.carpeta).is_some_and(|l| l < hacen_falta) {
            return Err(Fallo::Paquete(
                "no hay sitio en el disco para su versión nueva".to_owned(),
            ));
        }
        instalador::bajar(red, &paquete, &destino, |_| {}).await?;
        let hecho = desplegar(&destino, &probando, self.motor, &nueva.version).await;
        let _ = tokio::fs::remove_file(&destino).await;
        let armada = hecho?;
        tokio::fs::write(marca, suya).await?;
        Ok(armada)
    }

    /// La que está en `probando` pasa a ser la que se usa. Se guarda la de antes y se quitan las demás.
    ///
    /// # Errors
    /// Si el disco no deja.
    pub fn estrenar(&self, nueva: &Entrega, armada: &Path) -> std::io::Result<PathBuf> {
        let nombre = armada.file_name().unwrap_or_default();
        let destino = self.carpeta.join(nombre);
        let antes = self.puesto().map(|(v, _)| v);
        quitar(&destino)?;
        std::fs::rename(armada, &destino)?;
        let _ = quitar(&self.carpeta.join(PROBANDO));
        if let Some(estante) = self.estante {
            estante.apuntar_cambio(programa(self.motor), &nueva.version, &nueva.huella())?;
        }
        for (version, ruta) in self.hay() {
            if version != nueva.version && Some(&version) != antes.as_ref() {
                let _ = quitar(&ruta);
            }
        }
        Ok(destino)
    }

    /// No ha contestado: se quita y no se vuelve a intentar con esa.
    pub fn descartar(&self, nueva: &Entrega) {
        let _ = quitar(&self.carpeta.join(PROBANDO));
        if let Some(estante) = self.estante {
            anotar(estante.vetar(programa(self.motor), &nueva.version));
        }
    }

    /// Vuelve a la de antes. Quien la llame ya ha parado la que había.
    ///
    /// # Errors
    /// Si no hay ninguna guardada o el disco no deja.
    pub fn volver(&self) -> std::io::Result<String> {
        let (Some(estante), Some((anterior, _))) = (self.estante, self.anterior()) else {
            return Err(std::io::Error::other(
                "no hay ninguna versión anterior guardada",
            ));
        };
        let actual = self.apuntada();
        estante.apuntar_vuelta(programa(self.motor), &anterior)?;
        for (version, ruta) in self.hay() {
            if Some(&version) == actual.as_ref() && version != anterior {
                quitar(&ruta)?;
            }
        }
        Ok(anterior)
    }

    /// ¿Se acaba de cambiar?
    #[must_use]
    pub fn a_prueba(&self) -> bool {
        self.estante
            .and_then(|e| e.puesta(programa(self.motor)))
            .is_some_and(|p| p.estreno)
    }

    /// Da por buena la que lleva un día puesta, y entonces la de antes sobra.
    pub fn confirmar(&self) {
        let pieza = programa(self.motor);
        let Some((estante, puesta)) = self.estante.and_then(|e| Some((e, e.puesta(pieza)?))) else {
            return;
        };
        if puesta.estreno && undaload_piezas::ahora().abs_diff(puesta.cambiada) >= A_PRUEBA {
            anotar(estante.confirmar(pieza));
            for (_, ruta) in self.hay().iter().filter(|(v, _)| *v != puesta.version) {
                anotar(quitar(ruta));
            }
            anotar(estante.olvidar_anterior(pieza));
        }
    }
}

/// Lo que hay que bajar de una entrega.
pub(crate) fn paquete(entrega: &Entrega) -> Result<Pieza, Fallo> {
    let [parte] = entrega.partes.as_slice() else {
        return Err(Fallo::Paquete("la versión no trae un paquete".to_owned()));
    };
    let nombre = parte.url.rsplit('/').next().unwrap_or(&parte.url);
    Ok(Pieza {
        destino: PathBuf::from(nombre),
        url: parte.url.clone(),
        espejos: Vec::new(),
        tambien: &[],
        bytes: parte.bytes,
        sha256: parte.sha256.clone().into(),
    })
}

/// Despliega un paquete en `aparte` y da la carpeta del motor, que tiene que ser de esa versión y estar entera.
pub(crate) async fn desplegar(
    paquete: &Path,
    aparte: &Path,
    motor: Motor,
    version: &str,
) -> Result<PathBuf, Fallo> {
    quitar(aparte)?;
    tokio::fs::create_dir_all(aparte).await?;
    let salida = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(paquete)
        .arg("-C")
        .arg(aparte)
        .kill_on_drop(true)
        .output()
        .await?;
    if !salida.status.success() {
        undaload_sistema::diario::anotar("piezas", String::from_utf8_lossy(&salida.stderr));
        return Err(Fallo::Paquete("no se pudo descomprimir".to_owned()));
    }
    desplegada(aparte, motor, version)
        .ok_or_else(|| Fallo::Paquete("el paquete no trae el motor que dice".to_owned()))
}

/// La carpeta de esa versión, si está entera en `donde`.
fn desplegada(donde: &Path, motor: Motor, version: &str) -> Option<PathBuf> {
    std::fs::read_dir(donde)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|ruta| version_de(motor, ruta).as_deref() == Some(version) && sirve(motor, ruta))
}

/// Le manda algo a un motor en marcha y da lo que contesta.
async fn pedir(
    base: &str,
    clave: &str,
    cuerpo: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mal = |e: reqwest::Error| instalador::sin_red(e.without_url()).mensaje();
    let http = reqwest::Client::builder()
        .timeout(CONTESTAR)
        .build()
        .map_err(mal)?;
    http.post(format!("{base}/v1/chat/completions"))
        .bearer_auth(clave)
        .json(cuerpo)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(mal)?
        .json()
        .await
        .map_err(mal)
}

/// Le hace una pregunta corta a un motor en marcha.
///
/// # Errors
/// Si no contesta nada.
pub async fn contesta(base: &str, clave: &str, modelo: &str) -> Result<(), String> {
    let cuerpo = serde_json::json!({
        "model": modelo,
        "messages": [{"role": "user", "content": "Di solo: hola"}],
        "max_tokens": 16,
        "temperature": 0,
    });
    let respuesta = pedir(base, clave, &cuerpo).await?;
    let dicho = &respuesta["choices"][0]["message"];
    // Uno que razona puede gastar lo poco que se le deja antes de contestar.
    let algo = ["content", "reasoning_content", "reasoning"]
        .iter()
        .any(|c| dicho[c].as_str().is_some_and(|t| !t.trim().is_empty()));
    if algo {
        Ok(())
    } else {
        Err("no ha contestado nada".to_owned())
    }
}

/// Lo primero que hace el modelo en este Mac, antes de decir que está listo: usar una herramienta como las de la app y
/// escribir un párrafo, que es lo que deja apuntada su velocidad.
///
/// # Errors
/// Si no contesta, o contesta algo que no es lo que se le pide.
pub async fn primera_prueba(base: &str, clave: &str, modelo: &str) -> Result<(), String> {
    const TITULO: &str = "Nosferatu";
    let le_pide = async |cuerpo: serde_json::Value| {
        let mut entero = serde_json::json!({
            "model": modelo,
            "temperature": 0,
            "chat_template_kwargs": {"enable_thinking": false},
        });
        if let (Some(entero), serde_json::Value::Object(suyo)) = (entero.as_object_mut(), cuerpo) {
            entero.extend(suyo);
        }
        pedir(base, clave, &entero).await
    };
    let usa = le_pide(serde_json::json!({
        "messages": [{"role": "user", "content": "Busca la película Nosferatu"}],
        "max_tokens": 200,
        "tools": [{"type": "function", "function": {
            "name": "buscar",
            "description": "Busca un título en las fuentes",
            "parameters": {
                "type": "object",
                "properties": {"titulo": {"type": "string"}},
                "required": ["titulo"],
            },
        }}],
    }))
    .await?;
    let llamada = &usa["choices"][0]["message"]["tool_calls"][0]["function"];
    let bien = llamada["name"] == "buscar"
        && llamada["arguments"]
            .as_str()
            .is_some_and(|a| a.contains(TITULO));
    if !bien {
        return Err("no usa las herramientas como se le pide".to_owned());
    }
    let escribe = le_pide(serde_json::json!({
        "messages": [{"role": "user", "content": "Explica en un párrafo qué es una biblioteca"}],
        "max_tokens": 160,
    }))
    .await?;
    let texto = escribe["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    if texto.split_whitespace().count() < 15 {
        return Err("no ha escrito lo que se le pedía".to_owned());
    }
    Ok(())
}

/// Baja una versión en `carpeta` y la hace contestar con los modelos que haya en este Mac, que solo se leen. Da su
/// programa. Para quien prepara la lista.
///
/// # Errors
/// Si no se puede bajar, no están los modelos o no contesta.
pub async fn ensayar(
    motor: Motor,
    nueva: &Entrega,
    carpeta: &Path,
    red: &Red,
) -> Result<PathBuf, String> {
    let taller = Taller {
        motor,
        carpeta,
        estante: None,
    };
    let armada = taller.armar(nueva, red).await.map_err(|e| e.mensaje())?;
    match motor {
        Motor::Splash => {
            let equipo = MachineFacts::de_este_mac();
            let lugares = Lugares::del_usuario(carpeta);
            let hay = lugares
                .instalada(equipo, Eleccion::default())
                .ok_or("en este Mac no está el modelo de Undine para probarlo")?;
            let con = Instalacion {
                motor: armada.clone(),
                ..hay
            };
            let suyo = Servidor::arrancar(&con, equipo, carpeta, EnDisco::DePaso)
                .await
                .map_err(|e| e.mensaje())?;
            contesta(suyo.base(), suyo.clave(), instalador::MODELO).await?;
            Ok(armada.join("engine/splash"))
        }
        Motor::Llama => {
            let datos = crate::expand_home("~/Library/Application Support/Undaload");
            significado::ensayar(carpeta, &armada, &datos.join("significado")).await?;
            Ok(armada.join("llama-server"))
        }
    }
}

fn quitar(carpeta: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(carpeta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn anotar(hecho: std::io::Result<()>) {
    if let Err(e) = hecho {
        undaload_sistema::diario::anotar("piezas", e);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn poner(raiz: &Path, nombre: &str) {
        let carpeta = raiz.join(nombre);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        std::fs::write(carpeta.join("llama-server"), nombre).expect("programa");
    }

    fn temporal(nombre: &str) -> PathBuf {
        let ruta =
            std::env::temp_dir().join(format!("undaload-motores-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).expect("carpeta");
        ruta
    }

    #[test]
    fn un_motor_de_fuera_solo_vale_si_se_conoce_su_version() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-de-fuera-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        assert!(!probada(&carpeta), "sin decir cuál es");
        let suya = de_fabrica(Motor::Splash).version;
        for (dicho, vale) in [
            (&*format!(r#"{{"version": "{suya}", "clean": true}}"#), true),
            (r#"{"version": "1.9.1"}"#, false),
            (r#"{"version": "1.10.0"}"#, false),
            (r#"{"version": 1.9}"#, false),
            ("no es JSON", false),
        ] {
            std::fs::write(carpeta.join("release.json"), dicho).expect("escribe");
            assert_eq!(probada(&carpeta), vale, "{dicho}");
        }
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    #[test]
    fn se_estrena_se_guarda_la_de_antes_y_se_puede_volver() {
        let raiz = temporal("cambio");
        let estante = Estante::en(&raiz);
        let taller = Taller {
            motor: Motor::Llama,
            carpeta: &raiz,
            estante: Some(&estante),
        };
        let cual = || taller.puesto().map(|(v, _)| v);
        assert_eq!(cual(), None);
        // La que había de antes de que se llevara la cuenta, y una a medias, que no cuenta.
        poner(&raiz, "llama-b100");
        std::fs::create_dir_all(raiz.join("llama-b999")).expect("carpeta");
        taller.reconocer();
        assert_eq!(cual().as_deref(), Some("b100"));
        for version in ["b200", "b300"] {
            let nombre = format!("llama-{version}");
            poner(&raiz.join(PROBANDO), &nombre);
            assert_ne!(cual().as_deref(), Some(version), "a prueba no se usa");
            let nueva = Entrega {
                version: version.to_owned(),
                ..de_fabrica(Motor::Llama)
            };
            let armada = raiz.join(PROBANDO).join(&nombre);
            taller.estrenar(&nueva, &armada).expect("se estrena");
            assert_eq!(cual().as_deref(), Some(version));
        }
        assert!(
            !raiz.join("llama-b100").exists(),
            "solo se guarda la de antes"
        );
        assert!(taller.a_prueba());
        assert_eq!(taller.volver().expect("vuelve"), "b200");
        assert_eq!(cual().as_deref(), Some("b200"));
        assert!(!raiz.join("llama-b300").exists());
        assert!(estante.no_vale(Programa::Llama, "b300"));
        assert!(taller.volver().is_err(), "no hay más");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    #[tokio::test]
    async fn un_paquete_que_no_trae_la_version_que_dice_no_vale() {
        let raiz = temporal("paquete");
        poner(&raiz.join("dentro"), "llama-b200");
        let paquete = raiz.join("paquete.tar.gz");
        let hecho = std::process::Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&paquete)
            .arg("-C")
            .arg(raiz.join("dentro"))
            .arg("llama-b200")
            .status();
        assert!(hecho.is_ok_and(|s| s.success()));
        let aparte = raiz.join(PROBANDO);
        let abrir = async |version| desplegar(&paquete, &aparte, Motor::Llama, version).await;
        assert!(abrir("b200").await.is_ok());
        assert!(abrir("b300").await.is_err());
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    /// Quien instaló la app con la 1.9.1 pasa sola a la que trae ahora, y si no le va puede volver.
    #[test]
    fn de_la_1_9_1_se_pasa_a_la_que_trae_la_app() {
        let raiz = temporal("de-1-9-1");
        let estante = Estante::en(&raiz);
        let taller = Taller {
            motor: Motor::Splash,
            carpeta: &raiz,
            estante: Some(&estante),
        };
        let poner = |carpeta: &Path| {
            for ruta in [
                instalador::lanzador(carpeta),
                instalador::interprete(carpeta),
            ] {
                std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
                std::fs::write(ruta, "x").expect("programa");
            }
        };
        poner(&raiz.join("splash-1.9.1-arm64-macos26"));
        taller.reconocer();
        let cual = || taller.puesto().map(|(v, _)| v);
        assert_eq!(cual().as_deref(), Some("1.9.1"));
        // Sin lista publicada: basta con lo que trae escrito la app.
        let (nueva, _) = taller.pendiente().expect("hay otra mejor");
        assert_eq!(nueva, de_fabrica(Motor::Splash));
        let armada = raiz
            .join(PROBANDO)
            .join(format!("splash-{}-arm64-macos26", nueva.version));
        poner(&armada);
        taller.estrenar(&nueva, &armada).expect("se estrena");
        assert_eq!(cual(), Some(nueva.version));
        assert!(taller.pendiente().is_none(), "ya está al día");
        assert_eq!(taller.volver().expect("vuelve"), "1.9.1");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    #[test]
    fn lo_de_fabrica_sale_de_su_sitio() {
        for motor in [Motor::Splash, Motor::Llama] {
            let entrega = de_fabrica(motor);
            assert!(programa(motor).admite(&entrega.partes[0].url));
            assert!(paquete(&entrega).is_ok());
        }
    }
}
