//! Una versión ya firmada, probada antes de subirla como la recibirá quien tiene la app: con el mismo código, su firma, su
//! paquete y su programa. GitHub es una carpeta de este Mac: no sale nada a la red, no se abre ninguna ventana y no se
//! toca la Undaload instalada. El cambio de una app por otra lo prueba `de_una_a_otra.rs` con una de mentira.
//!
//! ```text
//! UNDALOAD_PUBLICADO=publicado/1.2.3 cargo test -p undaload-actualizar --test lo_publicado -- --ignored
//! ```
//!
//! La app solo pone lo firmado con los certificados que admite su propia firma, y aquí quien actualiza es este programa:
//! antes de ejecutarlo hay que firmarlo con el mismo requisito que la app. Si no, dice que va sin certificado y no baja nada.

use undaload_encierro as _;

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use undaload_actualizar::{
    Actualizador, Ajustes, Datos, Estado, Fallo, HttpRequest, HttpResponse, Libre, MANIFIESTO,
    Origen, Reabrir, Sitio, Transport, TransportError, leer_claves, secuencia,
};

const TOPE: Duration = Duration::from_secs(180);

/// Qué le pasa a lo que se baja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Averia {
    Ninguna,
    SinRed,
    FirmaMala,
    Cortado,
    Cambiado,
}

/// GitHub, desde una carpeta. Apunta lo que se le pide.
struct DeCarpeta {
    origen: Origen,
    carpeta: PathBuf,
    averia: Averia,
    pedidos: Arc<Mutex<Vec<String>>>,
}

impl Transport for DeCarpeta {
    fn get(&self, pedido: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let dicho = format!("{} {:?}", pedido.url, pedido.headers);
        self.pedidos.lock().expect("pedidos").push(dicho);
        if self.averia == Averia::SinRed {
            return Err(TransportError::Network("no hay red".to_owned()));
        }
        let nombre = if pedido.url == self.origen.manifiesto {
            MANIFIESTO
        } else {
            let resto = pedido.url.strip_prefix(&self.origen.paquetes);
            resto
                .and_then(|r| r.split_once('/'))
                .map(|(_, archivo)| archivo)
                .ok_or_else(|| TransportError::Policy(format!("no es de aquí: {}", pedido.url)))?
        };
        let mut datos = fs::read(self.carpeta.join(nombre))
            .map_err(|e| TransportError::Network(e.to_string()))?;
        if self.averia == Averia::FirmaMala && nombre == MANIFIESTO {
            datos = con_otra_firma(&datos);
        }
        // Lo que se anuncia: si llega menos, es que se ha cortado.
        let entero = datos.len();
        match (self.averia, nombre == MANIFIESTO) {
            (Averia::Cortado, false) => datos.truncate(entero / 2),
            (Averia::Cambiado, false) => datos[entero / 2] ^= 1,
            _ => {}
        }
        Ok(HttpResponse {
            status: 200,
            headers: vec![("Content-Length".to_owned(), entero.to_string())],
            body: Box::new(Cursor::new(datos)),
        })
    }
}

/// El mismo manifiesto con la primera letra de cada firma cambiada.
fn con_otra_firma(datos: &[u8]) -> Vec<u8> {
    let mut m: serde_json::Value = serde_json::from_slice(datos).expect("manifiesto");
    let mut cambiadas = 0;
    fn recorrer(v: &mut serde_json::Value, dentro: bool, cambiadas: &mut usize) {
        match v {
            serde_json::Value::Object(o) => o
                .iter_mut()
                .for_each(|(k, v)| recorrer(v, dentro || k.contains("sig"), cambiadas)),
            serde_json::Value::Array(a) => {
                a.iter_mut().for_each(|v| recorrer(v, dentro, cambiadas));
            }
            serde_json::Value::String(s) if dentro && s.len() > 60 => {
                let otra = if s.starts_with('A') || s.starts_with('a') {
                    "b"
                } else {
                    "a"
                };
                s.replace_range(..1, otra);
                *cambiadas += 1;
            }
            _ => {}
        }
    }
    recorrer(&mut m, false, &mut cambiadas);
    assert!(cambiadas > 0, "el manifiesto no lleva firma");
    serde_json::to_vec(&m).expect("manifiesto")
}

struct Banco {
    raiz: PathBuf,
    carpeta: PathBuf,
    origen: Origen,
    version: String,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.raiz);
    }
}

impl Banco {
    fn nuevo() -> Self {
        let carpeta = PathBuf::from(std::env::var_os("UNDALOAD_PUBLICADO").expect("qué versión"));
        let mut origen = Origen::oficial().unwrap_or(Origen {
            manifiesto: "https://github.com/ensayo/undaload/releases/latest/download/undaload.json"
                .into(),
            paquetes: "https://github.com/ensayo/undaload/releases/download/".into(),
            claves: Vec::new(),
            aplicacion: undaload_actualizar::APLICACION.to_owned(),
        });
        // Un ensayo va firmado con claves de usar y tirar, y las dice.
        if let Some(claves) = std::env::var_os("UNDALOAD_PUBLICADO_CLAVES") {
            let texto = fs::read_to_string(claves).expect("claves");
            origen.claves = leer_claves(&texto).expect("claves");
        }
        assert!(
            !origen.claves.is_empty(),
            "no hay claves con las que comprobarla"
        );
        let manifiesto = fs::read_to_string(carpeta.join(MANIFIESTO)).expect("manifiesto");
        let m: serde_json::Value = serde_json::from_str(&manifiesto).expect("manifiesto");
        let version = m["release"]["version"]
            .as_str()
            .expect("versión")
            .to_owned();
        // El paquete lo busca donde diga lo firmado, que en un ensayo también es la dirección de verdad.
        let hasta = manifiesto.find("/releases/download/").expect("dirección");
        let desde = manifiesto[..hasta].rfind("https://").expect("dirección");
        origen.paquetes = format!("{}/releases/download/", &manifiesto[desde..hasta]);
        let raiz = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!("undaload-lo-publicado-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        fs::create_dir_all(raiz.join("apps")).expect("carpeta");
        let b = Self {
            raiz,
            carpeta,
            origen,
            version,
        };
        // La que se descarga a mano, sacada de su disco sin enseñarlo en el Finder.
        let montado = b.raiz.join("disco");
        fs::create_dir_all(&montado).expect("carpeta");
        let hdiutil = || Command::new("/usr/bin/hdiutil");
        let orden = [
            "attach",
            "-quiet",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ];
        bien(
            hdiutil()
                .args(orden)
                .arg(&montado)
                .arg(b.carpeta.join("Undaload.dmg")),
        );
        let copiada = Command::new("/usr/bin/ditto")
            .args([montado.join("Undaload.app"), b.app()])
            .status();
        bien(hdiutil().args(["detach", "-quiet", "-force"]).arg(&montado));
        assert!(
            copiada.is_ok_and(|c| c.success()),
            "el disco no trae la app"
        );
        // Unos datos de verdad: los hace el propio programa.
        fs::create_dir_all(b.datos()).expect("carpeta");
        b.ensayar(&b.app(), &b.datos());
        assert!(
            b.datos().join("undaload.db").is_file(),
            "no ha creado sus datos"
        );
        b
    }

    fn app(&self) -> PathBuf {
        self.raiz.join("apps/Undaload.app")
    }

    fn datos(&self) -> PathBuf {
        self.raiz.join("datos")
    }

    fn ensayar(&self, app: &Path, datos: &Path) {
        bien(
            Command::new(app.join("Contents/MacOS/undaload"))
                .arg("--ensayar-1")
                .arg(datos)
                .env("HOME", &self.raiz),
        );
    }

    /// Lo que no puede cambiar mientras no se instale: la app y los datos.
    fn huella(&self) -> (Vec<u8>, String) {
        let datos = fs::read(self.datos().join("undaload.db")).expect("datos");
        (datos, sello(&self.app()))
    }

    /// Hasta dónde llega una app de la versión `mia` con esa avería, y qué ha pedido.
    fn poner_al_dia(&self, mia: &str, averia: Averia) -> (Estado, Vec<String>) {
        let obra = self.datos().join("actualizaciones");
        let _ = fs::remove_dir_all(&obra);
        let datos = Datos {
            carpeta: self.datos(),
            base: "undaload.db".to_owned(),
            con_estado: Vec::new(),
        };
        let sitio = Sitio {
            app: Some(self.app()),
            ejecutable: "Contents/MacOS/undaload".into(),
            carpeta: obra,
            reabrir: Reabrir::Directo,
            paciencia: Duration::from_secs(90),
            ..Sitio::de_este_proceso(mia, datos)
        };
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let red = DeCarpeta {
            origen: self.origen.clone(),
            carpeta: self.carpeta.clone(),
            averia,
            pedidos: pedidos.clone(),
        };
        let base = self.datos().join("undaload.db");
        let (aviso, despertar) = channel();
        let mut a = Actualizador::empezar(
            sitio,
            Ajustes {
                origen: Some(self.origen.clone()),
                activo: true,
                al_abrir: Duration::from_millis(50),
                cada: Duration::from_secs(3600),
                reintento: Duration::from_secs(3600),
                datos_abiertos: true,
                copiar_datos: Arc::new(move |a| fs::copy(&base, a.join("undaload.db")).map(drop)),
            },
            Arc::new(red),
            Arc::new(|responder| responder(false)),
            Arc::new(move || {
                let _ = aviso.send(());
            }),
        );
        let desde = Instant::now();
        loop {
            let _ = despertar.recv_timeout(Duration::from_millis(100));
            // Se está usando: aunque esté lista, no se instala.
            a.atender(Libre {
                a_medias: true,
                a_la_vista: true,
                sin_tocar: Duration::ZERO,
                sin_ventana: false,
            });
            if matches!(
                a.estado(),
                Estado::Lista(_)
                    | Estado::AlDia
                    | Estado::Fallo(_)
                    | Estado::Descartada(_)
                    | Estado::PideMacos(..)
                    | Estado::NoPuede(..)
                    | Estado::NoSeDeja(_)
            ) {
                break;
            }
            assert!(
                desde.elapsed() < TOPE,
                "{averia:?}: se queda en {:?}",
                a.estado()
            );
        }
        let estado = a.estado().clone();
        // Sin `cerrar`, no se instala: solo se comprueba.
        drop(a);
        let pedidos = pedidos.lock().expect("pedidos").clone();
        (estado, pedidos)
    }
}

fn bien(orden: &mut Command) -> String {
    let fin = orden.output().expect("se ejecuta");
    let dicho = String::from_utf8_lossy(&[fin.stdout, fin.stderr].concat()).into_owned();
    assert!(fin.status.success(), "{orden:?}: {dicho}");
    dicho
}

/// Con qué está firmada una app: cambia si cambia un solo byte de ella.
fn sello(app: &Path) -> String {
    bien(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app),
    );
    let dicho = bien(Command::new("/usr/bin/codesign").args(["-dvvv"]).arg(app));
    let suyo = dicho.lines().find(|l| l.starts_with("CDHash="));
    suyo.expect("sello").to_owned()
}

fn hallar(carpeta: &Path, nombre: &str) -> Option<PathBuf> {
    fs::read_dir(carpeta).ok()?.flatten().find_map(|e| {
        let ruta = e.path();
        if e.file_name() == nombre {
            Some(ruta)
        } else if ruta.is_dir() && !ruta.is_symlink() && ruta.extension().is_none_or(|x| x != "app")
        {
            hallar(&ruta, nombre)
        } else {
            None
        }
    })
}

#[test]
#[ignore = "hace falta una versión hecha y firmada: UNDALOAD_PUBLICADO"]
fn lo_que_se_va_a_subir_llega_bien_y_lo_que_no_es_suyo_no_entra() {
    let b = Banco::nuevo();
    let antes = b.huella();
    let anterior = "0.0.1";
    assert!(secuencia(anterior) < secuencia(&b.version));

    for (averia, mia, espera) in [
        (Averia::SinRed, anterior, Estado::Fallo(Fallo::SinRed)),
        (
            Averia::FirmaMala,
            anterior,
            Estado::Fallo(Fallo::NoEsDeFiar),
        ),
        (Averia::Cortado, anterior, Estado::Fallo(Fallo::SinRed)),
        (Averia::Cambiado, anterior, Estado::Fallo(Fallo::NoEsDeFiar)),
        // Quien ya la tiene, y quien tiene una posterior.
        (Averia::Ninguna, &b.version, Estado::AlDia),
        (Averia::Ninguna, "999.0.0", Estado::AlDia),
    ] {
        let (estado, pedidos) = b.poner_al_dia(mia, averia);
        assert_eq!(estado, espera, "{averia:?} desde la {mia}: {pedidos:?}");
        assert!(
            b.huella() == antes,
            "{averia:?} desde la {mia} ha tocado algo"
        );
        println!("bien  {averia:?} desde la {mia}: {estado:?}");
    }

    let (estado, pedidos) = b.poner_al_dia(anterior, Averia::Ninguna);
    assert_eq!(estado, Estado::Lista(b.version.clone()), "{pedidos:?}");
    assert!(b.huella() == antes, "se ha instalado sin cerrar la app");
    // Lo preparado es lo publicado, entero y con su sello, y abre los datos que había.
    let preparada = hallar(&b.datos().join("actualizaciones"), "Undaload.app")
        .or_else(|| hallar(&b.raiz.join("apps"), "Undaload.app").filter(|a| *a != b.app()))
        .expect("la preparada");
    assert_eq!(
        sello(&preparada),
        antes.1,
        "no es la misma que se descarga a mano"
    );
    b.ensayar(&preparada, &b.datos());

    // Dos preguntas, la lista y el paquete, y en ninguna va nada de la persona ni de su versión.
    assert_eq!(pedidos.len(), 2, "{pedidos:?}");
    for pedido in &pedidos {
        assert!(
            !pedido.contains(anterior) && !pedido.contains('?'),
            "{pedido}"
        );
        let cabeceras = &pedido[pedido.find('[').expect("cabeceras")..];
        assert!(!cabeceras.contains(std::env::consts::ARCH), "{pedido}");
        assert!(cabeceras.contains(r#""Undaload""#), "{pedido}");
    }
    println!("bien  de la {anterior} a la {}: {pedidos:#?}", b.version);
}
