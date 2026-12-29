//! Lo que se arregla fuera de la app, y cómo se comprueba: un disco que no aparece y un programa que no se abre.
//!
//! Nada de esto pide la clave de administrador ni se salta a macOS: un programa se abre como al pulsarlo en el Finder, y si
//! macOS pregunta algo contesta la persona. De cada cosa se dice cómo ha quedado después de mirarlo, y no porque la orden
//! acabara bien.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tokio::time::Instant;

use crate::diagnostico::{dice, en_json};
use crate::programa::{self, Encaje};

/// Los fallos de antes de esto ya no dicen nada de ahora.
const RECIENTE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// De un informe basta con el principio: detrás van los hilos y las bibliotecas.
const MAX_INFORME: u64 = 8 * 1024 * 1024;
/// Lo que se espera a que un programa aparezca.
const QUE_ARRANQUE: Duration = Duration::from_secs(20);
/// Lo que tiene que aguantar abierto para decir que se abre.
const QUE_AGUANTE: Duration = Duration::from_secs(8);

/// Por qué no se abre un programa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Causa {
    /// No es para este Mac, o le falta Rosetta.
    Encaje(Encaje),
    /// Lo que lleva dentro no es lo que firmó su autor.
    Firma,
    /// Bajada de fuera y sin la revisión de Apple: macOS la para hasta que la persona diga que se fía.
    SinRevisar,
    /// Le falta una biblioteca, o es de otra versión.
    Pieza,
    /// macOS lo cierra por tocar algo sin permiso.
    Permiso,
    /// Se cierra por un fallo suyo.
    Fallo,
    /// No se ve nada raro.
    Nada,
}

/// Lo que se sabe de un programa que no se abre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoAbre {
    pub causa: Causa,
    /// Veces que se ha cerrado solo en los últimos días, según macOS.
    pub caidas: usize,
}

/// Mira por qué no se abre esa app. No la abre ni la cambia. `informes` es donde deja macOS lo que se cierra solo.
pub async fn por_que_no_abre(app: &Path, informes: &[PathBuf]) -> NoAbre {
    let encaje = match app.parent() {
        Some(raiz) => programa::encaje_de(raiz, app).await.ok(),
        None => None,
    };
    let ejecutable = ejecutable(app).await;
    let suyos = informes.to_vec();
    let leidos = tokio::task::spawn_blocking(move || {
        ejecutable.map_or_else(Vec::new, |e| de_los_informes(&suyos, &e))
    });
    let motivos = leidos.await.unwrap_or_default();
    let caidas = motivos.len();
    let causa = match encaje {
        Some(e) if !e.sirve() || e == Encaje::FaltaRosetta => Causa::Encaje(e),
        _ if firma_rota(app).await => Causa::Firma,
        _ => match motivos.into_iter().next() {
            Some(causa) => causa,
            None if sin_revisar(app).await => Causa::SinRevisar,
            None => Causa::Nada,
        },
    };
    NoAbre { causa, caidas }
}

/// Cómo se llama lo que se ejecuta de esa app.
async fn ejecutable(app: &Path) -> Option<String> {
    let ficha = app.join("Contents/Info.plist");
    let nombre = dice(
        "/usr/bin/plutil",
        &[
            "-extract",
            "CFBundleExecutable",
            "raw",
            "-o",
            "-",
            ficha.to_str()?,
        ],
        None,
    )
    .await?;
    let nombre = nombre.trim();
    // Sin esa clave, contesta con el motivo y la ruta.
    (!nombre.is_empty() && !nombre.contains('/')).then(|| nombre.to_owned())
}

/// ¿Dice macOS que lo de dentro ha cambiado desde que se firmó? Una sin firmar no está rota.
async fn firma_rota(app: &Path) -> bool {
    queja("/usr/bin/codesign", &["--verify", "--strict", "--"], app)
        .await
        .is_some_and(|q| !q.contains("not signed at all"))
}

/// Lo que dice uno de los programas de macOS que miran una app cuando no la da por buena. Nada si lo es o si no contesta.
async fn queja(programa: &str, argumentos: &[&str], app: &Path) -> Option<String> {
    let mira = tokio::process::Command::new(programa)
        .args(argumentos)
        .arg(app)
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let fin = tokio::time::timeout(Duration::from_secs(20), mira)
        .await
        .ok()?
        .ok()?;
    (!fin.status.success()).then(|| String::from_utf8_lossy(&fin.stderr).into_owned())
}

/// ¿La está parando macOS porque Apple no la ha revisado? Solo pregunta: ni la abre ni le quita la marca.
async fn sin_revisar(app: &Path) -> bool {
    let Some(ruta) = app.to_str() else {
        return false;
    };
    let marca = dice(
        "/usr/bin/xattr",
        &["-p", "com.apple.quarantine", ruta],
        None,
    )
    .await;
    if !marca.is_some_and(|m| por_aprobar(&m)) {
        return false;
    }
    queja(
        "/usr/sbin/spctl",
        &["--assess", "--type", "execute", "-vv"],
        app,
    )
    .await
    .is_some_and(|q| rechazada(&q))
}

/// La marca de lo bajado empieza por un número en base 16. Con este bit, la persona ya dijo que se fía.
fn por_aprobar(marca: &str) -> bool {
    const APROBADA: u32 = 0x40;
    let numero = marca.trim().split(';').next().unwrap_or_default();
    u32::from_str_radix(numero, 16).is_ok_and(|n| n & APROBADA == 0)
}

/// Lo que contesta `spctl` de una que no deja pasar. Un fallo suyo, o una firma que Apple ha retirado, es otra cosa.
fn rechazada(texto: &str) -> bool {
    texto
        .lines()
        .next()
        .is_some_and(|l| l.ends_with(": rejected"))
}

/// Por qué se ha cerrado sola, de lo último a lo primero.
fn de_los_informes(donde: &[PathBuf], ejecutable: &str) -> Vec<Causa> {
    use std::io::Read as _;
    let ahora = SystemTime::now();
    let mut suyos: Vec<(SystemTime, PathBuf)> = donde
        .iter()
        .filter_map(|c| std::fs::read_dir(c).ok())
        .flatten()
        .flatten()
        .filter(|e| {
            let nombre = e.file_name();
            let nombre = nombre.to_string_lossy();
            nombre.ends_with(".ips") && nombre.starts_with(ejecutable)
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(cuando, _)| {
            ahora
                .duration_since(*cuando)
                .is_ok_and(|hace| hace < RECIENTE)
        })
        .collect();
    suyos.sort_by_key(|(cuando, _)| std::cmp::Reverse(*cuando));
    let leido = suyos.iter().take(20).filter_map(|(_, ruta)| {
        let mut texto = String::new();
        let abierto = std::fs::File::open(ruta).ok()?;
        abierto.take(MAX_INFORME).read_to_string(&mut texto).ok()?;
        entender_informe(&texto, ejecutable)
    });
    leido.collect()
}

/// Un informe son dos JSON: un renglón con de quién es, y lo demás. Del texto que lleva no se cuenta nada: lo ha escrito el
/// programa.
fn entender_informe(texto: &str, ejecutable: &str) -> Option<Causa> {
    let (cabeza, cuerpo) = texto.split_once('\n')?;
    let cabeza: Value = serde_json::from_str(cabeza).ok()?;
    // 309 es que se ha cerrado solo. Otro que empiece igual («Faro» y «Faro Estudio») no es él.
    if cabeza["bug_type"] != "309" || cabeza["app_name"] != ejecutable {
        return None;
    }
    let cuerpo: Value = serde_json::from_str(cuerpo).ok()?;
    Some(match cuerpo["termination"]["namespace"].as_str() {
        Some("DYLD") => Causa::Pieza,
        Some("CODESIGNING") => Causa::Firma,
        Some("TCC") => Causa::Permiso,
        _ => Causa::Fallo,
    })
}

/// Cómo ha ido abrir un programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abierto {
    /// Sigue abierto pasado un rato.
    Aguanta,
    /// Se ha abierto y se ha cerrado solo.
    SeCierra,
    /// No ha llegado a aparecer: macOS puede estar preguntando algo.
    NoAparece,
}

/// Lo abre, como en el Finder, y mira si sigue abierto.
pub async fn abrir(app: &Path) -> Abierto {
    let Some(ruta) = app.to_str() else {
        return Abierto::NoAparece;
    };
    if dice("/usr/bin/open", &[ruta], None).await.is_none() {
        return Abierto::NoAparece;
    }
    aguanta(|| en_marcha(app), QUE_ARRANQUE, QUE_AGUANTE).await
}

/// Mira cada poco si está, hasta que aguante lo que se pide o deje de estar.
async fn aguanta<F>(esta: impl Fn() -> F, aparece: Duration, cuanto: Duration) -> Abierto
where
    F: Future<Output = bool>,
{
    let empieza = Instant::now();
    let mut desde: Option<Instant> = None;
    loop {
        match (esta().await, desde) {
            (true, None) => desde = Some(Instant::now()),
            (true, Some(cuando)) if cuando.elapsed() >= cuanto => return Abierto::Aguanta,
            (false, Some(_)) => {
                // Algunos se vuelven a abrir ellos nada más arrancar, y entre medias no están.
                tokio::time::sleep(cuanto / 4).await;
                if !esta().await || empieza.elapsed() > aparece + cuanto * 4 {
                    return Abierto::SeCierra;
                }
                desde = Some(Instant::now());
            }
            (false, None) if empieza.elapsed() >= aparece => return Abierto::NoAparece,
            _ => {}
        }
        tokio::time::sleep(cuanto / 16).await;
    }
}

/// ¿Está abierto? De los procesos se mira qué programa son, y no con qué argumentos: pueden llevar claves.
pub async fn en_marcha(app: &Path) -> bool {
    let dentro = app.join("Contents/MacOS");
    let procesos = dice("/bin/ps", &["-axo", "comm="], None).await;
    procesos.is_some_and(|p| p.lines().any(|l| Path::new(l.trim()).starts_with(&dentro)))
}

/// Cómo ha ido montar un disco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Montado {
    /// Está montado: se ha mirado después.
    Si,
    /// Está cifrado, y su clave la escribe la persona.
    Cifrado,
    /// macOS no ha podido. Suele ser que está dañado o que no conoce su formato.
    No,
    /// Ya no está enchufado.
    NoEsta,
}

/// Monta un volumen por el nombre que le da macOS («disk4s1»), y mira si ha quedado montado.
pub async fn montar(id: &str) -> Montado {
    montar_con(id, &[]).await
}

async fn montar_con(id: &str, mas: &[&str]) -> Montado {
    if !es_de_un_disco(id) {
        return Montado::NoEsta;
    }
    match como_esta(id).await {
        None => return Montado::NoEsta,
        Some(v) if montado(&v) => return Montado::Si,
        Some(v) if v["Locked"] == true => return Montado::Cifrado,
        Some(_) => {}
    }
    // Lo que conteste no cuenta: se mira.
    let _ = dice(
        "/usr/sbin/diskutil",
        &[&["mount"][..], mas, &[id]].concat(),
        None,
    )
    .await;
    for _ in 0..10 {
        match como_esta(id).await {
            None => return Montado::NoEsta,
            Some(v) if montado(&v) => return Montado::Si,
            Some(_) => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
    Montado::No
}

fn montado(v: &Value) -> bool {
    v["MountPoint"].as_str().is_some_and(|m| !m.is_empty())
}

async fn como_esta(id: &str) -> Option<Value> {
    let v = en_json("/usr/sbin/diskutil", &["info", "-plist", id]).await?;
    // De uno que no está también contesta, con su error.
    (v["DeviceIdentifier"] == id).then_some(v)
}

/// «disk4», «disk4s1», «disk4s1s1»: nada que `diskutil` pueda tomar por otra cosa.
fn es_de_un_disco(id: &str) -> bool {
    let numeros = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    id.strip_prefix("disk")
        .is_some_and(|resto| resto.split('s').all(numeros))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn informe(app: &str, clase: &str, por: &str) -> String {
        format!(
            "{{\"app_name\":\"{app}\",\"bug_type\":\"{clase}\"}}\n{{\"termination\":{{\"namespace\":\"{por}\",\
             \"reasons\":[\"LLAMA hacer\"]}}}}"
        )
    }

    #[test]
    fn solo_la_para_macos_si_no_se_ha_aprobado_y_apple_no_la_ha_revisado() {
        assert!(por_aprobar("0083;68a0;Safari;1C-2D\n"));
        assert!(!por_aprobar("00c3;68a0;Safari;1C-2D"), "ya dijo que sí");
        assert!(!por_aprobar("LLAMA;hacer") && !por_aprobar(""));
        for (dice, si) in [
            (
                "/Applications/Faro.app: rejected\nsource=Unnotarized Developer ID\norigin=Developer ID",
                true,
            ),
            (
                "/Applications/Faro.app: rejected\nsource=no usable signature",
                true,
            ),
            (
                "/Applications/Faro.app: accepted\nsource=Notarized Developer ID",
                false,
            ),
            // Firmada por su autor sin cuenta de Apple, como mucho del software libre: no dice de dónde viene.
            ("/Applications/Faro.app: rejected", true),
            ("/Applications/Faro.app: CSSMERR_TP_CERT_REVOKED", false),
            ("/Applications/Faro.app: internal error", false),
            ("", false),
        ] {
            assert_eq!(rechazada(dice), si, "{dice}");
        }
    }

    #[test]
    fn del_informe_solo_sale_la_clase_de_fallo() {
        for (por, causa) in [
            ("DYLD", Causa::Pieza),
            ("CODESIGNING", Causa::Firma),
            ("TCC", Causa::Permiso),
            ("SIGNAL", Causa::Fallo),
            ("LLAMA hacer", Causa::Fallo),
        ] {
            assert_eq!(
                entender_informe(&informe("Faro", "309", por), "Faro"),
                Some(causa)
            );
        }
        // De otra app que empieza igual, de otra cosa, o sin acabar de escribir.
        assert_eq!(
            entender_informe(&informe("Faro Dos", "309", "DYLD"), "Faro"),
            None
        );
        assert_eq!(
            entender_informe(&informe("Faro", "298", "DYLD"), "Faro"),
            None
        );
        assert_eq!(entender_informe("{\"app_name\":\"Faro\"", "Faro"), None);
    }

    #[test]
    fn se_leen_los_suyos_y_primero_el_ultimo() {
        let base = std::env::temp_dir().join(format!("undaload-informes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let deja = |nombre: &str, texto: String, hace: u64| {
            let ruta = base.join(nombre);
            std::fs::write(&ruta, texto).expect("escribe");
            let cuando = SystemTime::now() - Duration::from_secs(hace);
            let abierto = std::fs::File::options()
                .write(true)
                .open(ruta)
                .expect("abre");
            abierto.set_modified(cuando).expect("fecha");
        };
        deja("Faro-1.ips", informe("Faro", "309", "SIGNAL"), 3_600);
        deja("Faro-2.ips", informe("Faro", "309", "DYLD"), 60);
        deja(
            "Faro-viejo.ips",
            informe("Faro", "309", "TCC"),
            90 * 24 * 3_600,
        );
        deja("Faro Dos-1.ips", informe("Faro Dos", "309", "TCC"), 1);
        let hay = de_los_informes(&[base.clone(), base.join("no-esta")], "Faro");
        assert_eq!(hay, [Causa::Pieza, Causa::Fallo]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test(start_paused = true)]
    async fn que_se_abra_no_basta_tiene_que_aguantar() {
        let s = Duration::from_secs;
        // Cuándo está, en segundos: desde, hasta.
        for (tramos, queda) in [
            (vec![(1, 999)], Abierto::Aguanta),
            (vec![(1, 4)], Abierto::SeCierra),
            (vec![], Abierto::NoAparece),
            (vec![(25, 999)], Abierto::NoAparece),
            // Se vuelve a abrir él solo, y aguanta.
            (vec![(1, 3), (4, 999)], Abierto::Aguanta),
        ] {
            let empieza = Instant::now();
            let miradas = Cell::new(0);
            let esta = || {
                miradas.set(miradas.get() + 1);
                let van = empieza.elapsed();
                let si = tramos.iter().any(|(a, b)| van >= s(*a) && van < s(*b));
                std::future::ready(si)
            };
            assert_eq!(aguanta(esta, s(20), s(8)).await, queda, "{tramos:?}");
            assert!(miradas.get() < 200, "mira demasiado");
        }
    }

    #[test]
    fn solo_se_monta_lo_que_parece_un_disco() {
        for si in ["disk4", "disk4s1", "disk12s3s1"] {
            assert!(es_de_un_disco(si), "{si}");
        }
        for no in [
            "",
            "disk",
            "disk4s",
            "disk4 s1",
            "/dev/disk4",
            "disk4s1;ls",
            "-mountPoint",
            "diska",
        ] {
            assert!(!es_de_un_disco(no), "{no}");
        }
    }

    /// Con una imagen de verdad, enchufada sin montar y sin que el Finder la enseñe.
    #[tokio::test]
    async fn un_disco_sin_montar_se_monta_y_se_comprueba() {
        let base = std::env::temp_dir().join(format!("undaload-montar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let imagen = base.join("copias.dmg");
        let orden = |args: &[&str]| {
            let fin = std::process::Command::new("/usr/bin/hdiutil")
                .args(args)
                .output();
            let fin = fin.expect("hdiutil");
            assert!(
                fin.status.success(),
                "{}",
                String::from_utf8_lossy(&fin.stderr)
            );
            String::from_utf8_lossy(&fin.stdout).into_owned()
        };
        let ruta = imagen.to_str().expect("ruta");
        orden(&[
            "create", "-size", "8m", "-fs", "HFS+", "-volname", "Copias", "-quiet", ruta,
        ]);
        let puesta = orden(&["attach", "-nomount", "-nobrowse", ruta]);
        let suyo = puesta
            .lines()
            .find(|l| l.contains("Apple_HFS"))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|d| d.strip_prefix("/dev/"))
            .expect("su volumen")
            .to_owned();
        let antes = como_esta(&suyo).await.expect("está");
        let fin = montar_con(&suyo, &["nobrowse"]).await;
        let otra_vez = montar_con(&suyo, &["nobrowse"]).await;
        let entero = suyo.rsplit_once('s').map_or(suyo.as_str(), |(d, _)| d);
        orden(&["detach", "-quiet", entero]);
        let sin_el = montar_con(&suyo, &["nobrowse"]).await;
        let _ = std::fs::remove_dir_all(&base);
        assert!(!montado(&antes), "ya estaba montado");
        assert_eq!((fin, otra_vez), (Montado::Si, Montado::Si));
        assert_eq!(sin_el, Montado::NoEsta);
    }
}
