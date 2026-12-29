//! Pasar a texto lo que se dice en un vídeo y traducir un trozo, con lo que trae macOS y sin salir de este Mac.
//!
//! Lo hace `undaload-lengua`, un programa pequeño que va dentro de la app (`macos/lengua/Lengua.swift`): esas
//! funciones solo se pueden llamar desde Swift y solo las hay desde macOS 26. Va encerrado: sin red, sin escribir
//! nada y sin ver los archivos de la persona. Del vídeo solo le llegan muestras de sonido, que saca el conversor.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::Command;

use undaload_sistema::caja::Alcance;

use crate::Result;
use crate::convertir::encerrado_con;
use crate::procesos::Testigo;

/// Desde qué macOS se puede.
const DESDE: u32 = 26;
/// Lo que se espera a una traducción: la primera carga los modelos.
const PLAZO_TRADUCIR: Duration = Duration::from_secs(40);
const PLAZO_IDIOMAS: Duration = Duration::from_secs(20);
/// Sin que se oiga nada nuevo en este rato, se ha quedado parado.
const SIN_NADA: Duration = Duration::from_secs(120);
/// Letras que se traducen de una vez.
pub const MAX_TRADUCIR: usize = 5_000;
/// Lo que mide como mucho una respuesta.
const MAX_LINEA: u64 = 4 * 1024 * 1024;
/// Frases que se guardan: con más, no es un vídeo.
const MAX_FRASES: usize = 40_000;

const REGLAS: &str = "(version 1)(allow default)(deny network*)(deny file-write*)\
    (allow file-write-data (literal \"/dev/null\"))(deny process-fork)\
    (deny appleevent-send)(deny lsopen)(deny job-creation)\
    (deny file-read-data (subpath (param \"CASA\")))(allow file-read* (literal (param \"PROGRAMA\")))";

/// El programa que oye y traduce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lengua(PathBuf);

/// Los idiomas que la persona ya tiene puestos en macOS, con sus códigos.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Idiomas {
    /// De los que se puede pasar a texto lo que se dice: «es_ES».
    pub oye: Vec<String>,
    /// Entre los que se traduce, estén bajados o no: «es», «zh-TW».
    pub traduce: Vec<String>,
}

impl Idiomas {
    /// El que oye `idioma`, dicho en dos letras: de los de la persona si alguno lo es, y si no el primero.
    #[must_use]
    pub fn el_que_oye(&self, idioma: &str, mios: &[String]) -> Option<&str> {
        let raiz = |c: &str| c.split(['-', '_']).next().map(str::to_lowercase);
        let suyos = || {
            let suyo = |c: &&String| raiz(c).as_deref() == Some(idioma);
            self.oye.iter().filter(suyo)
        };
        mios.iter()
            .map(|m| m.replace('-', "_"))
            .find_map(|m| suyos().find(|c| c.eq_ignore_ascii_case(&m)))
            .or_else(|| {
                // «es_ES» y «pt_PT» antes que los de otro país.
                suyos().find(|c| c.eq_ignore_ascii_case(&format!("{idioma}_{idioma}")))
            })
            .or_else(|| suyos().find(|c| *c == "en_US"))
            .or_else(|| suyos().next())
            .map(String::as_str)
    }
}

/// Por qué no se ha podido traducir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoTraduce {
    /// Ya está en ese idioma.
    Igual,
    /// No se sabe en qué idioma está.
    NoSeSabe,
    /// macOS sabe, pero la persona no ha bajado ese idioma.
    Falta(String),
    /// macOS no traduce ese idioma.
    NoSabe(String),
    /// Otra cosa, que va al diario.
    Fallo(String),
}

/// Un trozo traducido.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Traducido {
    /// De qué idioma.
    pub de: String,
    pub texto: String,
}

#[derive(Debug, Default, Deserialize)]
struct Oido {
    #[serde(default)]
    hasta: f64,
    #[serde(default)]
    palabras: Vec<Palabra>,
    fallo: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Palabra {
    de: f64,
    a: f64,
    texto: String,
}

/// Una frase, y desde cuándo hasta cuándo se dice.
#[derive(Clone, Debug, PartialEq)]
pub struct Frase {
    pub de: f64,
    pub a: f64,
    pub texto: String,
}

impl Lengua {
    /// El que va dentro de la app, si este macOS puede con él.
    #[must_use]
    pub fn de_la_app() -> Option<Self> {
        static SUYO: OnceLock<Option<Lengua>> = OnceLock::new();
        SUYO.get_or_init(|| {
            let suyo = std::env::current_exe()
                .ok()?
                .with_file_name("undaload-lengua");
            // Primero el archivo: preguntar por la versión lanza un programa.
            let vale = suyo.is_file() && undaload_sistema::detectar_version()?.mayor >= DESDE;
            vale.then_some(Self(suyo))
        })
        .clone()
    }

    /// Uno que está en otro sitio: el que compilan las pruebas.
    #[must_use]
    pub fn en(programa: PathBuf) -> Self {
        Self(programa)
    }

    fn orden(&self, argumentos: &[&str]) -> Result<Command> {
        let casa = std::env::var_os("HOME").ok_or("no se sabe cuál es tu carpeta")?;
        let parametro = |nombre: &str, ruta: &Path| {
            let mut p = std::ffi::OsString::from(format!("{nombre}="));
            p.push(ruta);
            p
        };
        let programa = self.0.canonicalize()?;
        let mut orden = Command::new("/usr/bin/sandbox-exec");
        orden
            .arg("-D")
            .arg(parametro("CASA", &Path::new(&casa).canonicalize()?))
            .arg("-D")
            .arg(parametro("PROGRAMA", &programa))
            .arg("-p")
            .arg([REGLAS, &Alcance::Oye.reglas()].concat())
            .arg(&programa)
            .args(argumentos)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        Ok(orden)
    }

    /// Le da un texto y espera a que conteste.
    async fn preguntar(
        &self,
        argumentos: &[&str],
        texto: &str,
        plazo: Duration,
    ) -> Result<Vec<u8>> {
        let mut proceso = self.orden(argumentos)?.stdin(Stdio::piped()).spawn()?;
        let _testigo = proceso.id().and_then(|p| Testigo::de(p, false).ok());
        let (mut entrada, salida) = (
            proceso.stdin.take().ok_or("no se le puede hablar")?,
            proceso.stdout.take().ok_or("no se le puede oír")?,
        );
        let contesta = async {
            entrada.write_all(texto.as_bytes()).await?;
            drop(entrada);
            let mut dicho = Vec::new();
            salida.take(MAX_LINEA).read_to_end(&mut dicho).await?;
            Ok::<_, std::io::Error>(dicho)
        };
        Ok(tokio::time::timeout(plazo, contesta)
            .await
            .map_err(|_| "macOS tarda demasiado en contestar")??)
    }

    /// Los idiomas que hay puestos.
    ///
    /// # Errors
    /// Si no se puede preguntar.
    pub async fn idiomas(&self) -> Result<Idiomas> {
        let dicho = self.preguntar(&["idiomas"], "", PLAZO_IDIOMAS).await?;
        Ok(serde_json::from_slice(&dicho)?)
    }

    /// Traduce un trozo al idioma `a`. `parece` es el del libro, por si el trozo es tan corto que no se sabe.
    ///
    /// # Errors
    /// Por qué no se ha podido.
    pub async fn traducir(
        &self,
        texto: &str,
        a: &str,
        parece: Option<&str>,
    ) -> std::result::Result<Traducido, NoTraduce> {
        #[derive(Deserialize)]
        struct Fallo {
            fallo: String,
        }
        let corto: String = texto.trim().chars().take(MAX_TRADUCIR).collect();
        let argumentos: Vec<&str> = ["traducir", a].into_iter().chain(parece).collect();
        let dicho = self
            .preguntar(&argumentos, &corto, PLAZO_TRADUCIR)
            .await
            .map_err(|e| NoTraduce::Fallo(e.to_string()))?;
        if let Ok(bien) = serde_json::from_slice(&dicho) {
            return Ok(bien);
        }
        let fallo =
            serde_json::from_slice::<Fallo>(&dicho).map_or_else(|e| e.to_string(), |f| f.fallo);
        Err(match fallo.split_once(':') {
            Some(("falta", cual)) => NoTraduce::Falta(cual.to_owned()),
            Some(("no", cual)) => NoTraduce::NoSabe(cual.to_owned()),
            _ if fallo == "igual" => NoTraduce::Igual,
            _ if fallo == "idioma" => NoTraduce::NoSeSabe,
            _ => NoTraduce::Fallo(fallo),
        })
    }

    /// Pasa a texto lo que se dice en `archivo`, en ese `idioma` de los que oye. `flujo` es la pista, por su número
    /// dentro del archivo; `va` cuenta por qué segundo se va.
    ///
    /// # Errors
    /// Si no se puede leer, macOS no puede con ese idioma o se queda parado.
    pub async fn escuchar(
        &self,
        ffmpeg: &Path,
        archivo: &Path,
        flujo: Option<u32>,
        idioma: &str,
        va: impl Fn(f64),
    ) -> Result<Vec<Frase>> {
        let abierto = {
            let archivo = archivo.to_owned();
            tokio::task::spawn_blocking(move || crate::dentro::abrir_suelto(&archivo)).await??
        };
        let pista = flujo.map_or_else(|| "0:a:0".to_owned(), |f| format!("0:{f}"));
        let mut saca = encerrado_con(ffmpeg, abierto, None, false)?
            .args(["-loglevel", "error", "-threads", "2", "-i", "fd:"])
            .args(["-map", &pista, "-vn", "-sn", "-dn", "-map_metadata", "-1"])
            // Donde el sonido se corta, silencio: si no, lo de después saldría antes de tiempo.
            .args(["-af", "aresample=async=1:first_pts=0"])
            .args(["-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let _uno = saca.id().and_then(|p| Testigo::de(p, false).ok());
        let sonido: Stdio = saca.stdout.take().ok_or("sin sonido")?.try_into()?;
        let mut oye = self.orden(&["escuchar", idioma])?.stdin(sonido).spawn()?;
        let _otro = oye.id().and_then(|p| Testigo::de(p, false).ok());
        let mut lineas = BufReader::new(oye.stdout.take().ok_or("no se le puede oír")?);
        let mut palabras = Vec::new();
        let mut linea = Vec::new();
        loop {
            linea.clear();
            let mut una = (&mut lineas).take(MAX_LINEA);
            // El plazo va por línea: lo largo tarda lo que tarde mientras avance.
            let leida = tokio::time::timeout(SIN_NADA, una.read_until(b'\n', &mut linea))
                .await
                .map_err(|_| "macOS se ha quedado parado escuchando")?;
            if leida? == 0 {
                break;
            }
            let Ok(oido) = serde_json::from_slice::<Oido>(&linea) else {
                continue;
            };
            if let Some(fallo) = oido.fallo {
                return Err(match fallo.as_str() {
                    "idioma" => "macOS no tiene puesto ese idioma para oírlo".into(),
                    _ => fallo.into(),
                });
            }
            va(oido.hasta);
            palabras.extend(oido.palabras.into_iter().map(sin_silencio));
            if palabras.len() > MAX_FRASES * 20 {
                return Err("es demasiado largo".into());
            }
        }
        if !oye.wait().await?.success() {
            return Err("macOS ha dejado de escuchar a la mitad".into());
        }
        // Si el conversor se cae, para macOS es que el vídeo se ha acabado: saldrían cortados y sin decirlo.
        if !saca.wait().await?.success() {
            return Err("no se ha podido leer el sonido hasta el final".into());
        }
        Ok(frases(&palabras))
    }
}

/// macOS cuenta el silencio que va delante de una palabra como suyo: detrás de una pausa, la frase saldría mucho antes
/// de que se diga. Se le deja lo que se tarda en decirla.
fn sin_silencio(p: Palabra) -> Palabra {
    let letras = p.texto.chars().filter(|c| c.is_alphanumeric());
    let tarda: f64 = letras
        .map(|c| if c >= '\u{2E80}' { 0.18 } else { 0.07 })
        .sum();
    Palabra {
        de: p.de.max(p.a - 0.2 - tarda),
        ..p
    }
}

/// Parte lo oído en frases que se puedan leer: donde se acaban, donde se calla o, si son largas, en una coma.
fn frases(palabras: &[Palabra]) -> Vec<Frase> {
    /// Lo que cabe en dos renglones, en anchos de letra.
    const CABEN: usize = 80;
    /// Desde aquí se corta en la primera coma.
    const LARGA: usize = 48;
    const MAX_DURA: f64 = 6.5;
    const CALLA: f64 = 0.9;
    let mut salen: Vec<Frase> = Vec::new();
    let mut va: Option<Frase> = None;
    for p in palabras {
        if !p.de.is_finite() || !p.a.is_finite() || p.texto.trim().is_empty() {
            continue;
        }
        if let Some(f) = &va {
            let acaba = f.texto.trim_end();
            let punto =
                acaba.ends_with(['.', '?', '!', '…', '。', '？', '！']) && !es_abreviatura(acaba);
            let coma = acaba.ends_with([',', ';', ':', '，', '；', '：', '、']);
            let corta = punto
                || p.de - f.a > CALLA
                || ancho(&f.texto) + ancho(&p.texto) > CABEN
                || p.a - f.de > MAX_DURA
                || coma && ancho(&f.texto) >= LARGA;
            // «Sí.» suelto en medio de un diálogo rápido no se llega a leer: va con lo que sigue.
            let muy_corta = punto && f.a - f.de < 0.7 && p.de - f.a < 0.25 && p.a - f.de < MAX_DURA;
            if corta && !muy_corta {
                salen.extend(va.take());
            }
        }
        match &mut va {
            Some(f) => {
                f.a = f.a.max(p.a);
                f.texto.push_str(&p.texto);
            }
            None => {
                va = Some(Frase {
                    de: p.de.max(0.0),
                    a: p.a,
                    texto: p.texto.clone(),
                });
            }
        }
    }
    salen.extend(va);
    salen.truncate(MAX_FRASES);
    // Un poco más de lo que se tarda en decirla, sin pisar a la siguiente.
    let empiezan: Vec<f64> = salen.iter().skip(1).map(|f| f.de).collect();
    for (i, f) in salen.iter_mut().enumerate() {
        let hasta = (f.a + 0.4).max(f.de + 1.1);
        f.a = empiezan
            .get(i)
            .map_or(hasta, |t| hasta.min(*t))
            .max(f.de + 0.2);
        f.texto = en_dos_renglones(f.texto.trim());
    }
    salen
}

/// «Sr.», «EE.», «J.»: un punto que no acaba la frase.
fn es_abreviatura(acaba: &str) -> bool {
    let ultima = acaba.rsplit(char::is_whitespace).next().unwrap_or_default();
    let ultima = ultima.trim_end_matches('.');
    [
        "Sr", "Sra", "Dr", "Dra", "D", "Dña", "Mr", "Mrs", "Ms", "St", "EE", "vs",
    ]
    .contains(&ultima)
        || ultima.chars().count() == 1 && ultima.chars().all(char::is_uppercase)
}

/// Lo que ocupa en la pantalla: una letra china o japonesa, el doble.
fn ancho(texto: &str) -> usize {
    texto
        .chars()
        .map(|c| 1 + usize::from(c >= '\u{2E80}'))
        .sum()
}

fn en_dos_renglones(texto: &str) -> String {
    const UNO: usize = 42;
    let total = ancho(texto);
    if total <= UNO {
        return texto.to_owned();
    }
    let con_espacios = texto.contains(' ');
    // Donde queden más parecidos.
    let corte = texto
        .char_indices()
        .filter(|(_, c)| !con_espacios || *c == ' ')
        .map(|(i, _)| i)
        .min_by_key(|i| ancho(&texto[..*i]).abs_diff(total / 2));
    match corte.filter(|i| *i > 0) {
        Some(i) => format!("{}\n{}", texto[..i].trim_end(), texto[i..].trim_start()),
        None => texto.to_owned(),
    }
}

/// Las frases como un archivo de subtítulos SRT.
#[must_use]
pub fn en_srt(frases: &[Frase]) -> String {
    let hora = |t: f64| {
        let ms = (t.max(0.0) * 1_000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1_000 % 60,
            ms % 1_000
        )
    };
    let mut sale = String::new();
    for (i, f) in frases.iter().enumerate() {
        sale.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            hora(f.de),
            hora(f.a),
            f.texto
        ));
    }
    sale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lo_que_oye_y_traduce_no_usa_los_permisos_de_la_app() {
        let intenta = undaload_encierro::intenta::Intenta::nuevo();
        let lengua = Lengua(intenta.programa().to_owned());
        let sale = lengua.orden(&[&intenta.a_quien()]).expect("orden").output();
        let sale = sale.await.expect("arranca");
        let dice = String::from_utf8_lossy(&sale.stdout);
        let puede = undaload_encierro::intenta::lo_que_puede(&dice);
        assert_eq!(puede, ["oír y dictar"], "lo suyo, y nada más");
    }

    /// Unas palabras seguidas, cada una con lo que tarda; un número suelto es un silencio.
    fn dichas(que: &[(&str, f64)]) -> Vec<Palabra> {
        let mut t = 0.0;
        que.iter()
            .filter_map(|(texto, dura)| {
                let de = t;
                t += dura;
                (!texto.is_empty()).then(|| Palabra {
                    de,
                    a: t,
                    texto: (*texto).to_owned(),
                })
            })
            .collect()
    }

    fn textos(palabras: &[Palabra]) -> Vec<String> {
        frases(palabras).into_iter().map(|f| f.texto).collect()
    }

    #[test]
    fn cada_frase_va_por_su_lado() {
        let p = dichas(&[
            ("Hola,", 0.6),
            (" buenos", 0.4),
            (" días.", 0.5),
            (" El", 0.3),
            (" Sr.", 0.3),
            (" García", 0.5),
            (" no", 0.3),
            (" está.", 0.5),
            ("", 2.0),
            (" Vuelva", 0.4),
            (" mañana", 0.5),
        ]);
        let salen = frases(&p);
        assert_eq!(
            textos(&p),
            [
                "Hola, buenos días.",
                "El Sr. García no está.",
                "Vuelva mañana"
            ]
        );
        assert!((salen[2].de - 5.4).abs() < 0.01, "{salen:?}");
        // Ninguna pisa a la que sigue, y todas dan tiempo a leerse.
        assert!(salen.windows(2).all(|f| f[0].a <= f[1].de + 1e-9));
        assert!((salen[1].a - salen[1].de) > 1.0);
    }

    #[test]
    fn una_frase_sin_puntos_no_llena_la_pantalla() {
        let larga: Vec<(&str, f64)> = std::iter::repeat_n((" palabra", 0.3), 60).collect();
        for f in frases(&dichas(&larga)) {
            assert!(f.a - f.de < 7.2, "{f:?}");
            assert!(f.texto.lines().count() <= 2, "{f:?}");
            assert!(f.texto.lines().all(|l| ancho(l) <= 46), "{f:?}");
        }
        // En chino no hay espacios, y cada letra ocupa el doble.
        let chino: Vec<(&str, f64)> = std::iter::repeat_n(("海很大", 0.3), 40).collect();
        assert!(
            textos(&dichas(&chino))
                .iter()
                .all(|t| t.lines().all(|l| ancho(l) <= 46) && !t.contains(' '))
        );
    }

    #[test]
    fn el_silencio_de_antes_no_es_de_la_palabra() {
        let de = |de, a, texto: &str| {
            let p = Palabra {
                de,
                a,
                texto: texto.into(),
            };
            sin_silencio(p).de
        };
        assert!((de(10.0, 14.0, " Buenos") - 13.38).abs() < 1e-9);
        // La que se dice sin parar se queda como está.
        assert_eq!(de(10.0, 10.3, " días"), 10.0);
    }

    #[test]
    fn lo_que_no_es_un_segundo_no_cuenta() {
        let mut p = dichas(&[("Uno.", 1.0), (" Dos.", 1.0)]);
        p[0].de = f64::NAN;
        assert_eq!(textos(&p), ["Dos."]);
        assert!(frases(&[]).is_empty());
    }

    #[test]
    fn se_escriben_como_los_lee_cualquiera() {
        let srt = en_srt(&frases(&dichas(&[("", 3_661.5), ("Hola.", 1.0)])));
        assert_eq!(srt, "1\n01:01:01,500 --> 01:01:02,900\nHola.\n\n");
        let (texto, clase) =
            undaload_sources::subtitulos::comprobar(srt.as_bytes()).expect("lo es");
        assert_eq!((texto.as_str(), clase), (srt.as_str(), "srt"));
    }

    #[test]
    fn oye_en_el_de_la_persona_o_en_el_de_su_pais() {
        let hay = |cuales: &[&str]| Idiomas {
            oye: cuales.iter().map(|c| (*c).to_owned()).collect(),
            traduce: Vec::new(),
        };
        let todos = hay(&["en_AU", "en_US", "es_CL", "es_ES", "es_MX", "ja_JP"]);
        let mios = ["es-MX".to_owned(), "en-GB".to_owned()];
        assert_eq!(todos.el_que_oye("es", &mios), Some("es_MX"));
        assert_eq!(todos.el_que_oye("es", &[]), Some("es_ES"));
        assert_eq!(todos.el_que_oye("en", &mios), Some("en_US"));
        assert_eq!(todos.el_que_oye("ja", &mios), Some("ja_JP"));
        assert_eq!(todos.el_que_oye("fr", &mios), None);
    }
}
