//! Dos versiones de una app de mentira en una carpeta temporal y un servidor en este equipo: la vieja
//! encuentra la nueva, la comprueba, la ensaya, la instala y la estrena, y cada cosa que puede ir mal.
//!
//! No abre ventanas. La app no se llama Undaload, no abre enlaces y se borra del registro de apps al acabar.

use undaload_encierro as _;

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune_update::packaging::manifest::{
    Ed25519Keypair, ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest,
    generate_keypair, sha256_reader,
};
use rune_update::tar_zst::pack::{PackOptions, pack_dir};

const IDENTIFICADOR: &str = "es.undaload.prueba-actualizar";
/// Con doce baterías a la vez, preparar una versión llega a tardar un minuto.
const TOPE: Duration = Duration::from_secs(120);

/// Lo que sirve el servidor, por ruta: el contenido y cuánto se manda de él.
type Archivos = Arc<Mutex<HashMap<String, (Vec<u8>, usize)>>>;

/// Lo que contesta el servidor tal cual, sin mirar los archivos, y lo que le han pedido, entero.
#[derive(Clone, Default)]
struct Aparte {
    /// Por ruta. Con «304 » delante, lo que se contesta a quien ya la tiene.
    crudas: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pedidos: Arc<Mutex<Vec<String>>>,
    /// A quien pida esta ruta no se le deja nunca de mandar; y cuánto se le ha llegado a mandar.
    sin_fin: Arc<Mutex<Option<String>>>,
    mandado: Arc<AtomicU64>,
}

struct Banco {
    raiz: PathBuf,
    archivos: Archivos,
    aparte: Aparte,
    servidor: String,
    clave: Ed25519Keypair,
    /// La que solo se usa si se pierde la otra. La app conoce las dos desde el principio.
    reserva: Ed25519Keypair,
    /// Segundos que espera la app para volver a probar.
    reintento: u32,
    /// La cuenta del Mac que la app cree que es la suya, si no es esta.
    cuenta: Option<u32>,
}

impl Banco {
    fn nuevo(nombre: &str) -> Self {
        Self::con(nombre, |_| {})
    }

    /// Con sus carpetas ya creadas y antes de llenarlas, deja poner discos en ellas.
    fn con(nombre: &str, preparar: impl FnOnce(&Path)) -> Self {
        let raiz = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!(
                "undaload-de-una-a-otra-{nombre}-{}",
                std::process::id()
            ));
        let _ = fs::remove_dir_all(&raiz);
        for carpeta in ["datos/sesion", "apps", "obra"] {
            fs::create_dir_all(raiz.join(carpeta)).expect("carpeta");
        }
        preparar(&raiz);
        fs::create_dir_all(raiz.join("datos/sesion")).expect("carpeta");
        let (archivos, aparte) = (Archivos::default(), Aparte::default());
        let banco = Self {
            servidor: servir(archivos.clone(), aparte.clone()),
            raiz,
            archivos,
            aparte,
            clave: generate_keypair().expect("clave"),
            reserva: generate_keypair().expect("clave"),
            reintento: 3600,
            cuenta: None,
        };
        fs::write(banco.dato("undaload.db"), "de la 0.1.0").expect("base");
        fs::write(banco.dato("ajustes.json"), "{}").expect("ajustes");
        // Ya se había dado por buena en otro arranque.
        fs::create_dir_all(banco.dato("actualizaciones")).expect("carpeta");
        fs::write(
            banco.dato("actualizaciones/arranque.json"),
            r#"{"confirmada":"0.1.0","novedades":"0.1.0"}"#,
        )
        .expect("registro");
        fabricar(&banco.app(), "0.1.0", "bien");
        banco
    }

    fn app(&self) -> PathBuf {
        self.raiz.join("apps/Prueba.app")
    }

    fn dato(&self, cual: &str) -> PathBuf {
        self.raiz.join("datos").join(cual)
    }

    /// Publica una versión y deja retocar el paquete antes de firmarlo.
    fn publicar(&self, version: &str, conducta: &str) -> String {
        self.publicar_con(&self.clave, version, conducta)
    }

    fn publicar_con(&self, clave: &Ed25519Keypair, version: &str, conducta: &str) -> String {
        self.anunciar(clave, version, &self.empaquetar(version, conducta, |_| {}))
    }

    /// El paquete de una versión, con la app retocada por `retocar` antes de cerrarlo.
    fn empaquetar(&self, version: &str, conducta: &str, retocar: impl FnOnce(&Path)) -> Vec<u8> {
        let obra = self.raiz.join("obra").join(version);
        let app = obra.join("Prueba.app");
        fabricar(&app, version, conducta);
        retocar(&app);
        let paquete = self.raiz.join(format!("{version}.tar.zst"));
        let rapido = PackOptions {
            zstd_level: 1,
            ..PackOptions::default()
        };
        pack_dir(&obra, &paquete, &rapido).expect("paquete");
        fs::read(&paquete).expect("paquete")
    }

    /// Firma y pone en el servidor `paquete` como la versión `version`, sea lo que sea lo que lleve.
    fn anunciar(&self, clave: &Ed25519Keypair, version: &str, paquete: &[u8]) -> String {
        self.anunciar_como(undaload_actualizar::PIEZA, clave, version, paquete)
    }

    /// Lo mismo, firmada como la pieza que se diga.
    fn anunciar_como(
        &self,
        pieza: &str,
        clave: &Ed25519Keypair,
        version: &str,
        paquete: &[u8],
    ) -> String {
        let (size, checksum) = sha256_reader(&mut &*paquete).expect("huella");
        let ruta = format!("/paquetes/v{version}/Prueba.tar.zst");
        let manifiesto = build_and_sign_manifest(
            &ManifestBuildInput {
                app: IDENTIFICADOR.to_owned(),
                artifact: pieza.to_owned(),
                channel: undaload_actualizar::CANAL.to_owned(),
                sequence: undaload_actualizar::secuencia(version).expect("versión"),
                version: version.to_owned(),
                rollout_percent: 100,
                required: false,
                notes: None,
                targets: vec![TargetArtifactInput {
                    target_key: plataforma().to_owned(),
                    url: format!("{}{ruta}", self.servidor),
                    size,
                    checksum,
                    patches: Vec::new(),
                }],
            },
            Some(clave.secret_key()),
        )
        .expect("manifiesto");
        self.poner(&ruta, paquete.to_vec(), 1.0);
        self.poner("/undaload.json", manifiesto.into_bytes(), 1.0);
        ruta
    }

    fn poner(&self, ruta: &str, datos: Vec<u8>, parte: f64) {
        let hasta = (datos.len() as f64 * parte) as usize;
        let mut archivos = self.archivos.lock().expect("archivos");
        archivos.insert(ruta.to_owned(), (datos, hasta));
    }

    /// Desde ahora, a quien pida `ruta` se le contesta esto.
    fn contestar(&self, ruta: &str, estado: &str, cabeceras: &str, cuerpo: &[u8]) {
        let mut todo = format!(
            "HTTP/1.1 {estado}\r\n{cabeceras}Content-Length: {}\r\n\r\n",
            cuerpo.len()
        )
        .into_bytes();
        todo.extend_from_slice(cuerpo);
        let mut crudas = self.aparte.crudas.lock().expect("crudas");
        crudas.insert(ruta.to_owned(), todo);
    }

    /// Vuelve a contestar con lo publicado.
    fn contestar_bien(&self, ruta: &str) {
        self.aparte.crudas.lock().expect("crudas").remove(ruta);
    }

    /// Lo que han pedido de `ruta`, cada vez con sus cabeceras.
    fn pedidos(&self, ruta: &str) -> Vec<String> {
        let suyo = format!("GET {ruta} ");
        let pedidos = self.aparte.pedidos.lock().expect("pedidos");
        pedidos
            .iter()
            .filter(|p| p.starts_with(&suyo))
            .cloned()
            .collect()
    }

    fn abrir(&self) -> Child {
        self.abrir_en(&self.app())
    }

    /// La abre otra persona. No es verdad: es esta misma cuenta, y la app cree que la suya es otra.
    fn abrir_otra_cuenta(&self) -> Child {
        fs::write(self.dato("otra-cuenta"), "").expect("abierta");
        let suya = Command::new(self.app().join("Contents/MacOS/prueba"))
            .arg("--otra-cuenta")
            .env("UNDALOAD_PRUEBA_DATOS", self.raiz.join("datos"))
            .stdin(Stdio::null())
            .spawn()
            .expect("la app abre");
        self.esperar("abierta en otra cuenta", || {
            let suyo = suya.id().to_string();
            self.procesos().iter().any(|(pid, _)| *pid == suyo)
        });
        suya
    }

    fn abrir_en(&self, app: &Path) -> Child {
        Command::new(app.join("Contents/MacOS/prueba"))
            .env("UNDALOAD_PRUEBA_DATOS", self.raiz.join("datos"))
            .env("UNDALOAD_PRUEBA_SERVIDOR", &self.servidor)
            .env(
                "UNDALOAD_PRUEBA_CLAVE",
                format!(
                    "{}\n{}",
                    self.clave.public_key_hex(),
                    self.reserva.public_key_hex()
                ),
            )
            .env("UNDALOAD_PRUEBA_REINTENTO", self.reintento.to_string())
            .envs(
                self.cuenta
                    .map(|c| ("UNDALOAD_PRUEBA_CUENTA", c.to_string())),
            )
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("la app abre")
    }

    fn pedir(&self, que: &str) {
        fs::write(self.dato("pedido.nuevo"), que).expect("pedido");
        fs::rename(self.dato("pedido.nuevo"), self.dato("pedido")).expect("pedido");
    }

    fn diario(&self) -> String {
        fs::read_to_string(self.dato("diario.txt")).unwrap_or_default()
    }

    fn espera(&self, que: &str) {
        self.esperar(que, || self.diario().contains(que));
    }

    /// Si se pasa del tope falla, pero antes mira si acaba llegando: no es lo mismo un Mac cargado que una app que se ha quedado
    /// a medias.
    fn esperar(&self, que: &str, hasta: impl Fn() -> bool) {
        let desde = Instant::now();
        while !hasta() {
            if desde.elapsed() >= TOPE {
                let estado = self.como_esta();
                while !hasta() && desde.elapsed() < TOPE * 2 {
                    std::thread::sleep(Duration::from_millis(100));
                }
                let segundos = desde.elapsed().as_secs();
                let fin = if hasta() {
                    format!("LLEGA TARDE, a los {segundos} s")
                } else {
                    format!("NO LLEGA en {segundos} s")
                };
                panic!(
                    "«{que}»: {fin}. Al agotarse:\n{estado}\nAhora:\n{}",
                    self.como_esta()
                );
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// Lo que hace falta para saber dónde se ha quedado.
    fn como_esta(&self) -> String {
        let leer = |cual: &str| fs::read_to_string(self.dato(cual)).unwrap_or_default();
        let procesos = Command::new("/bin/ps")
            .args(["-axww", "-o", "pid=,ppid=,stat=,etime=,command="])
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .expect("ps");
        let raiz = self.raiz.to_string_lossy().into_owned();
        let suyos: Vec<String> = String::from_utf8_lossy(&procesos.stdout)
            .lines()
            .filter(|l| l.contains(&raiz))
            .map(|l| l.replace(&raiz, "…"))
            .collect();
        format!(
            "puesta la {}\ndiario:\n{}\nregistro:\n{}\nquién tiene los datos: {}\nprocesos:\n{}\ncarpeta: {:?}",
            self.version(),
            self.diario(),
            leer("actualizaciones/arranque.json"),
            leer("en-uso/quien").replace('\n', " "),
            suyos.join("\n"),
            self.a_medias()
        )
    }

    /// Espera a que termine un proceso, sin quedarse para siempre si no lo hace.
    fn acaba(&self, app: &mut Child) {
        let app = std::cell::RefCell::new(app);
        self.esperar("termina", || {
            app.borrow_mut().try_wait().expect("proceso").is_some()
        });
    }

    fn version(&self) -> String {
        version_de(&self.app())
    }

    /// Lo que se ha quedado a medio preparar, con los datos o al lado de la app.
    fn a_medias(&self) -> Vec<String> {
        let al_lado = fs::read_dir(self.raiz.join("apps")).into_iter().flatten();
        let al_lado = al_lado.flatten().map(|e| e.path());
        let ocultas = al_lado.filter(|r| {
            r.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(".undaload"))
        });
        std::iter::once(self.dato("actualizaciones"))
            .chain(ocultas)
            .flat_map(|c| fs::read_dir(c).into_iter().flatten().flatten())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("stage-") || n.starts_with("ready-"))
            .collect()
    }

    fn base(&self) -> String {
        fs::read_to_string(self.dato("undaload.db")).unwrap_or_default()
    }

    /// Se ha dado por buena y no queda nada guardado para volver.
    fn asentada(&self, version: &str) {
        let registro = || fs::read_to_string(self.dato("actualizaciones/arranque.json"));
        let confirmada = format!(r#""confirmada": "{version}""#);
        self.esperar("se da por buena", || {
            registro().is_ok_and(|r| r.contains(&confirmada) && r.contains(r#""estreno": null"#))
                && !self.dato("actualizaciones/anterior").exists()
                && !self.dato("actualizaciones/datos-de-antes").exists()
        });
    }

    /// Los paquetes a la vista junto a la app: lo que la persona encuentra en su carpeta.
    fn a_la_vista(&self) -> Vec<PathBuf> {
        let dentro = fs::read_dir(self.raiz.join("apps")).expect("carpeta");
        dentro
            .flatten()
            .map(|e| e.path())
            .filter(|r| {
                let nombre = r
                    .file_name()
                    .expect("nombre")
                    .to_string_lossy()
                    .into_owned();
                !nombre.starts_with('.') && undaload_sistema::es_app(r)
            })
            .collect()
    }

    /// La app preparada, a punto de instalarse.
    fn preparada(&self) -> PathBuf {
        let actualizaciones = fs::read_dir(self.dato("actualizaciones")).expect("carpeta");
        let lista = actualizaciones
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("ready-"))
            .expect("lo preparado");
        lista.path().join("unpacked/Prueba.app")
    }

    /// El proceso que está cambiando la app, si lo hay: es la instalada, y se la conoce por la orden que lleva.
    fn quien_cambia(&self) -> Option<String> {
        let salida = Command::new("/bin/ps")
            .args(["-axww", "-o", "pid=,command="])
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .expect("ps");
        let raiz = self.raiz.to_string_lossy().into_owned();
        String::from_utf8_lossy(&salida.stdout)
            .lines()
            .filter_map(|l| l.trim().split_once(' '))
            .find(|(_, orden)| orden.trim().starts_with(&raiz) && orden.contains(" --poner-1 "))
            .map(|(pid, _)| pid.to_owned())
    }

    /// Cambia el número de quien pone la nueva por el de otro. Sin `desde`, como lo apuntaba una versión anterior.
    fn con_el_numero_de(&self, otro: u32, desde: Option<u64>) {
        let ruta = self.dato("actualizaciones/arranque.json");
        let leido = fs::read(&ruta).expect("registro");
        let mut leido: serde_json::Value = serde_json::from_slice(&leido).expect("se entiende");
        if let Some(entrega) = leido["entrega"].as_object_mut() {
            entrega.insert("quien".into(), otro.into());
            entrega.remove("desde");
            entrega.extend(desde.map(|d| ("desde".into(), d.into())));
        }
        fs::write(&ruta, leido.to_string()).expect("registro");
    }

    /// Olvida lo que se iba a poner, como la app al abrirse pasado el tope.
    fn sin_entrega(&self) {
        let ruta = self.dato("actualizaciones/arranque.json");
        let leido = fs::read(&ruta).expect("registro");
        let mut leido: serde_json::Value = serde_json::from_slice(&leido).expect("se entiende");
        assert!(leido["entrega"].is_object(), "{leido}");
        leido["entrega"] = serde_json::Value::Null;
        fs::write(&ruta, leido.to_string()).expect("registro");
    }

    /// Pase lo que pase, queda una entera a la vista, y al abrirla acaba todo en su sitio y sin restos.
    fn se_arregla_sola(&self) {
        let quedan = self.a_la_vista();
        let entera = quedan
            .iter()
            .find(|a| bien_firmada(a))
            .unwrap_or_else(|| panic!("no queda ninguna entera: {quedan:?}"));
        let antes = self.diario().matches("abre ").count();
        let mut abierta = self.abrir_en(entera);
        self.esperar("abre", || self.diario().matches("abre ").count() > antes);
        self.cerrar();
        self.acaba(&mut abierta);
        assert_eq!(self.a_la_vista(), [self.app()]);
        assert!(bien_firmada(&self.app()));
        // Y sigue pudiendo ponerse al día.
        let listas = || self.diario().matches(r#"Lista("0.2.0")"#).count();
        let habia = listas();
        let mut otra_vez = self.abrir();
        if self.version() == "0.1.0" {
            self.esperar("otra vez lista", || listas() > habia);
        }
        self.pedir("cerrar");
        self.acaba(&mut otra_vez);
        self.esperar("el cambio", || self.version() == "0.2.0");
    }

    /// Cierra la que esté abierta, la haya lanzado quien la haya lanzado.
    fn cerrar(&self) {
        self.pedir("cerrar");
        let ejecutable = self.app().join("Contents/MacOS/prueba");
        self.esperar("se cierra", || {
            let suyos = |(_, ruta): &(String, String)| Path::new(ruta) == ejecutable;
            !self.procesos().iter().any(suyos)
        });
    }

    /// Procesos de esta prueba, por la ruta de su ejecutable.
    fn procesos(&self) -> Vec<(String, String)> {
        let salida = Command::new("/bin/ps")
            .args(["-axww", "-o", "pid=,comm="])
            // Sin idioma puesto, `ps` cambia las tildes de las rutas.
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .expect("ps");
        let raiz = self.raiz.to_string_lossy().into_owned();
        String::from_utf8_lossy(&salida.stdout)
            .lines()
            .filter_map(|l| l.trim().split_once(' '))
            .map(|(pid, ruta)| (pid.to_owned(), ruta.trim().to_owned()))
            .filter(|(_, ruta)| ruta.starts_with(&raiz))
            .collect()
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        // También a quien hace el cambio: `NSWorkspace` espera medio minuto a que una app salude, y esta,
        // que no tiene interfaz, no lo hace.
        for (pid, _) in self.procesos() {
            let _ = Command::new("/bin/kill").args(["-KILL", &pid]).status();
        }
        for disco in ["apps", "datos"] {
            let _ = Command::new("/usr/bin/hdiutil")
                .args(["detach", "-force", "-quiet"])
                .arg(self.raiz.join(disco))
                .output();
        }
        // Lo que una prueba cerró se abre, o no se podría borrar.
        let _ = Command::new("/usr/bin/chflags")
            .args(["-R", "nouchg"])
            .arg(self.raiz.join("apps"))
            .output();
        permisos(&self.raiz.join("apps"), 0o755);
        let registro = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
        let _ = Command::new(registro).arg("-u").arg(self.app()).output();
        let _ = fs::remove_dir_all(&self.raiz);
    }
}

fn plataforma() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "darwin-aarch64"
    } else {
        "darwin-x86_64"
    }
}

fn version_de(app: &Path) -> String {
    let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap_or_default();
    let tras = |s: &str, que: &str| s.split_once(que).map(|(_, r)| r.to_owned());
    tras(&plist, "ShortVersionString</key>")
        .and_then(|r| tras(&r, "<string>"))
        .and_then(|r| r.split_once('<').map(|(v, _)| v.to_owned()))
        .unwrap_or_default()
}

fn fabricar(app: &Path, version: &str, conducta: &str) {
    let marca = undaload_actualizar::MARCA.map_or_else(String::new, |m| {
        format!("\n<key>UndaloadCopia</key><string>{m}</string>")
    });
    let contenido = app.join("Contents");
    fs::create_dir_all(contenido.join("MacOS")).expect("carpeta");
    fs::create_dir_all(contenido.join("Resources")).expect("carpeta");
    let ejemplo = std::env::current_exe()
        .expect("prueba")
        .ancestors()
        .map(|carpeta| carpeta.join("examples/app_de_prueba"))
        .find(|ejemplo| ejemplo.exists())
        .expect("la app de mentira compilada");
    fs::copy(ejemplo, contenido.join("MacOS/prueba")).expect("ejecutable");
    fs::write(contenido.join("Resources/conducta"), conducta).expect("conducta");
    fs::write(
        contenido.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{IDENTIFICADOR}</string>
<key>CFBundleExecutable</key><string>prueba</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>LSUIElement</key><true/>{marca}
</dict></plist>
"#
        ),
    )
    .expect("Info.plist");
    firmar(app);
}

fn bien_firmada(app: &Path) -> bool {
    let firma = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"])
        .arg(app)
        .output();
    firma.expect("codesign").status.success()
}

/// Los certificados de estas pruebas: el de Undaload y el de otro. Viven en un llavero suyo, que se va con la carpeta temporal
/// y que macOS no mira: el de la persona no se toca ni para leerlo.
struct Certificados {
    llavero: PathBuf,
    nuestro: String,
    de_otro: String,
}

fn certificados() -> &'static Certificados {
    static HECHOS: OnceLock<Certificados> = OnceLock::new();
    HECHOS.get_or_init(|| {
        let obra = std::env::temp_dir().join("firmas");
        fs::create_dir_all(&obra).expect("carpeta");
        let llavero = obra.join("pruebas.keychain-db");
        let orden = |programa: &str, argumentos: &[&str]| {
            let hecho = Command::new(programa)
                .args(argumentos)
                .current_dir(&obra)
                .stdin(Stdio::null())
                .output()
                .expect(programa);
            assert!(hecho.status.success(), "{programa}: {hecho:?}");
            String::from_utf8_lossy(&hecho.stdout).into_owned()
        };
        let suyo = llavero.to_str().expect("ruta");
        orden("/usr/bin/security", &["create-keychain", "-p", "prueba", suyo]);
        orden("/usr/bin/security", &["set-keychain-settings", suyo]);
        orden("/usr/bin/security", &["unlock-keychain", "-p", "prueba", suyo]);
        let como = "[req]\ndistinguished_name=quien\nx509_extensions=para\nprompt=no\n[quien]\nCN=Prueba\n[para]\n\
                    basicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\n\
                    extendedKeyUsage=critical,codeSigning\n";
        fs::write(obra.join("que.cnf"), como).expect("configuración");
        let hacer = |nombre: &str| {
            let [clave, papel, todo] = ["key", "pem", "p12"].map(|e| format!("{nombre}.{e}"));
            let hecho = [
                "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", "que.cnf",
                "-keyout", &clave, "-out", &papel,
            ];
            orden("/usr/bin/openssl", &hecho);
            let junto = [
                "pkcs12", "-export", "-name", nombre, "-inkey", &clave, "-in", &papel, "-out",
                &todo, "-passout", "pass:prueba",
            ];
            orden("/usr/bin/openssl", &junto);
            let dentro = [
                "import", &todo, "-P", "prueba", "-T", "/usr/bin/codesign", "-k", suyo,
            ];
            orden("/usr/bin/security", &dentro);
            let huella = ["x509", "-in", &papel, "-noout", "-fingerprint", "-sha1"];
            let dicha = orden("/usr/bin/openssl", &huella);
            let (_, huella) = dicha.trim().split_once('=').expect("huella");
            huella.replace(':', "")
        };
        let (nuestro, de_otro) = (hacer("nuestro"), hacer("de-otro"));
        let sin_preguntar = [
            "set-key-partition-list", "-S", "apple:,codesign:", "-s", "-k", "prueba", suyo,
        ];
        orden("/usr/bin/security", &sin_preguntar);
        Certificados {
            llavero,
            nuestro,
            de_otro,
        }
    })
}

/// Como firma Undaload.
fn firmar(app: &Path) {
    firmar_con(app, &certificados().nuestro);
}

/// Con el certificado de otro, o sin ninguno, que lo hace cualquiera.
fn firmar_con(app: &Path, quien: &str) {
    let firma = Command::new("/usr/bin/codesign")
        .args(["--force", "--timestamp=none", "--keychain"])
        .arg(&certificados().llavero)
        .args(["--sign", quien])
        .arg(app)
        .output()
        .expect("codesign");
    assert!(firma.status.success(), "{firma:?}");
}

const SIN_CERTIFICADO: &str = "-";

fn permisos(ruta: &Path, modo: u32) {
    let _ = fs::set_permissions(ruta, std::os::unix::fs::PermissionsExt::from_mode(modo));
}

fn servir(archivos: Archivos, aparte: Aparte) -> String {
    let puerta = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let direccion = format!("http://{}", puerta.local_addr().expect("dirección"));
    std::thread::spawn(move || {
        for conexion in puerta.incoming().flatten() {
            let mut lineas = BufReader::new(&conexion).lines();
            let mut pedido = lineas.next().and_then(Result::ok).unwrap_or_default();
            let ruta = pedido.split(' ').nth(1).unwrap_or_default().to_owned();
            while let Some(Ok(linea)) = lineas
                .next()
                .filter(|l| !matches!(l, Ok(l) if l.is_empty()))
            {
                pedido = format!("{pedido}\n{}", linea.to_ascii_lowercase());
            }
            let ya_la_tiene = pedido.contains("\nif-none-match: ");
            aparte.pedidos.lock().expect("pedidos").push(pedido);
            let mut conexion = &conexion;
            let cruda = {
                let crudas = aparte.crudas.lock().expect("crudas");
                let igual = crudas.get(&format!("304 {ruta}")).filter(|_| ya_la_tiene);
                igual.or_else(|| crudas.get(&ruta)).cloned()
            };
            let sin_fin = aparte.sin_fin.lock().expect("sin fin").as_ref() == Some(&ruta);
            if let Some(cruda) = cruda {
                let _ = conexion.write_all(&cruda);
                let relleno = [b' '; 64 * 1024];
                while sin_fin && conexion.write_all(&relleno).is_ok() {
                    aparte
                        .mandado
                        .fetch_add(relleno.len() as u64, Ordering::Relaxed);
                }
                continue;
            }
            let hallado = archivos.lock().expect("archivos").get(&ruta).cloned();
            let _ = match hallado {
                Some((datos, hasta)) => write!(
                    conexion,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    datos.len()
                )
                .and_then(|()| conexion.write_all(&datos[..hasta])),
                None => write!(conexion, "HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n"),
            };
        }
    });
    direccion
}

#[test]
fn se_instala_al_cerrar_y_se_estrena_al_abrir() {
    let b = Banco::nuevo("al-cerrar");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    assert_eq!(b.version(), "0.1.0", "mientras se usa no se toca");
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    assert_eq!(b.base(), "de la 0.1.0", "nadie ha abierto la nueva todavía");
    let mut nueva = b.abrir();
    b.espera("abre 0.2.0 vuelta=no novedades=true sin_ventana=false");
    b.asentada("0.2.0");
    assert_eq!(b.base(), "de la 0.2.0");
    b.pedir("cerrar");
    b.acaba(&mut nueva);
}

#[test]
fn si_nadie_mira_se_reabre_sola_y_sin_ventana() {
    let b = Banco::nuevo("sola");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("nadie-mira");
    b.acaba(&mut vieja);
    b.espera("abre 0.2.0 vuelta=no novedades=true sin_ventana=true");
    b.asentada("0.2.0");
    b.cerrar();
}

/// Se instaló al cerrar: al estrenarla no la mira nadie más que la versión de antes.
#[test]
fn si_la_nueva_se_cae_vuelve_la_de_antes_con_sus_datos() {
    let b = Banco::nuevo("se-cae");
    b.publicar("0.2.0", "muere-despues");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let mut nueva = b.abrir();
    b.acaba(&mut nueva);
    b.espera("abre 0.1.0 vuelta=0.2.0");
    assert_eq!(b.version(), "0.1.0");
    // Y no vuelve a caer en ella.
    b.espera(r#"Descartada("0.2.0")"#);
    let tras_volver = b.diario();
    let (_, tras_volver) = tras_volver.split_once("vuelta=0.2.0").expect("vuelta");
    assert!(!tras_volver.contains("Lista"), "{tras_volver}");
    assert_eq!(b.base(), "de la 0.1.0");
    // La siguiente sí.
    b.publicar("0.2.1", "bien");
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.1")"#);
    b.cerrar();
    b.esperar("el cambio", || b.version() == "0.2.1");
}

/// Sin poder escribir el registro nadie sabría que la nueva falla: se queda la de antes, con sus datos.
#[test]
fn si_no_se_puede_apuntar_el_estreno_se_queda_la_de_antes() {
    let b = Banco::nuevo("sin-apuntar");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let registro = b.dato("actualizaciones/arranque.json");
    fs::remove_file(&registro).expect("registro");
    fs::create_dir_all(registro.join("estorbo")).expect("estorbo");
    let mut nueva = b.abrir();
    b.acaba(&mut nueva);
    b.espera("abre 0.1.0 vuelta=0.2.0");
    assert_eq!(b.version(), "0.1.0");
    assert_eq!(b.base(), "de la 0.1.0");
    b.cerrar();
    assert_eq!(b.version(), "0.1.0", "no se vuelve a instalar sola");
}

#[test]
fn si_se_cae_antes_de_verse_o_se_cuelga_tambien_vuelve() {
    let casos = [
        ("muere-antes", "instalar"),
        ("muere-antes", "cerrar"),
        ("se-cuelga", "cerrar"),
    ];
    std::thread::scope(|s| {
        for (conducta, como) in casos {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("{conducta}-{como}"));
                b.publicar("0.2.0", conducta);
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                b.pedir(como);
                b.acaba(&mut vieja);
                if como == "cerrar" {
                    b.esperar("el cambio", || b.version() == "0.2.0");
                    let _ = b.abrir().wait();
                }
                b.espera("abre 0.1.0 vuelta=0.2.0");
                assert_eq!(
                    (b.version().as_str(), b.base().as_str()),
                    ("0.1.0", "de la 0.1.0")
                );
                b.cerrar();
            });
        }
    });
}

#[test]
fn la_que_no_puede_con_los_datos_no_llega_a_instalarse() {
    let b = Banco::nuevo("ensayo");
    b.publicar("0.2.0", "no-pasa-el-ensayo");
    let mut vieja = b.abrir();
    b.espera(r#"Descartada("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(b.version(), "0.1.0");
    assert!(!b.dato("actualizaciones/ensayo").exists());
}

#[test]
fn un_corte_se_reintenta_y_un_paquete_cambiado_se_tira() {
    let b = Banco::nuevo("corte");
    let ruta = b.publicar("0.2.0", "bien");
    let bueno = fs::read(b.raiz.join("0.2.0.tar.zst")).expect("paquete");
    b.poner(&ruta, bueno.clone(), 0.5);
    let mut vieja = b.abrir();
    b.espera("Fallo(SinRed)");
    let mut cambiado = bueno.clone();
    let medio = cambiado.len() / 2;
    cambiado[medio] ^= 1;
    b.poner(&ruta, cambiado, 1.0);
    b.pedir("buscar");
    b.espera("Fallo(NoEsDeFiar)");
    assert!(!b.diario().contains("Lista"), "{}", b.diario());
    b.poner(&ruta, bueno, 1.0);
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

#[test]
fn ni_la_firma_de_otro_ni_una_version_anterior() {
    let b = Banco::nuevo("firma");
    let ajena = generate_keypair().expect("clave");
    b.publicar_con(&ajena, "0.2.0", "bien");
    let mut app = b.abrir();
    b.espera("Fallo(NoEsDeFiar)");
    b.publicar("0.0.9", "bien");
    b.pedir("buscar");
    b.espera("estado AlDia");
    b.pedir("cerrar");
    b.acaba(&mut app);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(b.version(), "0.1.0");
    assert!(!b.diario().contains("Bajando"), "{}", b.diario());
}

/// Quien la abre muchas veces al día no pregunta cada vez, pero si lo pide se mira en el acto.
#[test]
fn abrirla_otra_vez_no_vuelve_a_preguntar_hasta_el_dia_siguiente() {
    let b = Banco::nuevo("mirado");
    b.publicar("0.1.0", "bien");
    let mut app = b.abrir();
    b.espera("estado AlDia");
    b.pedir("cerrar");
    b.acaba(&mut app);
    b.publicar("0.2.0", "bien");
    let mut app = b.abrir();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!b.diario().contains("0.2.0"), "{}", b.diario());
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut app);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Sin nadie al otro lado no se toca nada, y se dice.
#[test]
fn sin_red_lo_dice_y_no_toca_nada() {
    let mut b = Banco::nuevo("sin-red");
    // Un puerto que ha existido y ya no: nadie contesta en él.
    let puerta = TcpListener::bind("127.0.0.1:0").expect("puerto");
    b.servidor = format!("http://{}", puerta.local_addr().expect("dirección"));
    drop(puerta);
    let mut app = b.abrir();
    b.espera("Fallo(SinRed)");
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert_eq!(
        (b.version().as_str(), b.base().as_str()),
        ("0.1.0", "de la 0.1.0")
    );
}

/// Perdida la principal, lo firmado con la de reserva lo acepta la app que ya estaba puesta, y la siguiente también.
#[test]
fn con_la_clave_de_reserva_tambien_se_pone_al_dia() {
    let b = Banco::nuevo("reserva");
    for (de, a) in [("0.1.0", "0.2.0"), ("0.2.0", "0.3.0")] {
        b.publicar_con(&b.reserva, a, "bien");
        let mut app = b.abrir();
        b.espera(&format!(r#"Lista("{a}")"#));
        assert_eq!(b.version(), de);
        if a == "0.3.0" {
            b.asentada("0.2.0");
        }
        b.pedir("cerrar");
        b.acaba(&mut app);
        b.esperar("el cambio", || b.version() == a);
    }
}

/// La publicada y la de un Mac llevan las mismas claves y el mismo identificador. Bien firmada y más nueva, la de la otra no
/// entra: ni firmada como lo que es, ni firmada por error como esta. Vale para las dos, según con qué se compile.
#[test]
fn la_de_la_otra_copia_no_entra_aunque_este_bien_firmada() {
    let otra = if matches!(undaload_actualizar::PIEZA, "app") {
        (
            "app-otra",
            "\n<key>UndaloadCopia</key><string>otra</string>",
        )
    } else {
        ("app", "")
    };
    let mia = undaload_actualizar::MARCA.map_or_else(String::new, |m| {
        format!("\n<key>UndaloadCopia</key><string>{m}</string>")
    });
    let hacer = |b: &Banco| {
        b.empaquetar("0.2.0", "bien", |app| {
            let ruta = app.join("Contents/Info.plist");
            let plist = fs::read_to_string(&ruta).expect("Info.plist");
            let hueco = "<key>LSUIElement</key><true/>";
            let suya = plist.replace(&format!("{hueco}{mia}"), &format!("{hueco}{}", otra.1));
            assert_ne!(plist, suya, "no se ha cambiado la marca");
            fs::write(&ruta, suya).expect("Info.plist");
            firmar(app);
        })
    };
    for (caso, pieza, dice) in [
        ("como-la-otra", otra.0, "Fallo(NoEsDeFiar)"),
        (
            "como-esta",
            undaload_actualizar::PIEZA,
            r#"Descartada("0.2.0")"#,
        ),
    ] {
        let b = Banco::nuevo(caso);
        let paquete = hacer(&b);
        b.anunciar_como(pieza, &b.clave, "0.2.0", &paquete);
        let mut app = b.abrir();
        b.espera(dice);
        assert!(!b.diario().contains("Lista"), "{caso}: {}", b.diario());
        b.pedir("cerrar");
        b.acaba(&mut app);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(b.version(), "0.1.0", "{caso}");
        assert_eq!(b.base(), "de la 0.1.0", "{caso}");
    }
}

/// Lo que hay a la vista no impide lo que pide la persona; lo que está a medias, sí.
#[test]
fn estrenarla_ya_vale_con_una_busqueda_hecha_y_no_con_algo_a_medias() {
    let b = Banco::nuevo("ya");
    b.publicar("0.2.0", "bien");
    for estorbo in ["a-la-vista", "a-medias"] {
        fs::write(b.dato(estorbo), "").expect("estorbo");
    }
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    for pedido in ["nadie-mira", "instalar"] {
        b.pedir(pedido);
        std::thread::sleep(Duration::from_millis(700));
        assert!(!b.diario().contains("Instalando"), "{pedido}");
    }
    fs::remove_file(b.dato("a-medias")).expect("estorbo");
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.espera("abre 0.2.0");
    b.cerrar();
}

/// Dos copias en rutas distintas con los mismos datos. La nueva guardaba una
/// copia, la de siempre seguía escribiendo y, al volver atrás, eso se perdía.
#[test]
fn con_una_abierta_otra_no_toca_los_datos_ni_vuelve_atras() {
    let b = Banco::nuevo("dos");
    let mut primera = b.abrir();
    b.espera("abre 0.1.0");
    let otra = b.raiz.join("obra/Prueba.app");
    fabricar(&otra, "0.2.0", "muere-antes");
    let registro = || fs::read(b.dato("actualizaciones/arranque.json")).expect("registro");
    let antes = registro();
    for _ in 0..3 {
        let mut segunda = b.abrir_en(&otra);
        b.acaba(&mut segunda);
    }
    let vista = format!("0.2.0 ve abierta Some({:?})", b.app());
    assert_eq!(b.diario().matches(&vista).count(), 3, "{}", b.diario());
    assert!(registro() == antes, "se ha contado como un arranque");
    assert!(!b.dato("actualizaciones/datos-de-antes").exists());
    assert_eq!(b.base(), "de la 0.1.0");
    // Un cierre a las bravas no la deja cerrada para siempre.
    primera.kill().expect("matar");
    primera.wait().expect("fin");
    let mut otra_vez = b.abrir();
    b.esperar("abrirse", || b.diario().matches("abre 0.1.0").count() == 2);
    b.pedir("cerrar");
    b.acaba(&mut otra_vez);
}

/// Los argumentos buenos, con otro valor en `cual`.
fn con_otro(buenos: &[(&str, String)], cual: &str, valor: &str) -> Vec<String> {
    let suyo = |(nombre, bueno): &(&str, String)| {
        let valor = if *nombre == cual { valor } else { bueno };
        [(*nombre).to_owned(), valor.to_owned()]
    };
    buenos.iter().flat_map(suyo).collect()
}

/// Cualquier programa puede abrir la app con sus órdenes de dentro, y se cumplirían con los permisos que tenga ella.
#[test]
fn con_una_orden_que_no_cuadra_no_se_toca_nada() {
    let b = Banco::nuevo("orden-ajena");
    let texto = |r: &Path| r.to_str().expect("ruta").to_owned();
    let huella = "a".repeat(64);
    let preparada = b.dato(&format!("actualizaciones/ready-{huella}-1-1"));
    let nueva = preparada.join("unpacked/Prueba.app");
    fabricar(&nueva, "0.2.0", "bien");
    let ajena = b.raiz.join("Mensajes");
    fs::create_dir_all(&ajena).expect("carpeta");
    fs::write(ajena.join("privado"), "x").expect("archivo");
    let otra = b.raiz.join("obra/Otra.app");
    fabricar(&otra, "0.1.0", "bien");
    let plist = otra.join("Contents/Info.plist");
    let suya = fs::read_to_string(&plist).expect("ficha");
    fs::write(&plist, suya.replace(IDENTIFICADOR, "org.otra.app")).expect("ficha");
    let posterior = b.raiz.join("obra/Posterior.app");
    fabricar(&posterior, "0.3.0", "bien");
    // Si llega a abrirse, se nota.
    let ajeno = b.raiz.join("ajeno.sh");
    let marca = b.raiz.join("abierto");
    fs::write(
        &ajeno,
        format!("#!/bin/sh\n/usr/bin/touch '{}'\n", marca.display()),
    )
    .expect("guion");
    let deja = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(&ajeno, deja).expect("permisos");
    let lanzar = |app: &Path, argumentos: Vec<String>| {
        let mut hijo = Command::new(app.join("Contents/MacOS/prueba"))
            .args(argumentos)
            .env("UNDALOAD_PRUEBA_DATOS", b.raiz.join("datos"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("la app abre");
        b.acaba(&mut hijo);
        hijo.wait().expect("fin").code()
    };
    let intacto = |caso: &str| {
        assert_eq!(b.version(), "0.1.0", "{caso}");
        for (app, version) in [(&nueva, "0.2.0"), (&otra, "0.1.0"), (&posterior, "0.3.0")] {
            assert_eq!(version_de(app), version, "{caso}");
        }
        assert!(ajena.join("privado").exists(), "{caso}");
        assert!(!marca.exists() && !b.raiz.join("sacada").exists(), "{caso}");
        assert!(!b.dato("actualizaciones/apply.log").exists(), "{caso}");
    };

    let buenos = [
        ("--wait", "0".to_owned()),
        ("--dest", texto(&b.app())),
        ("--staged", texto(&nueva)),
        ("--ready-dir", texto(&preparada)),
        ("--exe-rel", "Contents/MacOS/prueba".to_owned()),
        ("--version", "0.2.0".to_owned()),
        ("--sha256", huella.clone()),
        ("--updates", texto(&b.dato("actualizaciones"))),
    ];
    let cambio = |cual: &str, valor: &str| {
        let mut todo = vec!["--apply-update".to_owned()];
        todo.extend(con_otro(&buenos, cual, valor));
        todo
    };
    for (cual, valor) in [
        ("--dest", texto(&ajena)),
        ("--dest", texto(&b.raiz.join("sacada"))),
        ("--dest", texto(&otra)),
        ("--dest", texto(&posterior)),
        ("--staged", texto(&ajena)),
        ("--staged", texto(&b.app())),
        ("--ready-dir", texto(&ajena)),
        ("--exe-rel", texto(&ajeno)),
        ("--exe-rel", texto(&nueva.join("Contents/MacOS/prueba"))),
        ("--exe-rel", "Contents/MacOS/../MacOS/prueba".to_owned()),
        ("--updates", texto(&ajena)),
        ("--sha256", "b".repeat(64)),
    ] {
        let mut orden = cambio(cual, &valor);
        orden.push("--relaunch".to_owned());
        assert_eq!(lanzar(&nueva, orden), Some(2), "{cual} {valor}");
        intacto(&format!("{cual} {valor}"));
    }
    // La instalada tampoco la cumple, aunque todo lo demás esté bien.
    assert_eq!(lanzar(&b.app(), cambio("", "")), Some(2));
    intacto("la instalada");
    // Y la buena, sí.
    assert_eq!(lanzar(&nueva, cambio("", "")), Some(0));
    assert_eq!(b.version(), "0.2.0");
    assert!(!preparada.exists());

    // Ahora la otra orden: la de antes, que repone la suya.
    let anterior = b.dato("actualizaciones/anterior");
    fabricar(&anterior, "0.1.0", "bien");
    let _ = fs::remove_file(b.dato("actualizaciones/apply.log"));
    let vigilar = |cual: &str, valor: &str| {
        let suyo = |nombre: &str, bueno: String| {
            let valor = if nombre == cual {
                valor.to_owned()
            } else {
                bueno
            };
            format!("{nombre:?}:{valor:?}")
        };
        let rutas = [
            suyo("carpeta", texto(&b.dato("actualizaciones"))),
            suyo("anterior", texto(&anterior)),
            suyo("ejecutable", texto(&anterior.join("Contents/MacOS/prueba"))),
            suyo("app", texto(&b.app())),
            suyo("reabrir", "directo".to_owned()),
        ];
        let resto = r#""proceso":1,"version":"0.2.0","huella":"","via":"al-cerrar","reponer":true,"paciencia":{"secs":1,"nanos":0}"#;
        let orden = format!("{{{},{resto}}}", rutas.join(","));
        vec!["--vigilar-arranque-1".to_owned(), orden]
    };
    for (cual, valor) in [
        ("carpeta", texto(&ajena)),
        ("anterior", texto(&ajena)),
        ("ejecutable", texto(&ajeno)),
        ("ejecutable", texto(&anterior.join("../../../ajeno.sh"))),
        ("app", texto(&ajena)),
        ("app", texto(&otra)),
        ("reabrir", "sistema".to_owned()),
    ] {
        assert_eq!(
            lanzar(&anterior, vigilar(cual, &valor)),
            Some(2),
            "{cual} {valor}"
        );
        assert_eq!(
            (b.version(), version_de(&anterior)),
            ("0.2.0".to_owned(), "0.1.0".to_owned())
        );
        assert!(
            ajena.join("privado").exists() && !marca.exists(),
            "{cual} {valor}"
        );
        assert_eq!(version_de(&otra), "0.1.0");
    }
    // Aunque todo cuadre, a la que ya se dio por buena no la quita nadie.
    let registro = b.dato("actualizaciones/arranque.json");
    fs::write(&registro, r#"{"confirmada":"0.2.0"}"#).expect("registro");
    assert_eq!(lanzar(&anterior, vigilar("", "")), Some(2));
    assert_eq!(b.version(), "0.2.0", "vuelve a una versión vieja");
    // Solo mientras se estrena.
    let estreno = r#"{"confirmada":"0.1.0","estreno":{"version":"0.2.0","intentos":2}}"#;
    fs::write(&registro, estreno).expect("registro");
    assert_eq!(lanzar(&anterior, vigilar("", "")), Some(0));
    assert_eq!(b.version(), "0.1.0", "repone la suya");
}

/// Con una lista llega otra: lo que se instala es lo que ha pasado el ensayo, y no lo último que ha llegado.
#[test]
fn lo_que_no_ha_pasado_el_ensayo_no_se_instala() {
    for como in ["cerrar", "instalar"] {
        let b = Banco::nuevo(&format!("sin-ensayar-{como}"));
        b.publicar("0.2.0", "bien");
        let mut vieja = b.abrir();
        b.espera(r#"Lista("0.2.0")"#);
        b.publicar("0.3.0", "tarda-en-ensayar");
        if como == "instalar" {
            // En la misma vuelta: `rune-update` baja la nueva y pide cerrar para instalarla.
            b.pedir("buscar-e-instalar");
            b.espera(r#"Ensayando("0.3.0")"#);
            assert!(vieja.try_wait().expect("proceso").is_none(), "no se cierra");
        } else {
            b.pedir("buscar");
            b.espera(r#"Ensayando("0.3.0")"#);
        }
        b.pedir("cerrar");
        b.acaba(&mut vieja);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(b.version(), "0.1.0", "{como}");
    }
}

/// Entre un arranque y otro, lo ya extraído lo puede haber cambiado cualquiera: se baja y se comprueba otra vez.
#[test]
fn lo_preparado_en_otro_arranque_no_se_da_por_bueno() {
    let b = Banco::nuevo("retomar");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    vieja.kill().expect("matar");
    vieja.wait().expect("fin");
    let preparada = fs::read_dir(b.dato("actualizaciones"))
        .expect("carpeta")
        .flatten()
        .map(|e| e.path())
        .find(|r| {
            r.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("ready-"))
        })
        .expect("lo preparado");
    let conducta = "Contents/Resources/conducta";
    let suya = preparada.join("unpacked/Prueba.app");
    let numero = || {
        let ejecutable = fs::metadata(suya.join("Contents/MacOS/prueba")).expect("ejecutable");
        std::os::unix::fs::MetadataExt::ino(&ejecutable).to_string()
    };
    let antes = numero();
    fs::write(suya.join(conducta), "otra-cosa").expect("cambiada");
    let firma = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&suya)
        .output()
        .expect("codesign");
    assert!(firma.status.success(), "{firma:?}");
    // El apunte de lo preparado está al lado: quien cambia lo uno cambia lo otro.
    let apunte = b.dato("actualizaciones/staged-bundle.json");
    let dice = fs::read_to_string(&apunte).expect("apunte");
    assert!(dice.contains(&antes), "{dice}");
    fs::write(&apunte, dice.replace(&antes, &numero())).expect("apunte");
    let mut otra_vez = b.abrir();
    b.esperar("otra vez lista", || {
        b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
    });
    b.pedir("cerrar");
    b.acaba(&mut otra_vez);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let puesta = fs::read_to_string(b.app().join(conducta)).expect("conducta");
    assert_eq!(puesta, "bien");
}

/// Prepara la 0.2.0, pide ponerla y acaba con quien la iba a poner: la app queda cerrada y sin cambiar.
fn cerrada_y_sin_poner(nombre: &str, pedido: &str) -> Banco {
    let b = Banco::nuevo(nombre);
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("mata-a-quien-la-pone"), "").expect("aviso");
    b.pedir(pedido);
    b.acaba(&mut vieja);
    b.espera("nadie la pone");
    b.esperar("nadie la toca", || b.procesos().is_empty());
    assert_eq!(b.version(), "0.1.0");
    b
}

/// La app se cerró para cambiarse y quien la cambiaba no llegó a hacerlo. No se queda en nada: al abrirla se pone, sin bajarla
/// otra vez ni esperar a que nadie la use.
#[test]
fn si_se_cerro_y_nadie_la_puso_se_pone_al_abrirla() {
    std::thread::scope(|s| {
        for (nombre, pedido) in [
            ("sin-poner", "nadie-mira"),
            ("sin-poner-al-salir", "cerrar"),
        ] {
            s.spawn(move || {
                let b = cerrada_y_sin_poner(nombre, pedido);
                let bajadas = || {
                    let pedidos = b.aparte.pedidos.lock().expect("pedidos");
                    pedidos.iter().filter(|p| p.contains("/paquetes/")).count()
                };
                let antes = bajadas();
                let mut otra = b.abrir();
                b.acaba(&mut otra);
                // Con ventana: la ha abierto la persona.
                b.espera("abre 0.2.0 vuelta=no novedades=true sin_ventana=false");
                b.asentada("0.2.0");
                assert_eq!(bajadas(), antes, "la ha vuelto a bajar");
                assert_eq!(
                    b.diario().matches("abre 0.1.0").count(),
                    1,
                    "{}",
                    b.diario()
                );
                b.cerrar();
            });
        }
    });
}

/// Se retoma una vez. Si tampoco sale, la app se abre: nunca puede quedarse cerrada.
#[test]
fn lo_que_no_se_puso_se_retoma_una_vez_y_solo_si_es_de_undaload() {
    std::thread::scope(|s| {
        s.spawn(|| {
            let b = cerrada_y_sin_poner("retomada", "cerrar");
            let registro = b.dato("actualizaciones/arranque.json");
            let dice = fs::read_to_string(&registro).expect("registro");
            assert!(dice.contains("\"retomada\": false"), "{dice}");
            fs::write(
                &registro,
                dice.replace("\"retomada\": false", "\"retomada\": true"),
            )
            .expect("registro");
            let mut otra = b.abrir();
            b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 2);
            b.esperar("otra vez lista", || {
                b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
            });
            b.pedir("cerrar");
            b.acaba(&mut otra);
            b.esperar("el cambio", || b.version() == "0.2.0");
        });
        s.spawn(|| {
            let b = cerrada_y_sin_poner("retomada-ajena", "cerrar");
            let preparada = fs::read_dir(b.dato("actualizaciones"))
                .expect("carpeta")
                .flatten()
                .map(|e| e.path().join("unpacked/Prueba.app"))
                .find(|r| r.exists())
                .expect("lo preparado");
            fs::write(preparada.join("Contents/Resources/conducta"), "otra-cosa")
                .expect("cambiada");
            let firma = Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&preparada)
                .output()
                .expect("codesign");
            assert!(firma.status.success(), "{firma:?}");
            let mut otra = b.abrir();
            b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 2);
            assert_eq!(b.version(), "0.1.0", "ha puesto lo de otro");
            b.cerrar();
            b.acaba(&mut otra);
        });
    });
}

const MANIFIESTO: &str = "/undaload.json";
const PORTAL: &[u8] = b"<html><title>Wi-Fi del hotel</title><form>Habitacion</form></html>";

/// La wifi de un hotel contesta su página a todo, con un 200. No es una versión falsa ni quiere decir que no haya otra, y
/// en cuanto se entra sigue sola.
#[test]
fn la_pagina_de_una_wifi_no_es_una_version_y_luego_sigue_sola() {
    let mut b = Banco::nuevo("portal");
    b.reintento = 1;
    let paquete = b.publicar("0.2.0", "bien");
    for ruta in [MANIFIESTO, &paquete] {
        b.contestar(
            ruta,
            "200 OK",
            "Content-Type: text/html; charset=utf-8\r\n",
            PORTAL,
        );
    }
    let mut vieja = b.abrir();
    b.espera("Fallo(NoContesta)");
    // Ya deja ver qué hay, pero al bajarlo vuelve a salir la página.
    b.contestar_bien(MANIFIESTO);
    b.esperar("se pide el paquete", || !b.pedidos(&paquete).is_empty());
    std::thread::sleep(Duration::from_millis(500));
    let dice = b.diario();
    for mal in ["AlDia", "NoEsDeFiar", "Lista", "Descartada"] {
        assert!(!dice.contains(mal), "{mal}: {dice}");
    }
    b.contestar_bien(&paquete);
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Con el sitio caído, retirado o pidiendo calma no se insiste, no se dice que está al día y luego se sigue.
#[test]
fn si_su_sitio_no_contesta_bien_se_dice_y_se_espera() {
    let casos = [
        ("retirada", "404 Not Found", "", 3600),
        (
            "limite",
            "403 Forbidden",
            "X-RateLimit-Remaining: 0\r\n",
            3600,
        ),
        // Aunque a la app le toque antes, manda lo que pide el servidor.
        ("calma", "429 Too Many Requests", "Retry-After: 120\r\n", 1),
    ];
    std::thread::scope(|s| {
        for (nombre, estado, cabeceras, reintento) in casos {
            s.spawn(move || {
                let mut b = Banco::nuevo(nombre);
                b.reintento = reintento;
                b.publicar("0.2.0", "bien");
                b.contestar(MANIFIESTO, estado, cabeceras, br#"{"message":"no"}"#);
                let mut app = b.abrir();
                b.espera("Fallo(NoContesta)");
                std::thread::sleep(Duration::from_secs(3));
                assert_eq!(b.pedidos(MANIFIESTO).len(), 1, "{nombre}: insiste");
                assert!(!b.diario().contains("AlDia"), "{nombre}: {}", b.diario());
                assert_eq!(b.version(), "0.1.0");
                b.contestar_bien(MANIFIESTO);
                b.pedir("buscar");
                b.espera(r#"Lista("0.2.0")"#);
                b.pedir("cerrar");
                b.acaba(&mut app);
            });
        }
    });
}

/// Anunciada y sin su paquete: se ha retirado a medias.
#[test]
fn si_falta_el_paquete_sigue_la_de_ahora_y_no_queda_nada() {
    let b = Banco::nuevo("sin-paquete");
    let paquete = b.publicar("0.2.0", "bien");
    b.contestar(&paquete, "404 Not Found", "", b"");
    let mut app = b.abrir();
    b.espera("Fallo(NoContesta)");
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert_eq!(b.version(), "0.1.0");
    assert_eq!(b.a_medias(), Vec::<String>::new());
}

/// Si nada ha cambiado, el servidor contesta 304 y no manda nada. No es un fallo. De paso: no se le dice qué versión
/// lleva ni quién es.
#[test]
fn preguntar_otra_vez_sin_cambios_no_es_un_fallo() {
    let b = Banco::nuevo("sin-cambios");
    let paquete = b.publicar("0.1.0", "bien");
    let manifiesto = b.archivos.lock().expect("archivos")[MANIFIESTO].0.clone();
    b.contestar(MANIFIESTO, "200 OK", "ETag: \"uno\"\r\n", &manifiesto);
    b.contestar(
        &format!("304 {MANIFIESTO}"),
        "304 Not Modified",
        "ETag: \"uno\"\r\n",
        b"",
    );
    let mut app = b.abrir();
    b.espera("estado AlDia");
    b.pedir("buscar");
    b.esperar("la segunda", || b.pedidos(MANIFIESTO).len() == 2);
    std::thread::sleep(Duration::from_millis(500));
    b.pedir("cerrar");
    b.acaba(&mut app);
    let pedidos = b.pedidos(MANIFIESTO);
    assert!(!pedidos[0].contains("if-none-match"), "{}", pedidos[0]);
    assert!(
        pedidos[1].contains("if-none-match: \"uno\""),
        "{}",
        pedidos[1]
    );
    for pedido in &pedidos {
        for sobra in ["0.1.0", "authorization", "cookie"] {
            assert!(!pedido.contains(sobra), "{sobra}: {pedido}");
        }
    }
    let dice = b.diario();
    assert!(!dice.contains("Fallo"), "{dice}");
    assert!(dice.trim_end().ends_with("estado AlDia"), "{dice}");
    assert!(b.pedidos(&paquete).is_empty());
}

/// Las publicaciones mandan a otro servidor a por el paquete. Vale lo firmado, venga de donde venga, y a ese otro no se le
/// cuenta qué versión hay aquí.
#[test]
fn el_paquete_puede_venir_de_otro_sitio_si_es_el_firmado() {
    let b = Banco::nuevo("salto");
    let ruta = b.publicar("0.2.0", "bien");
    let bueno = fs::read(b.raiz.join("0.2.0.tar.zst")).expect("paquete");
    let (archivos, aparte) = (Archivos::default(), Aparte::default());
    let otro = servir(archivos.clone(), aparte.clone());
    let poner = |datos: Vec<u8>| {
        let hasta = datos.len();
        let mut archivos = archivos.lock().expect("archivos");
        archivos.insert("/almacen/0.2.0".to_owned(), (datos, hasta));
    };
    let salto = format!("Location: {otro}/almacen/0.2.0\r\n");
    b.contestar(&ruta, "302 Found", &salto, b"");
    let mut cambiado = bueno.clone();
    let medio = cambiado.len() / 2;
    cambiado[medio] ^= 1;
    poner(cambiado);
    let mut vieja = b.abrir();
    b.espera("Fallo(NoEsDeFiar)");
    assert!(!b.diario().contains("Lista"), "{}", b.diario());
    poner(bueno);
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let pedidos = aparte.pedidos.lock().expect("pedidos");
    assert_eq!(pedidos.len(), 2, "{pedidos:?}");
    for pedido in pedidos.iter() {
        for sobra in ["0.1.0", "authorization", "cookie"] {
            assert!(!pedido.contains(sobra), "{sobra}: {pedido}");
        }
    }
}

/// Lo firma quien debe, y por dentro no es lo que dice: otra versión, o una app sin su programa.
#[test]
fn un_paquete_que_no_es_lo_que_dice_no_se_instala() {
    std::thread::scope(|s| {
        for caso in ["otra-version", "sin-programa"] {
            s.spawn(move || {
                let b = Banco::nuevo(caso);
                let paquete = if caso == "otra-version" {
                    b.empaquetar("0.1.0", "bien", |_| {})
                } else {
                    b.empaquetar("0.2.0", "bien", |app| {
                        fs::remove_file(app.join("Contents/MacOS/prueba")).expect("programa");
                    })
                };
                b.anunciar(&b.clave, "0.2.0", &paquete);
                let mut app = b.abrir();
                b.espera("Fallo(NoEsDeFiar)");
                assert!(!b.diario().contains("Lista"), "{caso}: {}", b.diario());
                b.pedir("cerrar");
                b.acaba(&mut app);
                assert_eq!(b.version(), "0.1.0", "{caso}");
                assert_eq!(b.a_medias(), Vec::<String>::new(), "{caso}");
            });
        }
    });
}

/// `datos` metido en un `zstd` sin comprimir: `pack_dir` no deja hacer un paquete con trampa.
fn envolver(datos: &[u8]) -> Vec<u8> {
    const BLOQUE: usize = 128 << 10;
    // La marca, sin tamaño ni suma, y una ventana de 128 KB.
    let mut todo = vec![0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x38];
    let mut bloques = datos.chunks(BLOQUE).peekable();
    while let Some(bloque) = bloques.next() {
        let ultimo = u32::from(bloques.peek().is_none());
        let cabecera = (u32::try_from(bloque.len()).expect("cabe") << 3) | ultimo;
        todo.extend_from_slice(&cabecera.to_le_bytes()[..3]);
        todo.extend_from_slice(bloque);
    }
    todo
}

/// Un enlace que sale del paquete y, detrás, un archivo que caería al otro lado.
#[test]
fn un_paquete_con_un_enlace_que_sale_no_escribe_fuera() {
    let b = Banco::nuevo("enlace");
    let ajena = b.raiz.join("ajena");
    fs::create_dir_all(&ajena).expect("carpeta");
    let (uno, dos) = (b.raiz.join("obra/uno"), b.raiz.join("obra/dos"));
    let dentro = "Prueba.app/Contents/Resources/fuera";
    fabricar(&uno.join("Prueba.app"), "0.2.0", "bien");
    // Desde donde se extrae: recursos, contenido, app, extraído, preparado, actualizaciones y datos.
    let sale = Path::new("../../../../../../../ajena");
    std::os::unix::fs::symlink(sale, uno.join(dentro)).expect("enlace");
    fs::create_dir_all(dos.join(dentro)).expect("carpeta");
    fs::write(dos.join(dentro).join("cae"), "x").expect("archivo");
    let tar = b.raiz.join("trampa.tar");
    let hacer = |como: &str, de: &Path, que: &str| {
        let hecho = Command::new("/usr/bin/tar")
            .args([
                "--format",
                "ustar",
                "--no-mac-metadata",
                "--no-xattrs",
                como,
            ])
            .arg(&tar)
            .arg("-C")
            .args([de, Path::new(que)])
            .output()
            .expect("tar");
        assert!(hecho.status.success(), "{hecho:?}");
    };
    hacer("-cf", &uno, "Prueba.app");
    hacer("-rf", &dos, &format!("{dentro}/cae"));
    b.anunciar(&b.clave, "0.2.0", &envolver(&fs::read(&tar).expect("tar")));
    let mut app = b.abrir();
    b.espera("estado Fallo(");
    assert!(!b.diario().contains("Lista"), "{}", b.diario());
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert_eq!(fs::read_dir(&ajena).expect("carpeta").count(), 0);
    assert_eq!(b.version(), "0.1.0");
    assert_eq!(b.a_medias(), Vec::<String>::new());
}

/// Donde no se puede cambiar se sabe antes de bajar nada, y no se toca.
#[test]
fn donde_no_se_puede_cambiar_ni_se_baja_ni_se_toca() {
    std::thread::scope(|s| {
        for (caso, motivo) in [("cerrada", "SinPermiso"), ("escondida", "SinColocar")] {
            s.spawn(move || {
                let b = Banco::nuevo(caso);
                let paquete = b.publicar("0.2.0", "bien");
                let app = if caso == "cerrada" {
                    b.app()
                } else {
                    b.raiz.join("AppTranslocation/X/d/Prueba.app")
                };
                let carpeta = app.parent().expect("carpeta").to_owned();
                if caso == "cerrada" {
                    permisos(&carpeta, 0o555);
                } else {
                    fabricar(&app, "0.1.0", "bien");
                }
                let mut abierta = b.abrir_en(&app);
                b.espera(&format!("NoPuede(Some(\"0.2.0\"), {motivo})"));
                b.pedir("cerrar");
                b.acaba(&mut abierta);
                assert!(b.pedidos(&paquete).is_empty(), "{caso}: se baja en balde");
                assert_eq!(version_de(&app), "0.1.0", "{caso}");
                assert_eq!(fs::read_dir(&carpeta).expect("carpeta").count(), 1);
            });
        }
    });
}

/// Falla justo al cambiar una por otra: sigue la de antes, entera, y cuando se puede se instala sin pedir nada.
#[test]
fn si_falla_el_cambio_sigue_la_de_antes_y_luego_se_instala() {
    let b = Banco::nuevo("cambio");
    b.publicar("0.2.0", "bien");
    let bloquear = |como: &str| {
        let hecho = Command::new("/usr/bin/chflags")
            .arg(como)
            .arg(b.app())
            .status();
        assert!(hecho.expect("chflags").success());
    };
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    bloquear("uchg");
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("nadie la toca", || b.procesos().is_empty());
    assert_eq!(
        (b.version().as_str(), b.base().as_str()),
        ("0.1.0", "de la 0.1.0")
    );
    let mut otra_vez = b.abrir();
    b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 2);
    b.pedir("cerrar");
    b.acaba(&mut otra_vez);
    b.esperar("nadie la toca", || b.procesos().is_empty());
    bloquear("nouchg");
    let mut ya = b.abrir();
    b.esperar("otra vez lista", || {
        b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
    });
    b.pedir("cerrar");
    b.acaba(&mut ya);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// La persona dice que no se cierre: sigue abierta, y después se puede sin volver a abrirla.
#[test]
fn si_no_dejan_cerrar_sigue_abierta_y_luego_se_puede() {
    let b = Banco::nuevo("no-cierres");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("no-cierres"), "").expect("no");
    b.pedir("instalar");
    std::thread::sleep(Duration::from_secs(1));
    assert!(vieja.try_wait().expect("proceso").is_none(), "se cierra");
    assert_eq!(b.version(), "0.1.0");
    fs::remove_file(b.dato("no-cierres")).expect("sí");
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.espera("abre 0.2.0");
    b.cerrar();
}

/// Se prepara en una carpeta que solo ve quien la pone al día. Puesta, la tiene que poder abrir cualquier cuenta del Mac.
#[test]
fn la_puede_abrir_otra_cuenta_del_mac() {
    fn repasar(ruta: &Path) {
        let datos = fs::symlink_metadata(ruta).expect("datos");
        let modo = std::os::unix::fs::PermissionsExt::mode(&datos.permissions()) & 0o777;
        let hace_falta = if datos.is_dir() || ruta.ends_with("MacOS/prueba") {
            0o555
        } else {
            0o444
        };
        assert_eq!(modo & hace_falta, hace_falta, "{} {modo:o}", ruta.display());
        assert_eq!(modo & 0o022, 0, "{} {modo:o}", ruta.display());
        if datos.is_dir() {
            for dentro in fs::read_dir(ruta).expect("carpeta").flatten() {
                repasar(&dentro.path());
            }
        }
    }
    let b = Banco::nuevo("otra-cuenta");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    repasar(&b.app());
}

/// macOS no la abriría, y el ensayo no lo nota porque lanza su programa. Tampoco se baja entera cada vez que se abre la
/// app; pedirlo le da otra oportunidad.
#[test]
fn la_que_no_va_en_este_mac_se_baja_una_vez() {
    std::thread::scope(|s| {
        for (caso, conducta, dice) in [
            ("otro-macos", "bien", r#"PideMacos("0.2.0", "99.0")"#),
            (
                "no-puede",
                "no-pasa-el-ensayo",
                r#"estado Descartada("0.2.0")"#,
            ),
        ] {
            s.spawn(move || {
                let b = Banco::nuevo(caso);
                let paquete = b.empaquetar("0.2.0", conducta, |app| {
                    if caso == "otro-macos" {
                        let ficha = app.join("Contents/Info.plist");
                        let suya = fs::read_to_string(&ficha).expect("ficha");
                        let pide = "<dict>\n<key>LSMinimumSystemVersion</key><string>99.0</string>";
                        fs::write(&ficha, suya.replacen("<dict>", pide, 1)).expect("ficha");
                        firmar(app);
                    }
                });
                let ruta = b.anunciar(&b.clave, "0.2.0", &paquete);
                for vez in 1..=2 {
                    let mut app = b.abrir();
                    b.esperar(dice, || b.diario().matches(dice).count() == vez);
                    if vez == 2 {
                        assert_eq!(b.pedidos(&ruta).len(), 1, "{caso}: se baja otra vez");
                        b.pedir("buscar");
                        b.esperar("otra oportunidad", || b.pedidos(&ruta).len() == 2);
                    }
                    b.pedir("cerrar");
                    b.acaba(&mut app);
                    assert_eq!(b.version(), "0.1.0", "{caso}");
                }
                // La siguiente sí.
                b.publicar("0.2.1", "bien");
                let mut app = b.abrir();
                b.espera(r#"Lista("0.2.1")"#);
                b.pedir("cerrar");
                b.acaba(&mut app);
                b.esperar("el cambio", || b.version() == "0.2.1");
            });
        }
    });
}

/// Se llena el disco al ensayarla: la versión no tiene la culpa, y cuando hay sitio sigue sola.
#[test]
fn si_no_cabe_el_ensayo_no_se_descarta_y_sigue_al_haber_sitio() {
    let mut b = Banco::nuevo("ensayo-sin-sitio");
    b.reintento = 1;
    b.publicar("0.2.0", "bien");
    fs::write(b.dato("sin-sitio"), "").expect("lleno");
    let mut vieja = b.abrir();
    b.espera("Fallo(SinSitio)");
    fs::remove_file(b.dato("sin-sitio")).expect("sitio");
    b.espera(r#"Lista("0.2.0")"#);
    assert!(!b.diario().contains("Descartada"), "{}", b.diario());
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Crea un disco de `megas` y lo pone en `donde`, sin que se vea en el Finder.
fn poner_disco(donde: &Path, formato: &str, megas: u32) {
    let imagen = donde.with_extension("dmg");
    let hdiutil = |argumentos: &[&str], rutas: &[&Path]| {
        let hecho = Command::new("/usr/bin/hdiutil")
            .args(argumentos)
            .args(rutas)
            .output()
            .expect("hdiutil");
        assert!(hecho.status.success(), "{hecho:?}");
    };
    let tamano = format!("{megas}m");
    hdiutil(
        &[
            "create", "-quiet", "-fs", formato, "-volname", "prueba", "-size", &tamano,
        ],
        &[&imagen],
    );
    hdiutil(
        &[
            "attach",
            "-quiet",
            "-nobrowse",
            "-owners",
            "on",
            "-mountpoint",
        ],
        &[donde, &imagen],
    );
}

/// La app en un disco y los datos en otro: el cambio tiene que seguir siendo de un solo paso, y la vuelta.
#[test]
#[ignore = "monta un disco"]
fn en_otro_disco_tambien_se_instala_y_vuelve() {
    let b = Banco::con("otro-disco", |raiz| {
        poner_disco(&raiz.join("apps"), "APFS", 120)
    });
    b.publicar("0.2.0", "muere-despues");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let _ = b.abrir().wait();
    b.espera("abre 0.1.0 vuelta=0.2.0");
    assert_eq!(b.version(), "0.1.0");
    b.cerrar();
}

#[test]
#[ignore = "monta un disco"]
fn sin_sitio_lo_dice_y_no_toca_nada() {
    let b = Banco::con("sin-sitio", |raiz| {
        poner_disco(&raiz.join("apps"), "APFS", 24)
    });
    b.publicar("0.2.0", "bien");
    // La nueva se prepara en el disco de la app, para que el cambio sea de un solo paso.
    let relleno = |i: usize| b.raiz.join(format!("apps/relleno-{i}"));
    let trozo = vec![7; 256 << 10];
    let caben = (0..).find(|i| fs::write(relleno(*i), &trozo).is_err());
    let caben = caben.expect("se llena");
    for i in caben - 4..=caben {
        fs::remove_file(relleno(i)).expect("relleno");
    }
    let mut vieja = b.abrir();
    b.espera("Fallo(SinSitio)");
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    assert_eq!(
        (b.version().as_str(), b.base().as_str()),
        ("0.1.0", "de la 0.1.0")
    );
    assert_eq!(b.a_medias(), Vec::<String>::new());
}

/// Abierta desde la imagen en la que se descargó, que es de solo lectura.
#[test]
#[ignore = "monta un disco"]
fn desde_una_imagen_de_disco_dice_que_hay_que_colocarla() {
    let b = Banco::nuevo("imagen");
    let (montada, imagen) = (b.raiz.join("montada"), b.raiz.join("Prueba.dmg"));
    let hdiutil = |orden: &mut Command| assert!(orden.output().expect("hdiutil").status.success());
    hdiutil(
        Command::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .args([&b.raiz.join("apps"), &imagen]),
    );
    hdiutil(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint"])
            .args([&montada, &imagen]),
    );
    b.publicar("0.2.0", "bien");
    let mut app = b.abrir_en(&montada.join("Prueba.app"));
    b.espera("NoPuede(Some(\"0.2.0\"), EnImagen)");
    b.pedir("cerrar");
    b.acaba(&mut app);
    hdiutil(
        Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet"])
            .arg(&montada),
    );
}

/// Entre que se comprueba y se instala, alguien cambia lo preparado: una pieza de dentro, o la app entera por otra bien
/// firmada que no es de Undaload. No se instala, no se queda nadie sin app y la siguiente vez va.
#[test]
fn si_cambian_lo_preparado_no_se_instala() {
    let casos = [
        ("pieza", "cerrar"),
        ("pieza", "instalar"),
        ("entera", "cerrar"),
        ("entera", "instalar"),
    ];
    std::thread::scope(|s| {
        for (caso, como) in casos {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("tocada-{caso}-{como}"));
                b.publicar("0.2.0", "bien");
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                let testigo = b.raiz.join("obra/de-otro/Prueba.app");
                let preparada = b.preparada();
                if caso == "pieza" {
                    fs::write(preparada.join("Contents/Resources/conducta"), "otra").expect("toca");
                } else {
                    fabricar(&testigo, "0.2.0", "de otro");
                    firmar_con(&testigo, &certificados().de_otro);
                    fs::remove_dir_all(&preparada).expect("fuera");
                    std::os::unix::fs::symlink(&testigo, &preparada).expect("enlace");
                }
                b.pedir(como);
                if (caso, como) == ("entera", "instalar") {
                    // Se nota antes de cerrar nada.
                    b.espera("Fallo(");
                    assert!(vieja.try_wait().expect("proceso").is_none());
                    b.pedir("buscar");
                    b.esperar("otra vez lista", || {
                        b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
                    });
                } else {
                    b.acaba(&mut vieja);
                    b.esperar("nadie la cambia", || b.quien_cambia().is_none());
                    assert_eq!(b.version(), "0.1.0");
                    if como == "cerrar" {
                        vieja = b.abrir();
                    }
                    b.esperar("otra vez lista", || {
                        b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
                    });
                }
                assert_eq!((b.version().as_str(), b.a_la_vista().len()), ("0.1.0", 1));
                b.cerrar();
                b.acaba(&mut vieja);
                b.esperar("el cambio", || b.version() == "0.2.0");
                assert!(bien_firmada(&b.app()));
                if caso == "entera" {
                    let suya = fs::read_to_string(testigo.join("Contents/Resources/conducta"));
                    assert_eq!(suya.expect("testigo"), "de otro");
                }
            });
        }
    });
}

/// Para cambiar de clave sale antes una versión que confía en las dos. Quien se la salta no se fía de la nueva y se queda
/// como estaba.
#[test]
fn con_una_version_puente_se_cambia_de_clave() {
    let nueva = generate_keypair().expect("clave");
    let con = |b: &Banco, version: &str, claves: &[&Ed25519Keypair]| {
        let claves: Vec<_> = claves.iter().map(|c| c.public_key_hex()).collect();
        b.empaquetar(version, "bien", |app| {
            let texto = claves.join("\n");
            fs::write(app.join("Contents/Resources/claves"), texto).expect("claves");
            firmar(app);
        })
    };
    let b = Banco::nuevo("puente");
    b.anunciar(&b.clave, "0.2.0", &con(&b, "0.2.0", &[&b.clave, &nueva]));
    let ultima = con(&b, "0.3.0", &[&nueva]);
    for version in ["0.2.0", "0.3.0"] {
        let mut app = b.abrir();
        b.espera(&format!(r#"Lista("{version}")"#));
        b.pedir("cerrar");
        b.acaba(&mut app);
        b.esperar("el cambio", || b.version() == version);
        b.anunciar(&nueva, "0.3.0", &ultima);
    }
    let sin_puente = Banco::nuevo("sin-puente");
    sin_puente.anunciar(&nueva, "0.3.0", &con(&sin_puente, "0.3.0", &[&nueva]));
    let mut app = sin_puente.abrir();
    sin_puente.espera("Fallo(NoEsDeFiar)");
    sin_puente.pedir("cerrar");
    sin_puente.acaba(&mut app);
    assert_eq!(sin_puente.version(), "0.1.0");
}

/// Con dos copias en el Mac se pone al día la que está abierta, en su sitio, y la otra ni se toca.
#[test]
fn con_dos_copias_solo_cambia_la_que_se_ha_abierto() {
    let b = Banco::nuevo("dos-copias");
    let otra = b.raiz.join("apps/otra carpeta/Prueba.app");
    fabricar(&otra, "0.1.0", "bien");
    b.publicar("0.2.0", "bien");
    let mut app = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut app);
    b.esperar("el cambio", || b.version() == "0.2.0");
    assert_eq!(version_de(&otra), "0.1.0");
    assert!(bien_firmada(&otra));
    assert_eq!(b.a_la_vista(), [b.app()], "ni una tercera");
}

/// La carpeta con tilde, escrita de las dos maneras: junta, como la escribe una persona, y aparte, como la da a veces el
/// Finder.
#[test]
fn con_tildes_en_la_ruta_tambien_se_pone_al_dia() {
    std::thread::scope(|s| {
        for (caso, carpeta) in [("junta", "pr\u{fa}eba"), ("aparte", "pru\u{301}eba")] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("tildes-{caso}-{carpeta}"));
                b.publicar("0.2.0", "bien");
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                assert_eq!(b.version(), "0.1.0", "antes de tiempo");
                b.pedir("instalar");
                b.acaba(&mut vieja);
                b.espera("abre 0.2.0");
                b.asentada("0.2.0");
                b.cerrar();
            });
        }
    });
}

/// Quien cambia la app se muere en cualquier momento: sigue habiendo una entera, y lo demás se arregla al abrirla.
#[test]
fn un_corte_en_mitad_del_cambio_no_deja_sin_app() {
    cortar_en_cada_momento("corte-cambio", |_| {});
}

fn cortar_en_cada_momento(nombre: &str, preparar: fn(&Path)) {
    let cortar = |espera: u64| {
        let b = Banco::con(&format!("{nombre}-{espera}"), preparar);
        b.publicar("0.2.0", "bien");
        let mut vieja = b.abrir();
        b.espera(r#"Lista("0.2.0")"#);
        // Quien hace el cambio espera a que se cierre del todo: así se sabe desde cuándo se cuenta.
        fs::write(b.dato("no-acabes"), "").expect("espera");
        b.pedir("cerrar");
        b.esperar("empieza el cambio", || b.quien_cambia().is_some());
        let pid = b.quien_cambia().expect("espera a que se cierre");
        fs::remove_file(b.dato("no-acabes")).expect("sigue");
        std::thread::sleep(Duration::from_millis(espera));
        let a_tiempo = matar(&pid);
        b.acaba(&mut vieja);
        b.esperar("nadie la cambia", || b.quien_cambia().is_none());
        let sigue_la_de_antes = b.version() != "0.2.0";
        // El Mac se apagó ahí: al volver, el número apuntado es de otro programa, que no se va.
        let mut otro = Command::new("/bin/sleep")
            .arg("600")
            .spawn()
            .expect("sleep");
        fs::write(b.dato("mira-si-se-pone"), "").expect("mira");
        // Una versión de antes no apuntaba cuándo empezó.
        b.con_el_numero_de(otro.id(), (espera % 20 != 0).then_some(1));
        b.se_arregla_sola();
        assert!(
            !b.diario().contains("se está poniendo otra"),
            "{}",
            b.diario()
        );
        otro.kill().expect("matar");
        otro.wait().expect("fin");
        a_tiempo && sigue_la_de_antes
    };
    let antes = std::thread::scope(|s| {
        let cortes = [0, 10, 20, 35, 60, 120].map(|espera| s.spawn(move || cortar(espera)));
        cortes.map(|c| c.join().expect("corte"))
    });
    println!("cortados antes del cambio: {antes:?}");
    assert!(
        antes.contains(&true),
        "ninguno ha llegado antes del cambio: {antes:?}"
    );
}

/// Dice si aún estaba.
fn matar(pid: &str) -> bool {
    let hecho = Command::new("/bin/kill").args(["-KILL", pid]).output();
    hecho.expect("kill").status.success()
}

/// El instante exacto del corte en un disco que no cambia de un paso: la de antes, apartada, y la nueva, sin poner. Se abre
/// lo que hay en la carpeta y acaba en su sitio, con sus datos.
#[test]
fn la_que_un_corte_dejo_apartada_vuelve_sola_a_su_sitio() {
    let b = Banco::nuevo("apartada");
    let aparte = b.raiz.join("apps/Prueba 0.1.0.app");
    let registro = b.dato("actualizaciones/arranque.json");
    fs::rename(b.app(), &aparte).expect("apartada");
    let apuntado = format!(
        r#"{{"confirmada":"0.1.0","novedades":"0.1.0","mudanza":{{"sitio":{:?},"aparte":{aparte:?}}}}}"#,
        b.app()
    );
    fs::write(&registro, apuntado).expect("registro");
    b.publicar("0.2.0", "bien");
    let mut apartada = b.abrir_en(&aparte);
    b.acaba(&mut apartada);
    b.espera("abre 0.1.0");
    assert_eq!(b.a_la_vista(), [b.app()]);
    assert_eq!(b.base(), "de la 0.1.0");
    b.espera(r#"Lista("0.2.0")"#);
    b.cerrar();
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Y si se muere ella, descargando o ensayando la nueva, tampoco pasa nada.
#[test]
fn un_corte_al_prepararla_no_estropea_la_que_hay() {
    std::thread::scope(|s| {
        for (caso, conducta, hasta) in [
            ("bajando", "bien", "Bajando("),
            ("ensayando", "tarda-en-ensayar", "Ensayando("),
        ] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("corte-{caso}"));
                b.publicar("0.2.0", conducta);
                let mut vieja = b.abrir();
                b.espera(hasta);
                vieja.kill().expect("matar");
                vieja.wait().expect("fin");
                assert_eq!(b.version(), "0.1.0");
                b.se_arregla_sola();
            });
        }
    });
}

/// La firma de fuera cuadra y la de una pieza de dentro no: no llega ni a prepararse.
#[test]
fn una_pieza_de_dentro_estropeada_no_pasa() {
    let b = Banco::nuevo("pieza-rota");
    let paquete = b.empaquetar("0.2.0", "bien", |app| {
        let ayudante = app.join("Contents/MacOS/ayudante");
        fs::copy(app.join("Contents/MacOS/prueba"), &ayudante).expect("ayudante");
        firmar(&ayudante);
        firmar(app);
        assert!(bien_firmada(app));
        let mut dentro = fs::read(&ayudante).expect("ayudante");
        let medio = dentro.len() / 2;
        dentro[medio] ^= 1;
        fs::write(&ayudante, dentro).expect("ayudante");
    });
    b.anunciar(&b.clave, "0.2.0", &paquete);
    let mut vieja = b.abrir();
    b.espera("Fallo(NoEsDeFiar)");
    assert!(!b.diario().contains("Lista"), "{}", b.diario());
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    assert_eq!(b.version(), "0.1.0");
}

/// La carpeta de trabajo llena de registros viejos y un servidor que no sabe seguir por donde iba: se descarga entera, una
/// vez, y nada de lo anterior se suma.
#[test]
fn con_la_carpeta_llena_de_registros_se_descarga_una_vez() {
    let b = Banco::nuevo("registros");
    for n in 0..120 {
        let viejo = b.dato(&format!("actualizaciones/apply.log.{n}"));
        fs::write(viejo, vec![b'x'; 4096]).expect("registro");
    }
    let ruta = b.publicar("0.2.0", "bien");
    let bueno = fs::read(b.raiz.join("0.2.0.tar.zst")).expect("paquete");
    b.poner(&ruta, bueno.clone(), 0.5);
    let mut vieja = b.abrir();
    b.espera("Fallo(SinRed)");
    b.poner(&ruta, bueno, 1.0);
    b.pedir("buscar");
    b.espera(r#"Lista("0.2.0")"#);
    let pedidos = b.pedidos(&ruta);
    assert_eq!(pedidos.len(), 2, "la cortada y la entera");
    assert!(
        !pedidos.iter().any(|p| p.contains("\nrange:")),
        "{pedidos:?}"
    );
    assert_eq!(b.a_medias().len(), 1, "{:?}", b.a_medias());
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Quien contesta no deja nunca de mandar, o dice que manda gigas: se corta pronto y no se llena nada.
#[test]
fn una_respuesta_sin_fin_se_corta() {
    const TOPE_MANDADO: u64 = 32 * 1024 * 1024;
    std::thread::scope(|s| {
        for caso in ["manifiesto", "paquete"] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("sin-fin-{caso}"));
                let ruta = b.publicar("0.2.0", "bien");
                let (cual, cuerpo) = if caso == "manifiesto" {
                    (MANIFIESTO.to_owned(), b"{".to_vec())
                } else {
                    let bueno = fs::read(b.raiz.join("0.2.0.tar.zst")).expect("paquete");
                    (ruta, bueno)
                };
                let mut cruda = b"HTTP/1.1 200 OK\r\nContent-Length: 2147483648\r\n\r\n".to_vec();
                cruda.extend_from_slice(&cuerpo);
                b.aparte
                    .crudas
                    .lock()
                    .expect("crudas")
                    .insert(cual.clone(), cruda);
                *b.aparte.sin_fin.lock().expect("sin fin") = Some(cual.clone());
                let mut vieja = b.abrir();
                b.espera("Fallo(");
                let mandado = b.aparte.mandado.load(Ordering::Relaxed);
                assert!(mandado < TOPE_MANDADO, "{mandado}");
                assert!(!b.diario().contains("Lista"), "{}", b.diario());
                assert!(b.a_medias().is_empty(), "{:?}", b.a_medias());
                *b.aparte.sin_fin.lock().expect("sin fin") = None;
                b.contestar_bien(&cual);
                b.pedir("buscar");
                b.espera(r#"Lista("0.2.0")"#);
                b.pedir("cerrar");
                b.acaba(&mut vieja);
                b.esperar("el cambio", || b.version() == "0.2.0");
            });
        }
    });
}

/// Quien la cierra y la abre enseguida, mientras se cambia: acabe antes quien acabe, la que queda abierta es la que hay en
/// su sitio, y nadie abre otra al cerrarla.
#[test]
fn abrirla_mientras_se_cambia_no_mezcla_versiones() {
    std::thread::scope(|s| {
        for (n, espera) in [0, 60, 120, 250, 500].into_iter().enumerate() {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("reabierta-{n}"));
                b.publicar("0.2.0", "bien");
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                b.pedir("cerrar");
                b.esperar("se está cerrando", || {
                    fs::read_to_string(b.dato("en-uso/quien")).is_ok_and(|q| q.contains("cerrando"))
                });
                std::thread::sleep(Duration::from_millis(espera));
                let mut otra = b.abrir();
                b.acaba(&mut vieja);
                b.esperar("abre", || b.diario().matches("abre ").count() == 2);
                b.esperar("nadie la cambia", || b.quien_cambia().is_none());
                let diario = b.diario();
                let ultima = diario
                    .lines()
                    .rfind(|l| l.starts_with("abre "))
                    .expect("abre");
                let puesta = format!("abre {} ", b.version());
                assert!(
                    ultima.starts_with(&puesta),
                    "está la {}: {ultima}",
                    b.version()
                );
                assert!(bien_firmada(&b.app()));
                b.cerrar();
                b.acaba(&mut otra);
                std::thread::sleep(Duration::from_secs(1));
                assert_eq!(b.diario().matches("abre ").count(), 2, "{}", b.diario());
            });
        }
    });
}

/// En un Mac lento, cambiar la app pasa de los veinte segundos que se espera a quien tiene los datos. Quien la abra entretanto
/// tiene que saberlo, y no creer que ya hay otra abierta y cerrarse. Al acabar sale la nueva, con ventana aunque se pusiera con
/// ella cerrada, y no vuelve la de antes.
#[test]
fn abrirla_mientras_se_pone_otra_da_paso_a_la_nueva() {
    std::thread::scope(|s| {
        s.spawn(|| con_una_lenta("lenta-al-cerrar", "cerrar"));
        s.spawn(|| con_una_lenta("lenta-sola", "nadie-mira"));
    });
}

fn con_una_lenta(nombre: &str, pedido: &str) {
    let b = Banco::nuevo(nombre);
    b.publicar("0.2.0", "bien");
    fs::write(b.dato("no-acabes"), "").expect("espera");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir(pedido);
    b.esperar("empieza el cambio", || b.quien_cambia().is_some());
    let quien = b.quien_cambia().expect("espera a que se cierre");
    let mandar = |que: &str| {
        let fin = Command::new("/bin/kill").args([que, &quien]).status();
        assert!(fin.expect("kill").success(), "{que}");
    };
    fs::remove_file(b.dato("no-acabes")).expect("sigue");
    // En cuanto coge los datos, se le para: es un Mac que no da para más.
    let suyos = format!("{quien}\ncerrando");
    let desde = Instant::now();
    while !fs::read_to_string(b.dato("en-uso/quien")).is_ok_and(|q| q.starts_with(&suyos)) {
        assert!(desde.elapsed() < TOPE, "no coge los datos");
        std::thread::sleep(Duration::from_millis(1));
    }
    mandar("-STOP");
    b.acaba(&mut vieja);

    fs::write(b.dato("mira-si-se-pone"), "").expect("mira");
    let mut otra = b.abrir();
    b.espera("0.1.0 ve que se está poniendo otra");
    std::thread::sleep(Duration::from_secs(22));
    assert!(otra.try_wait().expect("proceso").is_none(), "se ha ido");
    let diario = b.diario();
    assert!(
        !diario.contains("ve abierta") && !diario.contains("da paso"),
        "{diario}"
    );
    assert_eq!(b.base(), "de la 0.1.0", "ha tocado los datos");

    mandar("-CONT");
    b.espera("0.1.0 da paso");
    b.acaba(&mut otra);
    assert_eq!(b.version(), "0.2.0");
    b.espera("abre 0.2.0");
    b.asentada("0.2.0");
    // Más de lo que espera a que la nueva empiece quien la ha puesto: si no la hubiera visto, volvería la de antes.
    b.esperar("quien la ha puesto acaba", || b.quien_cambia().is_none());
    let diario = b.diario();
    let suya = diario.lines().find(|l| l.starts_with("abre 0.2.0"));
    let suya = suya.expect("se ha abierto");
    assert!(
        suya.contains("vuelta=no") && suya.contains("sin_ventana=false"),
        "{diario}"
    );
    // La abren los dos, quien la ha puesto y quien esperaba: la segunda no toca nada. Y ninguna se queda esperando a nadie.
    assert_eq!(diario.matches("abre 0.2.0").count(), 1, "{diario}");
    assert!(
        !diario.contains("0.2.0 ve que se está poniendo otra"),
        "{diario}"
    );
    assert_eq!(
        (b.version(), b.base()),
        ("0.2.0".into(), "de la 0.2.0".into())
    );
    b.cerrar();
}

/// Quien la pone sigue ahí, pero atascado y sin tocar nada: se le deja de esperar y la app se abre como siempre. Igual si lo
/// apuntó una versión anterior, sin decir cuándo empezó.
#[test]
fn si_quien_la_pone_se_atasca_la_app_se_abre_igual() {
    let probar = |con_hora: bool| {
        let b = Banco::nuevo(&format!("atascado-{con_hora}"));
        b.publicar("0.2.0", "bien");
        fs::write(b.dato("no-acabes"), "").expect("espera");
        let mut vieja = b.abrir();
        b.espera(r#"Lista("0.2.0")"#);
        b.pedir("cerrar");
        b.esperar("empieza el cambio", || b.quien_cambia().is_some());
        // En su sitio, uno que no avanza y que por la orden es de los nuestros. Parar al de verdad no sirve: al cerrarse la app
        // se queda sin nadie, y macOS acaba con los parados.
        assert!(matar(&b.quien_cambia().expect("espera a que se cierre")));
        fs::remove_file(b.dato("no-acabes")).expect("sigue");
        b.acaba(&mut vieja);
        let mut atascado = Command::new("/bin/sh")
            .args(["-c", "read nada", "sh", "--poner-1"])
            .stdin(Stdio::piped())
            .spawn()
            .expect("sh");
        let desde = undaload_sistema::procesos::empezo(atascado.id()).expect("vive");
        b.con_el_numero_de(atascado.id(), con_hora.then_some(desde));
        fs::write(b.dato("mira-si-se-pone"), "3").expect("mira");
        let mut otra = b.abrir();
        b.espera("0.1.0 ve que se está poniendo otra");
        b.acaba(&mut otra);
        b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 2);
        assert_eq!(
            (b.version(), b.base()),
            ("0.1.0".into(), "de la 0.1.0".into())
        );
        assert!(atascado.try_wait().expect("sigue").is_none());
        atascado.kill().expect("matar");
        atascado.wait().expect("fin");
        b.cerrar();
    };
    std::thread::scope(|s| {
        for con_hora in [true, false] {
            s.spawn(move || probar(con_hora));
        }
    });
}

/// Quien la pone se quedó parado, y entretanto la app se abrió y lo dio por olvidado: cuando despierta ya no cambia nada, que no
/// habría con qué volver.
#[test]
fn lo_que_ya_no_se_pide_no_se_pone() {
    let b = Banco::nuevo("olvidado");
    b.publicar("0.2.0", "bien");
    fs::write(b.dato("no-acabes"), "").expect("espera");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.esperar("empieza el cambio", || b.quien_cambia().is_some());
    b.sin_entrega();
    fs::remove_file(b.dato("no-acabes")).expect("sigue");
    b.acaba(&mut vieja);
    b.esperar("lo deja", || b.quien_cambia().is_none());
    assert_eq!(b.version(), "0.1.0");
    assert!(
        b.diario().contains("la 0.2.0 ya no se pide"),
        "{}",
        b.diario()
    );
}

/// Copiar los datos antes del estreno lleva más de lo que se espera para pedirla otra vez: como ya los tiene ella, no se pide,
/// que le enseñaría la ventana a quien la dejó cerrada.
#[test]
fn a_la_que_ya_tiene_los_datos_no_se_le_pide_otra_vez() {
    let b = Banco::nuevo("lenta");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("no-prepares"), "").expect("espera");
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.esperar("coge los datos", || {
        b.version() == "0.2.0"
            && fs::read_to_string(b.dato("en-uso/quien")).is_ok_and(|q| q.contains("abierta"))
    });
    // Lo que se espera antes de pedirla otra vez son veinte segundos.
    std::thread::sleep(Duration::from_secs(22));
    fs::remove_file(b.dato("no-prepares")).expect("sigue");
    b.espera("abre 0.2.0");
    b.asentada("0.2.0");
    assert!(!b.diario().contains("ve abierta"), "{}", b.diario());
    b.cerrar();
}

/// macOS no abre la nueva la primera vez que se le pide. Se pide otra vez, y una versión buena no queda por mala.
#[test]
fn si_macos_no_la_abre_a_la_primera_se_pide_otra_vez() {
    let b = Banco::nuevo("a-la-segunda");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("no-llega-bien"), "").expect("la primera no");
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.espera("abre 0.2.0");
    assert!(
        !b.dato("no-llega-bien").exists(),
        "la primera sí ha llegado"
    );
    b.asentada("0.2.0");
    b.esperar("quien la ha puesto acaba", || b.quien_cambia().is_none());
    assert_eq!(b.version(), "0.2.0");
    assert!(!b.diario().contains("vuelta=0.2.0"), "{}", b.diario());
    b.cerrar();
}

/// Si cuando le toca a quien hace el cambio ya la han vuelto a abrir, no se cambia nada debajo de ella. Será al cerrarla.
#[test]
fn si_ya_la_han_vuelto_a_abrir_no_se_cambia() {
    let b = Banco::nuevo("ya-abierta");
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    fs::write(b.dato("no-acabes"), "").expect("espera");
    b.pedir("cerrar");
    b.esperar("empieza el cambio", || b.quien_cambia().is_some());
    fs::write(b.dato("no-empieces"), "").expect("espera");
    let mut otra = b.abrir();
    b.esperar("abre", || b.diario().matches("abre 0.1.0").count() == 2);
    fs::remove_file(b.dato("no-acabes")).expect("sigue");
    b.acaba(&mut vieja);
    b.esperar("lo deja", || b.quien_cambia().is_none());
    assert_eq!(b.version(), "0.1.0", "se la han cambiado por debajo");
    fs::remove_file(b.dato("no-empieces")).expect("sigue");
    assert!(otra.try_wait().expect("proceso").is_none(), "se cierra");
    b.esperar("otra vez lista", || {
        b.diario().matches(r#"Lista("0.2.0")"#).count() == 2
    });
    b.cerrar();
    b.acaba(&mut otra);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Un disco Mac OS Plus no cambia una carpeta por otra de un paso. Se instala igual, y se corte cuando se corte queda una
/// entera.
#[test]
#[ignore = "monta un disco"]
fn en_un_disco_sin_cambio_de_un_paso_tampoco_se_queda_sin_app() {
    let en_plus = |raiz: &Path| poner_disco(&raiz.join("apps"), "HFS+", 120);
    let b = Banco::con("plus", en_plus);
    b.publicar("0.2.0", "bien");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("instalar");
    b.acaba(&mut vieja);
    b.espera("abre 0.2.0");
    b.asentada("0.2.0");
    b.cerrar();
    assert_eq!(b.a_la_vista(), [b.app()]);
    let b = Banco::con("plus-vuelve", en_plus);
    b.publicar("0.2.0", "muere-despues");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let _ = b.abrir().wait();
    b.espera("abre 0.1.0 vuelta=0.2.0");
    b.cerrar();
    assert_eq!(b.a_la_vista(), [b.app()]);
    cortar_en_cada_momento("plus-corte", en_plus);
}

/// Mientras otra cuenta del Mac la tiene abierta no se le cambia por debajo, ni pidiéndolo ni al cerrar. Cuando la cierra, sí.
#[test]
fn si_otra_cuenta_la_tiene_abierta_se_espera() {
    let mut b = Banco::nuevo("otra-cuenta");
    b.cuenta = Some(1);
    b.publicar("0.2.0", "bien");
    let mut otra = b.abrir_otra_cuenta();
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("instalar");
    b.espera(r#"EnOtraCuenta("0.2.0")"#);
    assert!(vieja.try_wait().expect("proceso").is_none(), "se cierra");
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    std::thread::sleep(Duration::from_millis(500));
    assert!(b.quien_cambia().is_none());
    assert_eq!(b.version(), "0.1.0", "se la cambia por debajo");
    let listas = || b.diario().matches(r#"Lista("0.2.0")"#).count();
    let mut vieja = b.abrir();
    b.esperar("otra vez lista", || listas() == 2);
    fs::remove_file(b.dato("otra-cuenta")).expect("se va");
    b.acaba(&mut otra);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
}

/// Y si la nueva se cae mientras otra cuenta la usa, tampoco se vuelve a la de antes: sus datos ya son de la nueva.
#[test]
fn si_se_cae_y_otra_cuenta_la_usa_no_se_vuelve_atras() {
    let mut b = Banco::nuevo("caida-otra-cuenta");
    b.cuenta = Some(1);
    b.publicar("0.2.0", "muere-despues");
    let mut vieja = b.abrir();
    b.espera(r#"Lista("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    b.esperar("el cambio", || b.version() == "0.2.0");
    let mut otra = b.abrir_otra_cuenta();
    for vez in 1..=3 {
        let _ = b.abrir().wait();
        assert_eq!(
            b.diario().matches("abre 0.2.0").count(),
            vez,
            "se queda sin abrir"
        );
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(b.version(), "0.2.0", "se la cambia por debajo");
    }
    fs::remove_file(b.dato("otra-cuenta")).expect("se va");
    b.acaba(&mut otra);
    // Ya no la usa nadie más: ahora sí.
    let _ = b.abrir().wait();
    b.espera("abre 0.1.0 vuelta=0.2.0");
    assert_eq!(b.version(), "0.1.0");
    b.cerrar();
}

/// Una copia firmada sin certificado no tiene con qué saber qué es de Undaload: ni pregunta ni pone nada.
#[test]
fn sin_certificado_no_se_pone_al_dia() {
    let b = Banco::nuevo("sin-certificado");
    firmar_con(&b.app(), SIN_CERTIFICADO);
    b.publicar("0.2.0", "bien");
    let mut app = b.abrir();
    b.espera("abre 0.1.0");
    b.pedir("buscar");
    std::thread::sleep(Duration::from_secs(2));
    assert!(b.pedidos(MANIFIESTO).is_empty(), "{}", b.diario());
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert_eq!(b.version(), "0.1.0");
}

/// Con un certificado, pero no el nuestro, aunque lo publique quien tiene las claves.
#[test]
fn firmada_por_otro_no_entra() {
    let b = Banco::nuevo("de-otro");
    let paquete = b.empaquetar("0.2.0", "bien", |app| {
        firmar_con(app, &certificados().de_otro);
    });
    b.anunciar(&b.clave, "0.2.0", &paquete);
    let mut app = b.abrir();
    b.espera(r#"Descartada("0.2.0")"#);
    b.pedir("cerrar");
    b.acaba(&mut app);
    assert_eq!(b.version(), "0.1.0");
}

/// Las que trajo la revisión de fuera. Todas fallaban.
#[path = "de_fuera/pruebas.rs"]
mod de_fuera;

/// Lo que encontró la segunda.
#[path = "segunda/pruebas.rs"]
mod segunda;

/// Y la tercera.
#[path = "tercera/pruebas.rs"]
mod tercera;
