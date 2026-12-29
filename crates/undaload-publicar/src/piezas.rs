//! La lista de piezas: busca qué versiones han sacado sus autores, las prueba en este Mac y deja la lista preparada
//! con una línea por pieza. No firma nada hasta que la persona dice que sí.
//!
//! Lo que ya valía y sigue valiendo se queda como estaba. Una versión nueva entra a los tres días de salir, o
//! enseguida si arregla un fallo de seguridad.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use undaload_brain::eleccion::Motor;
use undaload_brain::instalador::Red;
use undaload_brain::{motores, revisiones};
use undaload_engines::componentes::GestorComponentes;
use undaload_engines::piezas::{
    self, Aviso, Entrega, Ficha, Lista, Parte, Pieza, ahora, es_mayor, numeros,
};
use undaload_sistema::{Arquitectura, SistemaMac, VersionMac};

use crate::Resultado;

/// Con qué se compila i2pd.
const I2PD: &str = include_str!("../../../scripts/i2pd.sh");
const UN_DIA: u64 = 24 * 60 * 60;
/// Lo que se espera a una versión nueva, por si a su autor le han robado la cuenta.
const REPOSO: u64 = 3 * UN_DIA;
/// Las que sacan versión casi a diario: una al mes basta.
const DE_MES_EN_MES: [Pieza; 4] = [
    Pieza::CuaDriver,
    Pieza::BloodBrowser,
    Pieza::Engram,
    Pieza::Llama,
];
const UN_MES: u64 = 30 * UN_DIA;
/// Cómo se reconoce en las notas de su autor que arregla un fallo de seguridad.
const DE_SEGURIDAD: [&str; 4] = ["vulnerab", "cve-20", "security fix", "security release"];

/// Lo que ha sacado el autor de una pieza.
struct Hallada {
    version: String,
    /// Cuándo, en segundos desde 1970.
    publicada: u64,
    seguridad: bool,
    entregas: Vec<Entrega>,
}

/// Con qué orden de GitHub se comprueba que un archivo es el que hizo su autor.
#[derive(Clone, Copy)]
enum Sello {
    /// El de una publicación que no se puede cambiar.
    Publicacion(&'static str),
    /// El de quien lo compiló.
    Origen(&'static str),
    /// El de Sigstore, en un archivo al lado del paquete: la receta que lo hizo, en su repositorio y para esa etiqueta.
    Sigstore {
        receta: &'static str,
        etiqueta: &'static str,
    },
}

const fn sello(pieza: Pieza) -> Option<Sello> {
    match pieza {
        Pieza::Deno => Some(Sello::Publicacion("denoland/deno")),
        Pieza::YtDlp => Some(Sello::Publicacion("yt-dlp/yt-dlp")),
        Pieza::Llama => Some(Sello::Origen("ggml-org/llama.cpp")),
        Pieza::CuaDriver => Some(Sello::Sigstore {
            receta: "https://github.com/trycua/cua/.github/workflows/cd-rust-cua-driver.yml",
            etiqueta: "cua-driver-rs-v",
        }),
        _ => None,
    }
}

struct Buscador {
    http: reqwest::Client,
    /// Lo que hay que mirar a mano, haya o no algo que publicar.
    avisos: Mutex<Vec<String>>,
}

impl Buscador {
    fn nuevo() -> Resultado<Self> {
        let http = reqwest::Client::builder()
            .user_agent("Undaload")
            .https_only(true)
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            avisos: Mutex::default(),
        })
    }

    async fn texto(&self, url: &str) -> Resultado<String> {
        let respuesta = self.http.get(url).send().await;
        respuesta
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }

    async fn json(&self, url: &str) -> Resultado<Value> {
        serde_json::from_str(&self.texto(url).await?).map_err(|e| format!("{url}: {e}"))
    }

    /// Las publicaciones de un repositorio, la más nueva primero.
    async fn publicaciones(&self, repositorio: &str) -> Resultado<Vec<Value>> {
        let url = format!("https://api.github.com/repos/{repositorio}/releases?per_page=60");
        match self.json(&url).await? {
            Value::Array(todas) => Ok(todas),
            _ => Err(format!("{repositorio}: GitHub no ha dado una lista")),
        }
    }

    /// La versión más alta de las que se llaman `antes` y un número, y tienen todos esos archivos. En los nombres, `{v}`
    /// es la versión y `{c}`, sus cifras sin puntos.
    async fn de_github(
        &self,
        repositorio: &str,
        antes: &str,
        archivos: &[(&str, Option<&str>)],
        puesta: &str,
    ) -> Resultado<Hallada> {
        let mut mejor: Option<(String, Value)> = None;
        let mut seguridad = false;
        for p in self.publicaciones(repositorio).await? {
            let etiqueta = p["tag_name"].as_str().unwrap_or_default();
            let Some(version) = etiqueta.strip_prefix(antes) else {
                continue;
            };
            let version = version.strip_prefix('v').unwrap_or(version);
            // También lo que arregló una intermedia que no llegó a la lista.
            seguridad |= es_mayor(version, puesta)
                && es_de_seguridad(p["body"].as_str().unwrap_or_default());
            let borrador = p["draft"].as_bool() == Some(true);
            let entera = archivos
                .iter()
                .all(|(nombre, _)| archivo(&p, &con_version(nombre, version)).is_some());
            let gana = mejor
                .as_ref()
                .is_none_or(|(mejor, _)| es_mayor(version, mejor));
            if numeros(version).is_some() && !borrador && entera && gana {
                mejor = Some((version.to_owned(), p));
            }
        }
        let (version, p) =
            mejor.ok_or_else(|| format!("{repositorio}: no hay ninguna versión para el Mac"))?;
        let entregas = archivos
            .iter()
            .filter_map(|(nombre, procesador)| {
                Some(Entrega {
                    version: version.clone(),
                    procesador: procesador.map(str::to_owned),
                    macos: None,
                    partes: vec![archivo(&p, &con_version(nombre, &version))?],
                })
            })
            .collect();
        Ok(Hallada {
            publicada: segundos(p["published_at"].as_str().unwrap_or_default())
                .ok_or("GitHub no dice cuándo salió")?,
            seguridad,
            version,
            entregas,
        })
    }

    async fn ffmpeg(&self) -> Resultado<Hallada> {
        let mut entregas = Vec::new();
        for (procesador, suyo) in [("arm64", "arm64"), ("amd64", "x86_64")] {
            let mut partes = Vec::new();
            for programa in ["ffmpeg", "ffprobe"] {
                let ultima = format!(
                    "https://ffmpeg.martin-riedl.de/redirect/latest/macos/{procesador}/release/{programa}.zip"
                );
                let r = self.http.head(ultima).send().await;
                let r = r
                    .and_then(reqwest::Response::error_for_status)
                    .map_err(|e| e.to_string())?;
                let url = r.url().to_string();
                let huella = self.texto(&format!("{url}.sha256")).await?;
                partes.push(Parte {
                    bytes: self.tamano(&url).await?,
                    sha256: huella.split_whitespace().next().unwrap_or("").to_owned(),
                    url,
                });
            }
            // `…/download/macos/arm64/1795207104_9.1/ffmpeg.zip`
            let (_, version) = partes[0]
                .url
                .rsplit('/')
                .nth(1)
                .and_then(|c| c.split_once('_'))
                .ok_or("no se entiende la dirección de ffmpeg")?;
            entregas.push(Entrega {
                version: version.to_owned(),
                procesador: Some(suyo.to_owned()),
                macos: None,
                partes,
            });
        }
        let version = entregas[0].version.clone();
        if entregas.iter().any(|e| e.version != version) {
            return Err("la versión de ffmpeg no es la misma en los dos procesadores".to_owned());
        }
        let compilada = entregas[0].partes[0]
            .url
            .rsplit('/')
            .nth(1)
            .and_then(|c| c.split('_').next()?.parse().ok())
            .ok_or("no se entiende cuándo se compiló ffmpeg")?;
        // Su página de seguridad tiene un apartado con cada versión que arregla algo.
        let pagina = self.texto("https://ffmpeg.org/security.html").await?;
        if !habla_de(&pagina, &version) {
            self.avisar(format!(
                "OJO con ffmpeg: ffmpeg.org/security.html no tiene apartado para la {version}, así que no se sabe si arregla \
                 un fallo de seguridad. Míralo a mano."
            ));
        }
        Ok(Hallada {
            publicada: compilada,
            seguridad: arregla_algo(&pagina, &version),
            version,
            entregas,
        })
    }

    /// Lo que dicen de una pieza los avisos de seguridad de su autor en GitHub: ¿arregla `nueva` alguno que alcance a
    /// `puesta`? No todos lo cuentan en las notas de la versión. Lo que siga sin arreglar o no se entienda se avisa para
    /// mirarlo a mano; lo que no se entiende, solo si es posterior a `desde`.
    async fn arregla_un_aviso(&self, pieza: Pieza, puesta: &str, nueva: &str, desde: u64) -> bool {
        let Some((repositorio, paquete)) = con_avisos(pieza) else {
            return false;
        };
        let url =
            format!("https://api.github.com/repos/{repositorio}/security-advisories?per_page=100");
        let dicho = match self.json(&url).await {
            Ok(Value::Array(todos)) => todos,
            Ok(_) => Vec::new(),
            Err(e) => {
                self.avisar(format!(
                    "No se han podido leer los avisos de seguridad de {}: {e}",
                    pieza.nombre()
                ));
                Vec::new()
            }
        };
        let (mut arregla, mut quedan, mut raros) = (false, 0, 0);
        for aviso in &dicho {
            match alcance(aviso, paquete, puesta, nueva) {
                Alcance::No => {}
                Alcance::Arreglado => arregla = true,
                Alcance::SinArreglar => quedan += 1,
                Alcance::NoSeEntiende => {
                    let salio = segundos(aviso["published_at"].as_str().unwrap_or_default());
                    raros += usize::from(salio.is_none_or(|s| s > desde));
                }
            }
        }
        for (cuantos, que) in [
            (
                quedan,
                "alcanzan a la que se usa y no hay versión que los arregle",
            ),
            (raros, "no dicen con claridad a qué versiones alcanzan"),
        ] {
            if cuantos > 0 {
                self.avisar(format!(
                    "OJO con {}: avisos de seguridad que {que}: {cuantos}. Míralos a mano en \
                     https://github.com/{repositorio}/security/advisories",
                    pieza.nombre()
                ));
            }
        }
        arregla
    }

    /// Los avisos que solo salen en la base pública de Estados Unidos (NVD), como casi todos los de llama.cpp. No dicen a
    /// qué versiones alcanzan de una forma que se pueda leer: se cuentan, para mirarlos a mano.
    async fn contar_los_de_nvd(&self, pieza: Pieza, desde: u64) {
        let Some(nombre) = en_nvd(pieza) else {
            return;
        };
        // No admite más de 120 días.
        let desde = desde.max(ahora().saturating_sub(119 * UN_DIA));
        let (Some(de), Some(a)) = (fecha(desde), fecha(ahora())) else {
            return;
        };
        // Sin cuenta deja hacer cinco preguntas cada medio minuto.
        tokio::time::sleep(Duration::from_secs(6)).await;
        let url = format!(
            "https://services.nvd.nist.gov/rest/json/cves/2.0?keywordSearch={nombre}&pubStartDate={de}&pubEndDate={a}"
        );
        match self.json(&url).await {
            Ok(dicho) => {
                let suyos = los_que_nombran(&dicho, nombre);
                if !suyos.is_empty() {
                    self.avisar(format!(
                        "OJO con {}: avisos publicados desde que se puso la que hay. Si alguno le alcanza, \
                         `scripts/piezas-nuevas.sh --ya {}`: {}",
                        pieza.nombre(),
                        pieza.id(),
                        suyos.join(", ")
                    ));
                }
            }
            Err(e) => self.avisar(format!(
                "No se han podido leer los avisos de NVD sobre {}: {e}",
                pieza.nombre()
            )),
        }
    }

    fn avisar(&self, que: String) {
        let mut avisos = self.avisos.lock().unwrap_or_else(PoisonError::into_inner);
        avisos.push(que);
    }

    async fn tamano(&self, url: &str) -> Resultado<u64> {
        let r = self
            .http
            .head(url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        r.headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .ok_or_else(|| format!("{url}: no dice cuánto ocupa"))
    }

    /// La biblioteca de Python más nueva de ese nombre: su archivo, su versión y cuándo salió.
    async fn de_pypi(&self, nombre: &str) -> Resultado<(Parte, String, u64)> {
        let ficha = self
            .json(&format!("https://pypi.org/pypi/{nombre}/json"))
            .await?;
        let version = ficha["info"]["version"].as_str().unwrap_or_default();
        let suyo = ficha["urls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|u| {
                let archivo = u["filename"].as_str().unwrap_or_default();
                archivo.ends_with("-py3-none-any.whl")
            })
            .ok_or_else(|| format!("{nombre}: no hay paquete que valga para cualquier Mac"))?;
        let parte = Parte {
            url: suyo["url"].as_str().unwrap_or_default().to_owned(),
            bytes: suyo["size"].as_u64().unwrap_or_default(),
            sha256: suyo["digests"]["sha256"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        };
        let salio = suyo["upload_time_iso_8601"].as_str().unwrap_or_default();
        let salio = segundos(salio).ok_or_else(|| format!("{nombre}: no dice cuándo salió"))?;
        Ok((parte, version.to_owned(), salio))
    }

    /// gallery-dl con sus bibliotecas y su Python, en el orden en que los espera la app.
    async fn gallery_dl(&self, habia: Option<&Ficha>) -> Resultado<Hallada> {
        let (mut partes, mut publicada, mut version) = (Vec::new(), 0, String::new());
        let nombres = [
            "gallery-dl",
            "requests",
            "urllib3",
            "idna",
            "certifi",
            "charset-normalizer",
        ];
        for nombre in nombres {
            let (parte, suya, salio) = self.de_pypi(nombre).await?;
            if version.is_empty() {
                version = suya;
            }
            publicada = publicada.max(salio);
            partes.push(parte);
        }
        // Un aviso en alguna de las que hay puestas.
        let mut seguridad = false;
        for vieja in habia
            .into_iter()
            .flat_map(|f| f.entregas.first())
            .flat_map(|e| &e.partes)
        {
            let archivo = vieja.url.rsplit('/').next().unwrap_or_default();
            let mut trozos = archivo.split('-');
            if let (Some(nombre), Some(suya), true) =
                (trozos.next(), trozos.next(), archivo.ends_with(".whl"))
            {
                let ficha = self
                    .json(&format!("https://pypi.org/pypi/{nombre}/{suya}/json"))
                    .await?;
                seguridad |= ficha["vulnerabilities"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
            }
        }
        let repositorio = "astral-sh/python-build-standalone";
        let publicaciones = self.publicaciones(repositorio).await?;
        let python = publicaciones.first().ok_or("no hay ningún Python")?;
        let de = |procesador: &str| {
            let fin = format!("-{procesador}-apple-darwin-install_only_stripped.tar.gz");
            let suyos = python["assets"].as_array().into_iter().flatten();
            suyos
                .filter(|a| {
                    let nombre = a["name"].as_str().unwrap_or_default();
                    nombre.starts_with("cpython-3.14.") && nombre.ends_with(&fin)
                })
                .find_map(parte_de)
                .ok_or_else(|| format!("no hay Python 3.14 para {procesador}"))
        };
        let salio = segundos(python["published_at"].as_str().unwrap_or_default());
        publicada = publicada.max(salio.ok_or("GitHub no dice cuándo salió Python")?);
        let mut entregas = Vec::new();
        for (procesador, suyo) in [("aarch64", "arm64"), ("x86_64", "x86_64")] {
            let mut todas = partes.clone();
            todas.push(de(procesador)?);
            entregas.push(Entrega {
                version: version.clone(),
                procesador: Some(suyo.to_owned()),
                macos: None,
                partes: todas,
            });
        }
        Ok(Hallada {
            version,
            publicada,
            seguridad,
            entregas,
        })
    }

    /// La última revisión de un repositorio de Hugging Face, con los mismos archivos que ya valían. Su versión es el día en que se cambió.
    async fn de_hugging_face(&self, habia: Option<&Ficha>) -> Resultado<Hallada> {
        let valian = habia
            .and_then(|f| f.entregas.first())
            .ok_or("no se sabe qué archivos hacen falta")?;
        let url = &valian.partes.first().ok_or("no tiene archivos")?.url;
        let (repositorio, _) = url
            .strip_prefix("https://huggingface.co/")
            .and_then(|r| r.split_once("/resolve/"))
            .ok_or_else(|| format!("{url}: no es de Hugging Face"))?;
        let ficha = self
            .json(&format!(
                "https://huggingface.co/api/models/{repositorio}?blobs=true"
            ))
            .await?;
        let revision = ficha["sha"].as_str().ok_or("no dice su revisión")?;
        let fecha = ficha["lastModified"].as_str().ok_or("no dice su fecha")?;
        let archivos = ficha["siblings"].as_array().ok_or("no dice sus archivos")?;
        let mut partes = Vec::new();
        for p in &valian.partes {
            let ruta = p
                .url
                .split_once("/resolve/")
                .and_then(|(_, r)| Some(r.split_once('/')?.1))
                .ok_or("una dirección no se entiende")?;
            let suyo = archivos
                .iter()
                .find(|a| a["rfilename"].as_str() == Some(ruta))
                .ok_or_else(|| {
                    format!("{repositorio} ya no tiene {ruta}: hay que mirarlo a mano")
                })?;
            let url = format!("https://huggingface.co/{repositorio}/resolve/{revision}/{ruta}");
            partes.push(match suyo["lfs"]["sha256"].as_str() {
                Some(suma) => Parte {
                    bytes: suyo["size"].as_u64().ok_or("no dice cuánto ocupa")?,
                    sha256: suma.to_owned(),
                    url,
                },
                // De los pequeños no publica la suma: se calcula.
                None => {
                    let texto = self.texto(&url).await?;
                    Parte {
                        bytes: texto.len() as u64,
                        sha256: undaload_brain::instalador::suma_de(texto.as_bytes()),
                        url,
                    }
                }
            });
        }
        Ok(Hallada {
            version: fecha.get(..10).unwrap_or_default().replace('-', "."),
            publicada: segundos(fecha).ok_or("su fecha no se entiende")?,
            seguridad: false,
            entregas: vec![Entrega {
                version: fecha.get(..10).unwrap_or_default().replace('-', "."),
                procesador: None,
                macos: None,
                partes,
            }],
        })
    }

    async fn scummvm(&self) -> Resultado<Hallada> {
        let ficha = self
            .json("https://formulae.brew.sh/api/cask/scummvm-app.json")
            .await?;
        let version = ficha["version"].as_str().unwrap_or_default().to_owned();
        let url = ficha["url"].as_str().unwrap_or_default().to_owned();
        let publicadas = self
            .json("https://api.github.com/repos/scummvm/scummvm/releases?per_page=10")
            .await?;
        let suya = publicadas
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["tag_name"].as_str() == Some(&format!("v{version}")))
            .ok_or("GitHub no tiene esa versión de ScummVM")?;
        Ok(Hallada {
            publicada: segundos(suya["published_at"].as_str().unwrap_or_default())
                .ok_or("GitHub no dice cuándo salió")?,
            seguridad: es_de_seguridad(suya["body"].as_str().unwrap_or_default()),
            entregas: vec![Entrega {
                version: version.clone(),
                procesador: None,
                macos: None,
                partes: vec![Parte {
                    bytes: self.tamano(&url).await?,
                    sha256: ficha["sha256"].as_str().unwrap_or_default().to_owned(),
                    url,
                }],
            }],
            version,
        })
    }

    /// i2pd lo compilamos nosotros: se mira si hay algo más nuevo que lo que lleva dentro.
    async fn toca_compilar_i2pd(&self) -> Resultado {
        let mut nuevas = Vec::new();
        for (nombre, repositorio, antes, clave) in [
            ("i2pd", "PurpleI2P/i2pd", "", "I2PD="),
            ("OpenSSL", "openssl/openssl", "openssl-", "OPENSSL="),
            ("Boost", "boostorg/boost", "boost-", "BOOST="),
        ] {
            let puesta = I2PD.lines().find_map(|l| l.strip_prefix(clave));
            let puesta = puesta.ok_or_else(|| format!("scripts/i2pd.sh no dice {clave}"))?;
            for p in self.publicaciones(repositorio).await? {
                let version = p["tag_name"].as_str().and_then(|t| t.strip_prefix(antes));
                let de_prueba = p["draft"] == true || p["prerelease"] == true;
                if let Some(version) = version.filter(|v| !de_prueba && es_mayor(v, puesta)) {
                    nuevas.push(format!("{nombre} {version}"));
                    break;
                }
            }
        }
        if nuevas.is_empty() {
            return Ok(());
        }
        Err(format!(
            "ha salido {}. Ponlo en scripts/i2pd.sh, compílalo y publícalo",
            nuevas.join(" y ")
        ))
    }

    async fn buscar(&self, pieza: Pieza, habia: Option<&Ficha>) -> Resultado<Hallada> {
        let (arm, intel) = (Some("arm64"), Some("x86_64"));
        let puesta = habia.map(la_mas_nueva).unwrap_or_default();
        match pieza {
            Pieza::Amule => {
                let suyo = [("aMule-{v}-macOS-universal2.dmg", None)];
                self.de_github("amule-org/amule", "", &suyo, puesta).await
            }
            Pieza::Clamav => {
                let suyo = [("clamav-{v}.macos.universal.pkg", None)];
                self.de_github("Cisco-Talos/clamav", "clamav-", &suyo, puesta)
                    .await
            }
            Pieza::SieteZip => {
                let suyos = [("7z{c}-mac.tar.xz", arm), ("7z{c}-mac-x64.tar.xz", intel)];
                self.de_github("ip7z/7zip", "", &suyos, puesta).await
            }
            Pieza::Mpv => self.mpv(puesta).await,
            Pieza::YtDlp => {
                let suyo = [("yt-dlp_macos.zip", None)];
                self.de_github("yt-dlp/yt-dlp", "", &suyo, puesta).await
            }
            Pieza::Deno => {
                let suyos = [
                    ("deno-aarch64-apple-darwin.zip", arm),
                    ("deno-x86_64-apple-darwin.zip", intel),
                ];
                self.de_github("denoland/deno", "v", &suyos, puesta).await
            }
            Pieza::Ffmpeg => self.ffmpeg().await,
            Pieza::GalleryDl => self.gallery_dl(habia).await,
            Pieza::CuaDriver => {
                let suyos = [
                    ("cua-driver-rs-{v}-darwin-arm64-cli.tar.gz", arm),
                    ("cua-driver-rs-{v}-darwin-x86_64-cli.tar.gz", intel),
                ];
                self.de_github("trycua/cua", "cua-driver-rs-v", &suyos, puesta)
                    .await
            }
            Pieza::BloodBrowser => {
                let suyo = [("blood-browser-macos-arm64.gz", arm)];
                self.de_github("context-dot-dev/blood-browser", "v", &suyo, puesta)
                    .await
            }
            Pieza::Engram => {
                let suyos = [
                    ("engram_{v}_darwin_arm64.tar.gz", arm),
                    ("engram_{v}_darwin_amd64.tar.gz", intel),
                ];
                self.de_github("Gentleman-Programming/engram", "v", &suyos, puesta)
                    .await
            }
            Pieza::I2pd => {
                self.toca_compilar_i2pd().await?;
                let suyos = [
                    ("i2pd-{v}-macos-arm64.tar.gz", arm),
                    ("i2pd-{v}-macos-x86_64.tar.gz", intel),
                ];
                self.de_github("SwonDev/Undaload", "i2pd-", &suyos, puesta)
                    .await
            }
            Pieza::Splash => {
                let suyo = [("splash-{v}-arm64-macos26.tar.gz", arm)];
                self.de_github("incoai/splash", "", &suyo, puesta).await
            }
            Pieza::Llama => {
                let suyo = [("llama-{v}-bin-macos-arm64.tar.gz", arm)];
                self.de_github("ggml-org/llama.cpp", "", &suyo, puesta)
                    .await
            }
            Pieza::Scummvm => self.scummvm().await,
            Pieza::Qwen4 | Pieza::Dflash2 => {
                let hallada = self.de_hugging_face(habia).await?;
                let cambia = |f: &Ficha| {
                    let huella = |e: &Entrega| e.huella();
                    f.entregas
                        .iter()
                        .map(huella)
                        .ne(hallada.entregas.iter().map(huella))
                };
                if habia.is_some_and(cambia) {
                    // Que cargue lo comprueba cada Mac antes de cambiar; que escriba bien, no lo sabe nadie sin leerlo.
                    self.avisar(format!(
                        "{} tiene una versión del {}: antes de publicarla, que alguien mire cómo escribe",
                        pieza.nombre(),
                        hallada.version
                    ));
                }
                Ok(hallada)
            }
        }
    }

    /// mpv saca un paquete por cada macOS con el que lo compila, y no siempre los mismos.
    async fn mpv(&self, puesta: &str) -> Resultado<Hallada> {
        let suyo = [("mpv-v{v}-macos-26-arm.zip", Some("arm64"))];
        let mut hallada = self.de_github("mpv-player/mpv", "v", &suyo, puesta).await?;
        let etiqueta = format!("v{}", hallada.version);
        let publicaciones = self.publicaciones("mpv-player/mpv").await?;
        let suya = publicaciones
            .iter()
            .find(|p| p["tag_name"].as_str() == Some(&etiqueta))
            .ok_or("mpv ha quitado su versión mientras se miraba")?;
        let antes = format!("mpv-{etiqueta}-macos-");
        hallada.entregas = suya["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let nombre = a["name"].as_str()?.strip_prefix(&antes)?;
                let procesador = match nombre.strip_suffix(".zip")?.split_once('-')?.1 {
                    "arm" => "arm64",
                    "intel" => "x86_64",
                    _ => return None,
                };
                Some(Entrega {
                    version: hallada.version.clone(),
                    procesador: Some(procesador.to_owned()),
                    macos: None,
                    partes: vec![parte_de(a)?],
                })
            })
            .collect();
        Ok(hallada)
    }
}

/// Dónde publica su autor los avisos de seguridad y, si ahí hay más programas, cómo se llama el que se usa.
const fn con_avisos(pieza: Pieza) -> Option<(&'static str, Option<&'static str>)> {
    match pieza {
        Pieza::Amule => Some(("amule-org/amule", None)),
        Pieza::Clamav => Some(("Cisco-Talos/clamav", None)),
        Pieza::SieteZip => Some(("ip7z/7zip", None)),
        Pieza::Mpv => Some(("mpv-player/mpv", None)),
        Pieza::YtDlp => Some(("yt-dlp/yt-dlp", None)),
        Pieza::Deno => Some(("denoland/deno", None)),
        Pieza::GalleryDl => Some(("mikf/gallery-dl", None)),
        Pieza::CuaDriver => Some(("trycua/cua", Some("cua-driver"))),
        Pieza::BloodBrowser => Some(("context-dot-dev/blood-browser", None)),
        Pieza::Splash => Some(("incoai/splash", None)),
        Pieza::Llama => Some(("ggml-org/llama.cpp", None)),
        Pieza::Scummvm => Some(("scummvm/scummvm", None)),
        Pieza::Engram => Some(("Gentleman-Programming/engram", None)),
        Pieza::I2pd => Some(("PurpleI2P/i2pd", None)),
        // Los publica en su página: lo mira quien busca su versión.
        Pieza::Ffmpeg => None,
        // No son programas.
        Pieza::Qwen4 | Pieza::Dflash2 => None,
    }
}

/// Cómo la nombran los avisos de NVD, si su nombre no es una palabra corriente.
const fn en_nvd(pieza: Pieza) -> Option<&'static str> {
    match pieza {
        Pieza::Amule => Some("aMule"),
        Pieza::Clamav => Some("ClamAV"),
        Pieza::SieteZip => Some("7-Zip"),
        Pieza::YtDlp => Some("yt-dlp"),
        Pieza::GalleryDl => Some("gallery-dl"),
        Pieza::Llama => Some("llama.cpp"),
        Pieza::Scummvm => Some("ScummVM"),
        Pieza::I2pd => Some("i2pd"),
        Pieza::Engram
        | Pieza::Mpv
        | Pieza::Deno
        | Pieza::Ffmpeg
        | Pieza::CuaDriver
        | Pieza::BloodBrowser
        | Pieza::Splash
        | Pieza::Qwen4
        | Pieza::Dflash2 => None,
    }
}

/// Los números de los avisos que hablan de ese programa, y no de otro que lo usa o se llama parecido.
fn los_que_nombran<'a>(dicho: &'a Value, nombre: &str) -> Vec<&'a str> {
    let todos = dicho["vulnerabilities"].as_array().into_iter().flatten();
    let suyos = todos.map(|v| &v["cve"]).filter(|c| {
        let que = c["descriptions"][0]["value"].as_str().unwrap_or_default();
        // El programa se dice al empezar: `yt-dlp-web-ui` es otro.
        que.match_indices(nombre)
            .take_while(|(i, _)| *i < 160)
            .any(|(i, _)| !que[i + nombre.len()..].starts_with(['-', '_']))
    });
    suyos.filter_map(|c| c["id"].as_str()).collect()
}

/// A quién alcanza un aviso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alcance {
    /// A la que se usa, no.
    No,
    /// A la que se usa, y a la nueva ya no.
    Arreglado,
    /// A las dos.
    SinArreglar,
    /// No está escrito con números de versión.
    NoSeEntiende,
}

fn alcance(aviso: &Value, paquete: Option<&str>, puesta: &str, nueva: &str) -> Alcance {
    let suyos = aviso["vulnerabilities"].as_array().into_iter().flatten();
    let suyos = suyos.filter(|v| paquete.is_none_or(|p| v["package"]["name"].as_str() == Some(p)));
    let mut peor = Alcance::No;
    for v in suyos {
        let rango = v["vulnerable_version_range"].as_str().unwrap_or_default();
        match (dentro(rango, puesta), dentro(rango, nueva)) {
            (Some(true), Some(true)) => return Alcance::SinArreglar,
            (Some(true), _) => peor = Alcance::Arreglado,
            (None, _) if peor == Alcance::No => peor = Alcance::NoSeEntiende,
            _ => {}
        }
    }
    peor
}

/// ¿Está esa versión en `>= 3.0.0, <= 3.1.0`? Nada, si no se entiende.
fn dentro(rango: &str, version: &str) -> Option<bool> {
    let cifras = |v: &str| {
        let mut n = numeros(v)?;
        // La 3.2 es la 3.2.0.
        n.resize(5, 0);
        Some(n)
    };
    let suya = cifras(version)?;
    let mut resto = rango.trim();
    let mut cumple = None;
    while !resto.is_empty() {
        let (signo, sigue) = ["<=", ">=", "<", ">", "="]
            .into_iter()
            .find_map(|s| Some((s, resto.strip_prefix(s)?.trim_start())))?;
        let fin = sigue
            .find(|c: char| c == ',' || c.is_whitespace())
            .unwrap_or(sigue.len());
        let otra = cifras(&sigue[..fin])?;
        let vale = match signo {
            "<=" => suya <= otra,
            ">=" => suya >= otra,
            "<" => suya < otra,
            ">" => suya > otra,
            _ => suya == otra,
        };
        cumple = Some(cumple.unwrap_or(true) && vale);
        resto = sigue[fin..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
    }
    cumple
}

/// La versión más alta de las que hay en una ficha.
fn la_mas_nueva(ficha: &Ficha) -> &str {
    let versiones = ficha.entregas.iter().map(|e| e.version.as_str());
    versiones
        .reduce(|a, b| if es_mayor(b, a) { b } else { a })
        .unwrap_or_default()
}

fn con_version(nombre: &str, version: &str) -> String {
    nombre
        .replace("{v}", version)
        .replace("{c}", &version.replace('.', ""))
}

fn archivo(publicacion: &Value, nombre: &str) -> Option<Parte> {
    let todos = publicacion["assets"].as_array()?;
    todos
        .iter()
        .find(|a| a["name"].as_str() == Some(nombre))
        .and_then(parte_de)
}

/// Un archivo de una publicación de GitHub, que da su huella.
fn parte_de(archivo: &Value) -> Option<Parte> {
    Some(Parte {
        url: archivo["browser_download_url"].as_str()?.to_owned(),
        bytes: archivo["size"].as_u64()?,
        sha256: archivo["digest"]
            .as_str()?
            .strip_prefix("sha256:")?
            .to_owned(),
    })
}

/// ¿Tiene la página de seguridad de ffmpeg un apartado para esa versión o para su serie? Sin él, que no diga nada de ella no
/// significa que no arregle nada: aún no lo han escrito.
fn habla_de(pagina: &str, version: &str) -> bool {
    let serie: Vec<&str> = version.split('.').take(2).collect();
    pagina.contains(&format!("<h2>FFmpeg {}</h2>", serie.join(".")))
        || arregla_algo(pagina, version)
}

/// Solo están las versiones que arreglan algo.
fn arregla_algo(pagina: &str, version: &str) -> bool {
    pagina.contains(&format!("<h3>{version}</h3>"))
}

fn es_de_seguridad(notas: &str) -> bool {
    let notas = notas.to_lowercase();
    DE_SEGURIDAD.iter().any(|s| notas.contains(s))
}

/// Al revés que [`segundos`]: `2026-12-22T00:00:00.000`, el día y nada más.
fn fecha(segundos: u64) -> Option<String> {
    let dia = i64::try_from(segundos / UN_DIA).ok()?;
    // De días a fecha, con el año empezando en marzo.
    let z = dia + 719_468;
    let (era, d) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let ano = (d - d / 1_460 + d / 36_524 - d / 146_096) / 365;
    let del_ano = d - (365 * ano + ano / 4 - ano / 100);
    let m = (5 * del_ano + 2) / 153;
    let (dia, mes) = (
        del_ano - (153 * m + 2) / 5 + 1,
        if m < 10 { m + 3 } else { m - 9 },
    );
    let ano = ano + era * 400 + i64::from(mes <= 2);
    Some(format!("{ano:04}-{mes:02}-{dia:02}T00:00:00.000"))
}

/// Segundos desde 1970 de `2026-12-22T10:20:30Z`. Sobra con el minuto.
fn segundos(fecha: &str) -> Option<u64> {
    let (dia, hora) = fecha.split_once('T')?;
    let mut d = dia.split('-').map(str::parse::<u32>);
    let (año, mes, dia) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut h = hora.split(':').map(str::parse::<u64>);
    let (hora, minuto) = (h.next()?.ok()?, h.next()?.ok()?);
    let dias = undaload_sistema::calendario::dias(i64::from(año), mes, dia);
    Some(u64::try_from(dias).ok()? * UN_DIA + hora * 3_600 + minuto * 60)
}

/// El macOS más antiguo con el que arranca un programa, según él mismo.
fn minimo_de(programa: &Path) -> Option<VersionMac> {
    let salida = Command::new("/usr/bin/vtool")
        .arg("-show-build")
        .arg(programa)
        .output()
        .ok()?;
    minimo_en(&String::from_utf8_lossy(&salida.stdout))
}

/// Lee lo que dice `vtool`. En los programas de ahora es `minos`, y `version` es la del compilador; en los antiguos, el
/// macOS es `version`.
fn minimo_en(dicho: &str) -> Option<VersionMac> {
    let mut antiguo = false;
    let mut minimo = None;
    for linea in dicho.lines() {
        let mut palabras = linea.split_whitespace();
        let (Some(que), Some(valor)) = (palabras.next(), palabras.next()) else {
            continue;
        };
        match que {
            "cmd" => antiguo = valor == "LC_VERSION_MIN_MACOSX",
            "minos" => minimo = minimo.max(VersionMac::parsear(valor)),
            "version" if antiguo => minimo = minimo.max(VersionMac::parsear(valor)),
            _ => {}
        }
    }
    minimo
}

/// El Mac en el que se prueba una entrega: este, haciendo de Intel si hace falta.
fn mac_para(entrega: &Entrega) -> Resultado<SistemaMac> {
    let este = SistemaMac::detectar().ok_or("no se sabe qué macOS es este")?;
    if entrega.procesador.as_deref() != Some("x86_64") {
        return Ok(este);
    }
    if undaload_sistema::abre_los_de_intel() {
        Ok(SistemaMac::nuevo(este.version, Arquitectura::X86_64))
    } else {
        Err("sin Rosetta no se puede probar en Intel".to_owned())
    }
}

/// Con lo que se comprueban los sellos de Sigstore. Se baja al usarlo, con su huella.
const COSIGN: (&str, &str) = (
    "https://github.com/sigstore/cosign/releases/download/v3.1.7/cosign-darwin-arm64",
    "b631fe3891235e5359c0564b789b958862b36cb16ef476954caac7e57c150522",
);

fn bajar(url: &str, a: &Path) -> Resultado {
    let hecho = Command::new("/usr/bin/curl")
        .args(["-fsSL", "-o"])
        .arg(a)
        .arg(url)
        .status();
    if hecho.is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(format!("no se puede bajar {url}"))
    }
}

/// Pone `cosign` en esa carpeta, si es el que tiene que ser.
fn cosign_en(carpeta: &Path) -> Resultado<PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let programa = carpeta.join("cosign");
    bajar(COSIGN.0, &programa)?;
    let salida = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(&programa)
        .output()
        .map_err(|e| format!("shasum: {e}"))?;
    if !String::from_utf8_lossy(&salida.stdout).starts_with(COSIGN.1) {
        let _ = std::fs::remove_file(&programa);
        return Err("cosign no es el que tiene que ser".to_owned());
    }
    std::fs::set_permissions(&programa, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    Ok(programa)
}

/// Comprueba con GitHub, o con Sigstore, que un archivo lo hizo su autor, cuando él lo sella.
fn comprobar_sello(pieza: Pieza, version: &str, url: &str, archivo: &Path) -> Resultado {
    let Some(sello) = sello(pieza) else {
        return Ok(());
    };
    let mut orden = Command::new("gh");
    match sello {
        Sello::Sigstore { receta, etiqueta } => {
            let carpeta = archivo.parent().ok_or("falta su carpeta")?;
            let suyo = archivo.with_extension("sigstore.json");
            bajar(&format!("{url}.sigstore.json"), &suyo)?;
            orden = Command::new(cosign_en(carpeta)?);
            // Lo suyo, en la carpeta de trabajo.
            orden.env("HOME", carpeta);
            orden.args(["verify-blob", "--bundle"]).arg(suyo);
            orden.args([
                "--certificate-identity",
                &format!("{receta}@refs/tags/{etiqueta}{version}"),
                "--certificate-oidc-issuer",
                "https://token.actions.githubusercontent.com",
            ]);
            orden.arg(archivo)
        }
        Sello::Publicacion(repositorio) => {
            let etiqueta = if pieza == Pieza::Deno {
                format!("v{version}")
            } else {
                version.to_owned()
            };
            orden
                .args(["release", "verify-asset", &etiqueta])
                .arg(archivo);
            orden.args(["--repo", repositorio])
        }
        Sello::Origen(repositorio) => {
            orden.args(["attestation", "verify"]).arg(archivo);
            orden.args(["--repo", repositorio])
        }
    };
    let salida = orden
        .output()
        .map_err(|e| format!("al mirar el sello: {e}"))?;
    if salida.status.success() {
        Ok(())
    } else {
        Err(format!(
            "el sello de su autor no vale: {}",
            String::from_utf8_lossy(&salida.stderr).trim()
        ))
    }
}

/// Baja una entrega, comprueba de quién es y la hace trabajar. Apunta en ella desde qué macOS vale.
async fn probar(pieza: Pieza, entrega: &mut Entrega, trabajo: &Path) -> Resultado {
    if matches!(pieza, Pieza::Qwen4 | Pieza::Dflash2) {
        return Ok(());
    }
    let mac = mac_para(entrega)?;
    let _ = std::fs::remove_dir_all(trabajo);
    std::fs::create_dir_all(trabajo).map_err(|e| e.to_string())?;
    if sello(pieza).is_some() {
        let paquete = trabajo.join(
            entrega.partes[0]
                .url
                .rsplit('/')
                .next()
                .unwrap_or("paquete"),
        );
        let url = &entrega.partes[0].url;
        bajar(url, &paquete)?;
        comprobar_sello(pieza, &entrega.version, url, &paquete)?;
        let _ = std::fs::remove_file(paquete);
    }
    let programa: PathBuf = match pieza {
        Pieza::Splash | Pieza::Llama => {
            let motor = if pieza == Pieza::Splash {
                Motor::Splash
            } else {
                Motor::Llama
            };
            let red = Red::nueva(|c| Ok((c.build()?, Box::pin(std::future::pending()))));
            motores::ensayar(motor, entrega, trabajo, &red).await?
        }
        _ => {
            let gestor = GestorComponentes::nuevo(trabajo)
                .solo_en_carpeta(true)
                .con_sistema(mac);
            let hecho = gestor.ensayar(pieza, entrega).await;
            hecho.map_err(undaload_engines::fallos::en_frase)?
        }
    };
    let minimo = minimo_de(&programa).ok_or("no se sabe desde qué macOS vale")?;
    entrega.macos = Some(minimo.to_string());
    let _ = std::fs::remove_dir_all(trabajo);
    Ok(())
}

/// Lo que se prepara para una pieza, y cómo se cuenta.
async fn preparar_una(
    buscador: &Buscador,
    pieza: Pieza,
    habia: Option<&Ficha>,
    ya: bool,
    trabajo: &Path,
) -> Resultado<Option<(Ficha, String)>> {
    let mut hallada = buscador.buscar(pieza, habia).await?;
    let puesta = habia.map(|f| la_mas_nueva(f).to_owned());
    if let (Some(suya), Some(f)) = (&puesta, habia) {
        hallada.seguridad |= buscador
            .arregla_un_aviso(pieza, suya, &hallada.version, f.desde)
            .await;
        buscador.contar_los_de_nvd(pieza, f.desde).await;
    }
    let mismas = |f: &Ficha| {
        hallada
            .entregas
            .iter()
            .all(|e| f.entregas.iter().any(|v| v.huella() == e.huella()))
    };
    let anterior = puesta
        .as_deref()
        .is_some_and(|p| es_mayor(p, &hallada.version));
    if anterior || habia.is_some_and(mismas) {
        return Ok(None);
    }
    let corre_prisa = hallada.seguridad || ya;
    let reciente = ahora().saturating_sub(hallada.publicada) < REPOSO;
    let hace_poco = DE_MES_EN_MES.contains(&pieza)
        && habia.is_some_and(|f| ahora().saturating_sub(f.desde) < UN_MES);
    if !corre_prisa && (reciente || hace_poco) {
        return Ok(None);
    }
    let mut entregas = Vec::new();
    let mut fuera = Vec::new();
    for mut entrega in hallada.entregas {
        match probar(pieza, &mut entrega, trabajo).await {
            Ok(()) => entregas.push(entrega),
            Err(e) => fuera.push(format!(
                "{}: {e}",
                entrega.procesador.as_deref().unwrap_or("todos")
            )),
        }
    }
    if entregas.is_empty() {
        return Err(format!(
            "la {} no vale: {}",
            hallada.version,
            fuera.join("; ")
        ));
    }
    // Los Mac a los que la nueva no llega se quedan con la que ya valía.
    for vieja in habia.into_iter().flat_map(|f| &f.entregas) {
        let cubierta = entregas.iter().any(|n| {
            let minimo = |e: &Entrega| e.macos.as_deref().and_then(VersionMac::parsear);
            (n.procesador.is_none() || n.procesador == vieja.procesador)
                && minimo(n) <= minimo(vieja)
        });
        if !cubierta {
            entregas.push(vieja.clone());
        }
    }
    let que = match &puesta {
        Some(p) if *p == hallada.version => {
            format!("{} {p}: cambia una de sus partes", pieza.nombre())
        }
        Some(p) => format!("{} pasa de la {p} a la {}", pieza.nombre(), hallada.version),
        None => format!("{} {}, por primera vez", pieza.nombre(), hallada.version),
    };
    let por_que = if hallada.seguridad {
        ". ARREGLA UN FALLO DE SEGURIDAD"
    } else {
        ""
    };
    let falta = if fuera.is_empty() {
        String::new()
    } else {
        format!(". No se incluye en {}", fuera.join("; "))
    };
    let ficha = Ficha {
        aviso: if hallada.seguridad {
            Aviso::Seguridad
        } else {
            Aviso::Ninguno
        },
        retiradas: habia.map(|f| f.retiradas.clone()).unwrap_or_default(),
        desde: ahora(),
        entregas,
    };
    Ok(Some((
        ficha,
        format!("{que}{por_que}. Probada: funciona{falta}."),
    )))
}

fn leer(ruta: &Path) -> Resultado<Lista> {
    match std::fs::read(ruta) {
        Ok(datos) => serde_json::from_slice(&datos).map_err(|e| format!("{}: {e}", ruta.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Lista {
            numero: 0,
            fecha: 0,
            piezas: BTreeMap::new(),
            repetidores: Vec::new(),
        }),
        Err(e) => Err(format!("{}: {e}", ruta.display())),
    }
}

/// Lo que ya valía: lo de la lista anterior o, si no estaba, lo que trae la app.
fn lo_que_habia(lista: &Lista, pieza: Pieza) -> Option<Ficha> {
    if let Some(ficha) = lista.ficha(pieza) {
        return Some(ficha.clone());
    }
    let entregas = de_la_app(pieza);
    (!entregas.is_empty()).then(|| Ficha {
        entregas,
        ..Ficha::default()
    })
}

/// Lo que trae escrito la app de una pieza.
fn de_la_app(pieza: Pieza) -> Vec<Entrega> {
    match pieza {
        Pieza::Splash => vec![motores::de_fabrica(Motor::Splash)],
        Pieza::Llama => vec![motores::de_fabrica(Motor::Llama)],
        Pieza::Qwen4 | Pieza::Dflash2 => revisiones::de_fabrica(pieza).into_iter().collect(),
        _ => GestorComponentes::entregas_de_fabrica(pieza),
    }
}

/// Deja en `carpeta/nueva` la lista siguiente y su resumen, y dice si hay algo que publicar. `ya` son las que no
/// esperan.
///
/// # Errors
/// Si no se puede escribir. Lo que falle con una pieza se cuenta y no impide las demás.
pub fn preparar(carpeta: &Path, solo: &[Pieza], ya: bool) -> Resultado<bool> {
    let corredor = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    corredor.block_on(async {
        let anterior = leer(&carpeta.join("lista.json"))?;
        let nueva = carpeta.join("nueva");
        let _ = std::fs::remove_dir_all(&nueva);
        std::fs::create_dir_all(&nueva).map_err(|e| e.to_string())?;
        let trabajo = std::env::temp_dir().join(format!("undaload-piezas-{}", std::process::id()));
        let buscador = Buscador::nuevo()?;
        let mut lista = anterior.clone();
        let (mut cambian, mut fallan) = (Vec::new(), Vec::new());
        for pieza in Pieza::TODAS {
            if !solo.is_empty() && !solo.contains(&pieza) {
                continue;
            }
            eprintln!("Mirando {}…", pieza.nombre());
            let habia = lo_que_habia(&anterior, pieza);
            match preparar_una(&buscador, pieza, habia.as_ref(), ya, &trabajo).await {
                Ok(Some((ficha, dicho))) => {
                    lista.piezas.insert(pieza.id().to_owned(), ficha);
                    cambian.push(dicho);
                }
                Ok(None) => {}
                Err(e) => fallan.push(format!("{} se queda como está: {e}.", pieza.nombre())),
            }
        }
        let _ = std::fs::remove_dir_all(&trabajo);
        // Lo que corre prisa, arriba.
        cambian.sort_by_key(|c| !c.contains("SEGURIDAD"));
        let hay = !cambian.is_empty();
        cambian.extend(fallan);
        let avisos = std::mem::take(
            &mut *buscador
                .avisos
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        // También sin nada que publicar: es lo que lee quien vigila.
        std::fs::write(carpeta.join("avisos.txt"), avisos.join("\n"))
            .map_err(|e| format!("avisos.txt: {e}"))?;
        cambian.extend(avisos);
        if hay {
            dejar(&nueva, lista, anterior.numero, &cambian)?;
        }
        for linea in &cambian {
            println!("{linea}");
        }
        Ok(hay)
    })
}

/// La primera de todas: lo mismo que ya trae la app, sin buscar ni probar nada. Así hay una lista publicada y firmada
/// desde el primer día, y la siguiente se ve que es posterior.
///
/// # Errors
/// Si ya hay una lista, o no se puede escribir.
pub fn primera(carpeta: &Path) -> Resultado {
    let anterior = leer(&carpeta.join("lista.json"))?;
    if anterior.numero > 0 {
        return Err(format!(
            "ya hay una lista, la {}: la primera solo se hace una vez",
            anterior.numero
        ));
    }
    let nueva = carpeta.join("nueva");
    let _ = std::fs::remove_dir_all(&nueva);
    std::fs::create_dir_all(&nueva).map_err(|e| e.to_string())?;
    let lista = de_fabrica();
    let dicho = format!(
        "La primera lista: {} programas, los mismos que ya lleva la app.",
        lista.piezas.len()
    );
    println!("{dicho}");
    dejar(&nueva, lista, 0, &[dicho])
}

/// Todo lo que trae escrito la app.
fn de_fabrica() -> Lista {
    let vacia = Lista {
        numero: 0,
        fecha: 0,
        piezas: BTreeMap::new(),
        repetidores: Vec::new(),
    };
    let piezas = Pieza::TODAS
        .into_iter()
        .filter_map(|p| Some((p.id().to_owned(), lo_que_habia(&vacia, p)?)))
        .collect();
    Lista { piezas, ..vacia }
}

/// Retira una versión que ha salido mala: quien la tenga vuelve a la que haya en la lista.
///
/// # Errors
/// Si esa pieza no está en la lista o su versión es justo la que recomienda.
pub fn retirar(carpeta: &Path, pieza: Pieza, version: &str) -> Resultado {
    let anterior = leer(&carpeta.join("lista.json"))?;
    let mut ficha =
        lo_que_habia(&anterior, pieza).ok_or("de esa pieza no hay ninguna versión en la lista")?;
    ficha.entregas.retain(|e| e.version != version);
    if ficha.entregas.is_empty() {
        // Se vuelve a la que trae la app, si no es la misma.
        ficha.entregas = de_la_app(pieza);
        ficha.entregas.retain(|e| e.version != version);
    }
    if ficha.entregas.is_empty() {
        return Err("no hay otra versión a la que volver: prepara antes una buena".to_owned());
    }
    if !ficha.retiradas.iter().any(|v| v == version) {
        ficha.retiradas.push(version.to_owned());
    }
    ficha.desde = ahora();
    let queda = ficha.entregas[0].version.clone();
    let mut lista = anterior.clone();
    lista.piezas.insert(pieza.id().to_owned(), ficha);
    let nueva = carpeta.join("nueva");
    std::fs::create_dir_all(&nueva).map_err(|e| e.to_string())?;
    let dicho = format!(
        "{}: se retira la {version}. Quien la tenga vuelve a la {queda}.",
        pieza.nombre()
    );
    println!("{dicho}");
    dejar(&nueva, lista, anterior.numero, &[dicho])
}

fn dejar(nueva: &Path, mut lista: Lista, numero: u64, resumen: &[String]) -> Resultado {
    lista.numero = numero + 1;
    lista.fecha = ahora();
    // Lo mismo que le exigirá la app.
    lista.revisar().map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&lista).map_err(|e| e.to_string())?;
    let escribir = |nombre: &str, texto: &str| {
        std::fs::write(nueva.join(nombre), texto).map_err(|e| format!("{nombre}: {e}"))
    };
    escribir("lista.json", &json)?;
    escribir("resumen.txt", &(resumen.join("\n") + "\n"))
}

/// Firma la lista preparada y comprueba que la app la aceptaría.
///
/// # Errors
/// Si no hay ninguna preparada o la app no la aceptaría.
pub fn firmar(carpeta: &Path, clave: &[u8; 32], publicas: &[[u8; 32]]) -> Resultado {
    let nueva = carpeta.join("nueva");
    let json = std::fs::read_to_string(nueva.join("lista.json"))
        .map_err(|e| format!("no hay ninguna lista preparada: {e}"))?;
    let firma = rune_update::trust::sign_message(clave, &piezas::mensaje(&json));
    let sellada = Lista::sellar(&json, &firma);
    Lista::abrir(&sellada, publicas).map_err(|e| format!("la app no la aceptaría: {e}"))?;
    std::fs::write(nueva.join(piezas::ARCHIVO), sellada).map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_reconoce_lo_que_arregla_un_fallo_de_seguridad() {
        assert!(es_de_seguridad(
            "- Some bugs and vulnerabilities were fixed."
        ));
        assert!(es_de_seguridad("Fixes CVE-2026-156405"));
        assert!(!es_de_seguridad(
            "- fix: keep cache and lockfile keys stable"
        ));
    }

    /// Los rangos, tal como los escriben aMule, Deno, yt-dlp, cua y llama.cpp.
    #[test]
    fn se_sabe_a_que_versiones_alcanza_un_aviso() {
        for (rango, version, esta) in [
            ("<= 3.1.0", "3.1.0", Some(true)),
            ("<= 3.1.0", "3.2.0", Some(false)),
            (">= 3.0.0, <= 3.1.0", "3.0.1", Some(true)),
            (">= 3.0.0, <= 3.1.0", "2.9.0", Some(false)),
            ("> 1.46.0 <= 2.1.6", "2.1.6", Some(true)),
            (">=2023.06.21, <2026.02.21", "2026.12.12", Some(false)),
            ("<2026.06.09", "2026.6.8", Some(true)),
            ("< 3.2", "3.2.0", Some(false)),
            ("= 3.1.0", "3.1", Some(true)),
            ("<= b8145", "b13792", Some(false)),
            ("All versions before patch", "b13792", None),
            ("b2715", "b2715", None),
            ("", "1.0", None),
        ] {
            assert_eq!(dentro(rango, version), esta, "{rango} · {version}");
        }
    }

    #[test]
    fn un_aviso_corre_prisa_si_alcanza_a_la_puesta_y_la_nueva_lo_arregla() {
        let aviso = |paquete: &str, rango: &str| {
            serde_json::json!({ "vulnerabilities": [
                { "package": { "name": paquete }, "vulnerable_version_range": rango }
            ] })
        };
        let de = |a: &Value| alcance(a, Some("cua-driver"), "0.36.0", "0.37.0");
        assert_eq!(de(&aviso("cua-driver", "< 0.37.0")), Alcance::Arreglado);
        assert_eq!(de(&aviso("cua-driver", "<= 0.37.0")), Alcance::SinArreglar);
        assert_eq!(de(&aviso("cua-driver", "< 0.36.0")), Alcance::No);
        assert_eq!(
            de(&aviso("cua-driver", "casi todas")),
            Alcance::NoSeEntiende
        );
        // El de otro programa del mismo autor no cuenta.
        assert_eq!(de(&aviso("cua-agent", "< 9.0.0")), Alcance::No);
    }

    /// Con la 9.1 recién salida, la página acababa en la 9.0 y nadie se enteraba de que no se sabía.
    #[test]
    fn sin_apartado_de_ffmpeg_se_sabe_que_no_se_sabe() {
        let pagina = "<h2>FFmpeg git master</h2><h2>FFmpeg 9.0</h2><h3>9.0</h3><h2>FFmpeg 8.1</h2><h3>8.1.2</h3>";
        for (version, habla, arregla) in [
            ("9.1", false, false),
            ("9.0", true, true),
            // De su serie sí se habla: si no está, es que no arregla nada.
            ("9.0.1", true, false),
            ("8.1.2", true, true),
            ("9", false, false),
        ] {
            assert_eq!(habla_de(pagina, version), habla, "{version}");
            assert_eq!(arregla_algo(pagina, version), arregla, "{version}");
        }
    }

    #[test]
    fn el_macos_minimo_no_es_la_version_del_compilador() {
        let nuevo = "Load command 10\n      cmd LC_BUILD_VERSION\n platform MACOS\n    minos 12.0\n      sdk 26.0\n   \
                     ntools 1\n     tool LD\n  version 1167.5\n";
        assert_eq!(minimo_en(nuevo), Some(VersionMac::nueva(12, 0, 0)));
        let antiguo =
            "Load command 9\n      cmd LC_VERSION_MIN_MACOSX\n  version 10.13\n      sdk 11.3\n";
        assert_eq!(minimo_en(antiguo), Some(VersionMac::nueva(10, 13, 0)));
        // Uno para los dos procesadores: vale desde el más exigente.
        assert_eq!(
            minimo_en(&format!("{antiguo}{nuevo}")),
            Some(VersionMac::nueva(12, 0, 0))
        );
        assert_eq!(minimo_en("nada"), None);
    }

    #[test]
    fn la_primera_lista_es_lo_que_lleva_la_app_y_solo_se_hace_una_vez() {
        let carpeta = std::env::temp_dir().join(format!("undaload-primera-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let par = rune_update::packaging::manifest::generate_keypair().expect("clave");
        primera(&carpeta).expect("se prepara");
        firmar(&carpeta, par.secret_key(), &[par.public_key]).expect("se firma");
        let sellada =
            std::fs::read_to_string(carpeta.join("nueva").join(piezas::ARCHIVO)).expect("lista");
        let lista = Lista::abrir(&sellada, &[par.public_key]).expect("la app la acepta");
        assert_eq!(lista.numero, 1);
        for pieza in Pieza::TODAS {
            let suyas = lista.ficha(pieza).map(|f| f.entregas.clone());
            let de_la_app = lo_que_habia(&de_fabrica(), pieza).map(|f| f.entregas);
            assert_eq!(suyas, de_la_app, "{}", pieza.id());
        }
        assert!(lista.piezas.len() >= 11, "{:?}", lista.piezas.keys());

        // Publicada, la siguiente sale de ella.
        std::fs::rename(carpeta.join("nueva/lista.json"), carpeta.join("lista.json"))
            .expect("se guarda");
        assert!(primera(&carpeta).is_err());
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn de_nvd_solo_cuentan_los_del_programa() {
        let uno = |id: &str, que: &str| serde_json::json!({ "cve": { "id": id, "descriptions": [{ "lang": "en", "value": que }] } });
        let dicho = serde_json::json!({ "vulnerabilities": [
            uno("CVE-1", "llama.cpp through b13656 contains a heap out-of-bounds read"),
            uno("CVE-2", "A flaw has been found in ggml-org llama.cpp up to 0.7.0."),
            uno("CVE-3", "Otro programa, que por dentro usa una cosa bien distinta y lo cuenta con calma y con muchas palabras \
                          antes de llegar a decir, casi al final del todo, que también lleva dentro llama.cpp"),
        ] });
        assert_eq!(los_que_nombran(&dicho, "llama.cpp"), ["CVE-1", "CVE-2"]);
        let dicho =
            serde_json::json!({ "vulnerabilities": [uno("CVE-4", "yt-dlp-web-ui through 4.0.0")] });
        assert!(los_que_nombran(&dicho, "yt-dlp").is_empty());
    }

    #[test]
    fn las_fechas_van_y_vuelven() {
        for dia in [
            "1970-01-01",
            "2024-02-29",
            "2026-12-29",
            "2027-03-01",
            "2100-02-28",
        ] {
            let entera = format!("{dia}T00:00:00.000");
            let suyos = segundos(&format!("{dia}T00:00:00Z")).expect("se entiende");
            assert_eq!(fecha(suyos).as_deref(), Some(entera.as_str()));
        }
    }

    #[test]
    fn las_fechas_de_github_se_entienden() {
        assert_eq!(segundos("1970-01-02T01:02:03Z"), Some(UN_DIA + 3_720));
        assert_eq!(segundos("ayer"), None);
    }

    #[test]
    fn lo_que_se_firma_lo_acepta_la_app_y_una_retirada_deja_otra() {
        let carpeta = std::env::temp_dir().join(format!("undaload-lista-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let par = rune_update::packaging::manifest::generate_keypair().expect("clave");
        let firmar = || firmar(&carpeta, par.secret_key(), &[par.public_key]);
        assert!(firmar().is_err(), "no hay nada preparado");

        let mut buena = GestorComponentes::entregas_de_fabrica(Pieza::Deno).remove(0);
        let vieja = buena.version.clone();
        buena.version = "99.0.0".to_owned();
        let ficha = Ficha {
            entregas: vec![buena],
            ..Ficha::default()
        };
        let lista = Lista {
            numero: 7,
            fecha: 0,
            piezas: BTreeMap::from([("deno".to_owned(), ficha)]),
            repetidores: Vec::new(),
        };
        let json = serde_json::to_string(&lista).expect("json");
        std::fs::write(carpeta.join("lista.json"), json).expect("lista");
        retirar(&carpeta, Pieza::Deno, "99.0.0").expect("se retira");
        firmar().expect("se firma");
        let sellada =
            std::fs::read_to_string(carpeta.join("nueva").join(piezas::ARCHIVO)).expect("lista");
        let l = Lista::abrir(&sellada, &[par.public_key]).expect("la app la acepta");
        let deno = l.ficha(Pieza::Deno).expect("deno");
        assert_eq!(
            (l.numero, deno.retiradas.as_slice()),
            (8, &["99.0.0".to_owned()][..])
        );
        assert_eq!(deno.entregas[0].version, vieja);
        std::fs::remove_dir_all(carpeta).expect("limpio");
    }
}
