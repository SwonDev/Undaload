//! Cómo está este Mac: en qué se ha ido el sitio, si hay red y contesta el DNS, por dónde suena, qué discos hay sin
//! montar, qué no le deja dormir y qué lo tiene ocupado. Solo mira: aquí no hay ninguna función que cambie nada.
//!
//! Se pregunta a los programas de macOS con argumentos fijos y se entiende lo que contestan; los nombres que traen los
//! ha puesto otro, y quien los use tiene que tratarlos así.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

/// Lo que se espera a cada programa.
const PLAZO: Duration = Duration::from_secs(8);
/// Lo que se está midiendo carpetas: lo que falte se dice que falta.
const PLAZO_CARPETAS: Duration = Duration::from_secs(25);
/// Las que se enseñan.
const CARPETAS: usize = 8;
const PROGRAMAS: usize = 5;

/// Una carpeta de la persona y lo que ocupa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carpeta {
    pub ruta: PathBuf,
    pub bytes: u64,
}

/// En qué se ha ido el sitio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sitio {
    /// De más a menos.
    pub carpetas: Vec<Carpeta>,
    /// No ha dado tiempo a medirlo todo.
    pub a_medias: bool,
    /// En cuántas de las de la persona no ha dejado entrar macOS: lo que ocupan no se sabe.
    pub vedadas: usize,
}

/// Cómo está la conexión.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Red {
    pub wifi_encendido: Option<bool>,
    /// Hay un router por el que salir.
    pub con_router: bool,
    /// Los servidores de nombres los ha puesto alguien a mano.
    pub dns_a_mano: bool,
    /// Se encuentra un sitio por su nombre. Nada si no se ha podido probar.
    pub encuentra_nombres: Option<bool>,
}

/// Por dónde suena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida {
    DelMac,
    Pantalla,
    Bluetooth,
    Usb,
    AirPlay,
    Otra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sonido {
    pub salida: Salida,
    /// De 0 a 100. Nada si esa salida no lo deja cambiar desde aquí.
    pub volumen: Option<u8>,
    pub callado: bool,
}

/// Un disco enchufado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Externo {
    /// «disk4s1».
    pub id: String,
    pub nombre: String,
    pub bytes: u64,
    pub montado: bool,
    /// Si no deja guardar nada en él, de qué formato es: «ntfs», de Windows, macOS solo sabe leerlo.
    pub solo_lee: Option<String>,
}

/// Quien no deja que el Mac se duerma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desvela {
    pub programa: String,
    pub pid: u32,
    pub horas: u32,
}

/// Un programa y lo que gasta, con todos sus procesos.
#[derive(Clone, Debug, PartialEq)]
pub struct Programa {
    pub nombre: String,
    /// Sobre un núcleo: con varios pasa de cien.
    pub procesador: f64,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carga {
    pub programas: Vec<Programa>,
    pub nucleos: usize,
    pub bajo_consumo: bool,
    pub caliente: bool,
}

/// Lo que contesta un programa de macOS. Nada si no está, falla o tarda.
pub(crate) async fn dice(programa: &str, args: &[&str], entrada: Option<&[u8]>) -> Option<String> {
    let mut proceso = Command::new(programa)
        .args(args)
        // Que conteste siempre igual, sea cual sea el idioma del Mac.
        .env("LC_ALL", "C")
        .stdin(if entrada.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .inspect_err(|e| undaload_sistema::diario::anotar("cómo está el Mac", e))
        .ok()?;
    if let (Some(bytes), Some(mut por)) = (entrada, proceso.stdin.take()) {
        por.write_all(bytes).await.ok()?;
    }
    let salida = tokio::time::timeout(PLAZO, proceso.wait_with_output())
        .await
        .ok()?
        .ok()?;
    Some(String::from_utf8_lossy(&salida.stdout).into_owned())
}

/// Lo que ocupa cada carpeta de `casa` y las de dentro, sin seguir enlaces, sin pasar a otro disco y sin contar lo que
/// está solo en iCloud.
#[must_use]
pub fn sitio(casa: &Path) -> Sitio {
    let hasta = Instant::now() + PLAZO_CARPETAS;
    let Ok(datos) = std::fs::symlink_metadata(casa) else {
        return Sitio::default();
    };
    let mut medida = Medida {
        disco: datos.dev(),
        hasta,
        a_medias: false,
    };
    let mut carpetas = Vec::new();
    let mut vedadas = 0;
    for de_primera in dentro(casa) {
        // Lo de otras apps está vedado y macOS preguntaría por cada una.
        let suyas: Vec<PathBuf> = if de_primera.ends_with("Library") {
            ["Caches", "Developer", "Application Support", "Logs"]
                .map(|c| de_primera.join(c))
                .into()
        } else {
            vec![de_primera]
        };
        for carpeta in suyas {
            if !medida.es_carpeta(&carpeta) {
                continue;
            }
            if std::fs::read_dir(&carpeta).is_err() {
                vedadas += 1;
                continue;
            }
            let mut de_dentro = Vec::new();
            let mut suelto = 0;
            for r in dentro(&carpeta) {
                let bytes = medida.ocupa(&r);
                if medida.es_carpeta(&r) {
                    de_dentro.push(Carpeta { ruta: r, bytes });
                } else {
                    suelto += bytes;
                }
            }
            let total = suelto + de_dentro.iter().map(|c| c.bytes).sum::<u64>();
            // Si casi todo está en una de dentro, esa es la respuesta.
            let gorda = de_dentro.into_iter().max_by_key(|c| c.bytes);
            carpetas.push(match gorda {
                Some(g) if g.bytes > total / 10 * 6 => g,
                _ => Carpeta {
                    ruta: carpeta,
                    bytes: total,
                },
            });
        }
    }
    carpetas.retain(|c| c.bytes > 0);
    carpetas.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    carpetas.truncate(CARPETAS);
    Sitio {
        carpetas,
        a_medias: medida.a_medias,
        vedadas,
    }
}

fn dentro(carpeta: &Path) -> Vec<PathBuf> {
    let hay = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    hay.map(|e| e.path()).collect()
}

struct Medida {
    disco: u64,
    hasta: Instant,
    a_medias: bool,
}

impl Medida {
    fn es_carpeta(&self, ruta: &Path) -> bool {
        std::fs::symlink_metadata(ruta).is_ok_and(|m| m.is_dir() && m.dev() == self.disco)
    }

    fn ocupa(&mut self, ruta: &Path) -> u64 {
        let mut por_ver = vec![ruta.to_owned()];
        let mut bytes = 0;
        while let Some(r) = por_ver.pop() {
            if Instant::now() > self.hasta {
                self.a_medias = true;
                break;
            }
            let Ok(m) = std::fs::symlink_metadata(&r) else {
                continue;
            };
            if m.dev() != self.disco || m.is_symlink() {
                continue;
            }
            // Lo que solo está en iCloud no tiene bloques aquí: no suma.
            bytes += m.blocks() * 512;
            if m.is_dir() {
                por_ver.extend(dentro(&r));
            }
        }
        bytes
    }
}

/// Cómo está la conexión. El nombre se busca con el buscador de nombres de macOS, el mismo que usa cualquier app.
pub async fn red() -> Red {
    let puertos = dice("/usr/sbin/networksetup", &["-listallhardwareports"], None).await;
    let wifi = puertos.as_deref().and_then(aparato_del_wifi);
    let encendido = match &wifi {
        Some(w) => dice("/usr/sbin/networksetup", &["-getairportpower", w], None).await,
        None => None,
    };
    let ruta = dice("/sbin/route", &["-n", "get", "default"], None).await;
    // El de la conexión por la que se sale: con cable, el del wifi no pinta nada.
    let orden = dice(
        "/usr/sbin/networksetup",
        &["-listnetworkserviceorder"],
        None,
    )
    .await;
    let por = ruta
        .as_deref()
        .and_then(aparato_de_salida)
        .or(wifi.as_deref());
    let servicio = match orden
        .as_deref()
        .zip(por)
        .and_then(|(o, a)| servicio_de(o, a))
    {
        Some(s) => dice("/usr/sbin/networksetup", &["-getdnsservers", s], None).await,
        None => None,
    };
    let nombre = dice(
        "/usr/bin/dscacheutil",
        &["-q", "host", "-a", "name", "www.apple.com"],
        None,
    )
    .await;
    Red {
        wifi_encendido: encendido.map(|t| t.trim_end().ends_with("On")),
        con_router: ruta.is_some_and(|r| r.contains("gateway:")),
        dns_a_mano: servicio.is_some_and(|s| {
            s.lines()
                .any(|l| l.trim().parse::<std::net::IpAddr>().is_ok())
        }),
        encuentra_nombres: nombre.map(|n| n.contains("ip_address:") || n.contains("ipv6_address:")),
    }
}

/// «en7», de la ruta por la que se sale.
fn aparato_de_salida(ruta: &str) -> Option<&str> {
    let mut lineas = ruta.lines().map(str::trim);
    lineas
        .find_map(|l| l.strip_prefix("interface:"))
        .map(str::trim)
}

/// Cómo se llama en Ajustes la conexión que va por ese aparato: «(2) Ethernet» y, en el renglón siguiente, su aparato.
fn servicio_de<'a>(orden: &'a str, aparato: &str) -> Option<&'a str> {
    let suyo = format!("Device: {aparato})");
    let lineas: Vec<&str> = orden.lines().collect();
    let i = lineas.iter().position(|l| l.trim_end().ends_with(&suyo))?;
    let (_, nombre) = lineas.get(i.checked_sub(1)?)?.split_once(") ")?;
    Some(nombre.trim())
}

/// «en0», de la lista de puertos.
fn aparato_del_wifi(lista: &str) -> Option<String> {
    let tras = lista.split("Hardware Port: Wi-Fi").nth(1)?;
    let aparato = tras
        .lines()
        .find_map(|l| l.strip_prefix("Device: "))?
        .trim();
    aparato
        .chars()
        .all(char::is_alphanumeric)
        .then(|| aparato.to_owned())
}

/// Por dónde suena y a cuánto.
pub async fn sonido() -> Option<Sonido> {
    let aparatos = dice(
        "/usr/sbin/system_profiler",
        &["SPAudioDataType", "-json"],
        None,
    )
    .await?;
    let volumen = dice("/usr/bin/osascript", &["-e", "get volume settings"], None).await;
    entender_sonido(&aparatos, volumen.as_deref().unwrap_or_default())
}

fn entender_sonido(aparatos: &str, volumen: &str) -> Option<Sonido> {
    let v: Value = serde_json::from_str(aparatos).ok()?;
    let grupos = v["SPAudioDataType"].as_array()?;
    let todos = grupos
        .iter()
        .filter_map(|g| g["_items"].as_array())
        .flatten();
    let mut suena = todos.filter(|a| a["coreaudio_default_audio_output_device"] == "spaudio_yes");
    let tipo = suena.next()?["coreaudio_device_transport"]
        .as_str()
        .unwrap_or_default();
    let dato = |clave: &str| {
        let tras = volumen.split(clave).nth(1)?;
        Some(tras.split(',').next()?.trim().to_owned())
    };
    Some(Sonido {
        salida: match tipo.trim_start_matches("coreaudio_device_type_") {
            "builtin" => Salida::DelMac,
            "hdmi" | "displayport" => Salida::Pantalla,
            "bluetooth" | "bluetoothle" => Salida::Bluetooth,
            "usb" => Salida::Usb,
            "airplay" => Salida::AirPlay,
            _ => Salida::Otra,
        },
        volumen: dato("output volume:").and_then(|v| v.parse().ok()),
        callado: dato("output muted:").is_some_and(|v| v == "true"),
    })
}

/// Lo que contesta en una lista de propiedades, ya entendido.
pub(crate) async fn en_json(programa: &str, args: &[&str]) -> Option<Value> {
    let lista = dice(programa, args, None).await?;
    let json = dice(
        "/usr/bin/plutil",
        &["-convert", "json", "-o", "-", "-"],
        Some(lista.as_bytes()),
    )
    .await?;
    serde_json::from_str(&json).ok()
}

/// Los discos enchufados, montados o no.
pub async fn externos() -> Option<Vec<Externo>> {
    let v = en_json(
        "/usr/sbin/diskutil",
        &["list", "-plist", "external", "physical"],
    )
    .await?;
    entender_discos(&v)
}

fn entender_discos(v: &Value) -> Option<Vec<Externo>> {
    let mut hay = Vec::new();
    for d in v["AllDisksAndPartitions"].as_array()? {
        let texto = |de: &Value, clave: &str| de[clave].as_str().unwrap_or_default().to_owned();
        let partes = |clave: &str| d[clave].as_array().cloned().unwrap_or_default();
        let (particiones, volumenes) = (partes("Partitions"), partes("APFSVolumes"));
        let entero = particiones.is_empty() && volumenes.is_empty();
        let suyas = particiones
            .into_iter()
            .chain(volumenes)
            .chain(entero.then(|| d.clone()));
        for p in suyas {
            let clase = texto(&p, "Content");
            // El arranque y lo que solo guarda otros volúmenes no se montan nunca.
            if ["EFI", "Apple_APFS", "Apple_Boot", "Microsoft Reserved"].contains(&clase.as_str()) {
                continue;
            }
            hay.push(Externo {
                id: texto(&p, "DeviceIdentifier"),
                nombre: texto(&p, "VolumeName"),
                bytes: p["Size"].as_u64().unwrap_or_default(),
                montado: p["MountPoint"].as_str().is_some_and(|m| !m.is_empty()),
                solo_lee: p["MountPoint"].as_str().and_then(solo_lee),
            });
        }
    }
    Some(hay)
}

/// El formato del disco montado ahí, si no se puede escribir en él.
fn solo_lee(punto: &str) -> Option<String> {
    let punto = Path::new(punto);
    let disco = crate::salud::info_montaje(punto)?;
    // De uno que se acaba de quitar contestaría el disco del sistema, que tampoco deja.
    (disco.punto == punto && disco.solo_lectura).then_some(disco.tipo)
}

/// Quién no deja que se duerma, el que más tiempo lleva delante.
pub async fn desvelan() -> Option<Vec<Desvela>> {
    Some(entender_desvelo(
        &dice("/usr/bin/pmset", &["-g", "assertions"], None).await?,
    ))
}

fn entender_desvelo(texto: &str) -> Vec<Desvela> {
    // Las de macOS van y vienen solas con lo que se hace.
    const DE_MACOS: [&str; 5] = ["powerd", "coreaudiod", "bluetoothd", "sharingd", "backupd"];
    let mut hay: Vec<Desvela> = Vec::new();
    for linea in texto.lines() {
        let Some(resto) = linea.trim_start().strip_prefix("pid ") else {
            continue;
        };
        if !resto.contains(" PreventUserIdleSystemSleep ")
            && !resto.contains(" PreventSystemSleep ")
        {
            continue;
        }
        let Some((pid, resto)) = resto.split_once('(') else {
            continue;
        };
        let Some((programa, resto)) = resto.split_once("): ") else {
            continue;
        };
        let horas = resto
            .split_whitespace()
            .nth(1)
            .and_then(|h| h.split(':').next()?.parse().ok());
        let Ok(pid) = pid.trim().parse() else {
            continue;
        };
        if DE_MACOS.contains(&programa) || hay.iter().any(|d| d.programa == programa) {
            continue;
        }
        hay.push(Desvela {
            programa: programa.to_owned(),
            pid,
            horas: horas.unwrap_or(0),
        });
    }
    hay.sort_by_key(|d| std::cmp::Reverse(d.horas));
    hay
}

/// Qué gasta más ahora mismo.
pub async fn carga() -> Option<Carga> {
    let procesos = dice("/bin/ps", &["-Ao", "pcpu=,rss=,comm="], None).await?;
    let energia = dice("/usr/bin/pmset", &["-g"], None)
        .await
        .unwrap_or_default();
    let calor = dice("/usr/bin/pmset", &["-g", "therm"], None)
        .await
        .unwrap_or_default();
    let de_energia = |clave: &str| {
        let mut lineas = energia.lines().map(str::trim);
        lineas
            .find_map(|l| l.strip_prefix(clave))
            .is_some_and(|v| v.trim() == "1")
    };
    Some(Carga {
        programas: por_programa(&procesos),
        nucleos: std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
        bajo_consumo: de_energia("lowpowermode") || de_energia("powermode"),
        caliente: calor.contains("CPU_Speed_Limit") && !calor.contains("CPU_Speed_Limit \t= 100"),
    })
}

/// Junta los procesos de cada app: un navegador son cincuenta.
fn por_programa(procesos: &str) -> Vec<Programa> {
    let mut juntos: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for linea in procesos.lines() {
        let linea = linea.trim_start();
        let Some((cpu, resto)) = linea.split_once(' ') else {
            continue;
        };
        let Some((kb, ruta)) = resto.trim_start().split_once(' ') else {
            continue;
        };
        let (Ok(cpu), Ok(kb)) = (cpu.parse::<f64>(), kb.parse::<u64>()) else {
            continue;
        };
        let suma = juntos.entry(de_quien(ruta.trim())).or_default();
        suma.0 += cpu;
        suma.1 += kb * 1024;
    }
    let mut hay: Vec<Programa> = juntos
        .into_iter()
        .map(|(nombre, (procesador, bytes))| Programa {
            nombre,
            procesador,
            bytes,
        })
        .collect();
    // Medio núcleo pesa como un par de gigas: lo que ahoga puede ser cualquiera de las dos cosas.
    hay.sort_by(|a, b| {
        let pesa = |p: &Programa| p.procesador + p.bytes as f64 / 4e7;
        pesa(b).total_cmp(&pesa(a))
    });
    hay.truncate(PROGRAMAS);
    hay
}

/// La app de la que es un proceso, por el primer paquete de su ruta; si no, su nombre.
fn de_quien(ruta: &str) -> String {
    let app = ruta.split('/').find_map(undaload_sistema::sin_app);
    app.or_else(|| ruta.rsplit('/').next())
        .unwrap_or(ruta)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_proceso_es_de_la_app_en_la_que_esta() {
        for (ruta, app) in [
            ("/Applications/Faro.app/Contents/MacOS/faro", "Faro"),
            ("/Applications/Otro Faro.APP/Contents/MacOS/x", "Otro Faro"),
            ("/usr/sbin/faro", "faro"),
        ] {
            assert_eq!(de_quien(ruta), app);
        }
    }

    #[test]
    fn se_entiende_por_donde_suena() {
        let con = |tipo: &str| {
            format!(
                r#"{{"SPAudioDataType":[{{"_items":[
                {{"_name":"Micro","coreaudio_default_audio_input_device":"spaudio_yes","coreaudio_device_transport":"coreaudio_device_type_builtin"}},
                {{"_name":"x","coreaudio_default_audio_output_device":"spaudio_yes","coreaudio_device_transport":"coreaudio_device_type_{tipo}"}}]}}]}}"#
            )
        };
        let volumen = "output volume:69, input volume:44, alert volume:100, output muted:false";
        let s = entender_sonido(&con("hdmi"), volumen).expect("suena");
        assert_eq!(
            (s.salida, s.volumen, s.callado),
            (Salida::Pantalla, Some(69), false)
        );
        // Una pantalla no deja cambiarlo: macOS dice que no hay valor.
        let sin = "output volume:missing value, input volume:44, alert volume:100, output muted:missing value";
        let s = entender_sonido(&con("builtin"), sin).expect("suena");
        assert_eq!(
            (s.salida, s.volumen, s.callado),
            (Salida::DelMac, None, false)
        );
        assert!(entender_sonido("{}", volumen).is_none());
    }

    #[test]
    fn un_disco_sin_montar_se_ve_y_su_arranque_no() {
        let json = r#"{"AllDisksAndPartitions":[
            {"DeviceIdentifier":"disk4","Content":"GUID_partition_scheme","Size":1000,"Partitions":[
                {"DeviceIdentifier":"disk4s1","Content":"EFI","Size":2},
                {"DeviceIdentifier":"disk4s2","Content":"Apple_HFS","VolumeName":"Copias","Size":990}]},
            {"DeviceIdentifier":"disk5","Content":"","Size":10,"APFSVolumes":[
                {"DeviceIdentifier":"disk5s1","VolumeName":"Fotos","MountPoint":"/Volumes/Fotos","Size":10}]}]}"#;
        let v = serde_json::from_str(json).expect("json");
        let hay = entender_discos(&v).expect("discos");
        let visto: Vec<_> = hay.iter().map(|d| (d.nombre.as_str(), d.montado)).collect();
        assert_eq!(visto, [("Copias", false), ("Fotos", true)]);
        // «Fotos» no está en este Mac: no se le achaca lo del disco del sistema.
        assert!(hay.iter().all(|d| d.solo_lee.is_none()));
    }

    #[test]
    fn se_sabe_quien_lo_desvela_y_macos_no_cuenta() {
        let texto = "Listed by owning process:\n   \
             pid 416(bluetoothd): [0x1] 51:12:38 UserIsActive named: \"x\"\n   \
             pid 365(powerd): [0x1] 160:26:04 PreventUserIdleSystemSleep named: \"x\"\n   \
             pid 77(Una App): [0x1] 02:55:35 PreventUserIdleSystemSleep named: \"pid 9(otra): \"\n   \
             pid 78(caffeinate): [0x1] 79:23:29 PreventUserIdleSystemSleep named: \"x\"\n\tDetails: caffeinate\n";
        let hay = entender_desvelo(texto);
        let visto: Vec<_> = hay
            .iter()
            .map(|d| (d.programa.as_str(), d.pid, d.horas))
            .collect();
        assert_eq!(visto, [("caffeinate", 78, 79), ("Una App", 77, 2)]);
    }

    #[test]
    fn los_procesos_de_una_app_se_suman() {
        let ps = " 90.5 1000000 /Applications/Uno.app/Contents/MacOS/Uno\n 80.0 500000 /Applications/Uno.app/Contents/Frameworks/Ayuda.app/Contents/MacOS/Ayuda\n  1.0 2000 /usr/sbin/cosa\nmal\n";
        let hay = por_programa(ps);
        assert_eq!(hay[0].nombre, "Uno");
        assert!((hay[0].procesador - 170.5).abs() < 0.01);
        assert_eq!(hay[0].bytes, 1_500_000 * 1024);
        assert_eq!(hay[1].nombre, "cosa");
    }

    #[test]
    fn el_sitio_dice_la_carpeta_en_la_que_esta_casi_todo() {
        let casa = std::env::temp_dir().join(format!("undaload-sitio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&casa);
        for (r, kb) in [
            ("Movies/Boda/a.mov", 900),
            ("Movies/b.mov", 40),
            ("Documents/c.txt", 200),
        ] {
            let ruta = casa.join(r);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(ruta, vec![7_u8; kb * 1024]).expect("archivo");
        }
        std::os::unix::fs::symlink("/usr", casa.join("Movies/fuera")).expect("enlace");
        let s = sitio(&casa);
        assert_eq!(s.carpetas[0].ruta, casa.join("Movies/Boda"));
        assert!((900 * 1024..2_000 * 1024).contains(&s.carpetas[0].bytes));
        assert_eq!(s.carpetas[1].ruta, casa.join("Documents"));
        assert!(!s.a_medias);
        let _ = std::fs::remove_dir_all(&casa);
    }

    #[test]
    fn el_dns_que_se_mira_es_el_de_la_conexion_por_la_que_se_sale() {
        let ruta =
            "   route to: default\n    gateway: 192.168.1.1\n  interface: en7\n      flags: <UP>\n";
        let orden = "An asterisk (*) denotes that a network service is disabled.\n\
                     (1) USB 10/100/1000 LAN\n(Hardware Port: USB 10/100/1000 LAN, Device: en7)\n\n\
                     (2) Wi-Fi\n(Hardware Port: Wi-Fi, Device: en0)\n";
        assert_eq!(aparato_de_salida(ruta), Some("en7"));
        assert_eq!(servicio_de(orden, "en7"), Some("USB 10/100/1000 LAN"));
        assert_eq!(servicio_de(orden, "en0"), Some("Wi-Fi"));
        assert_eq!(servicio_de(orden, "en"), None);
        assert_eq!(aparato_de_salida("route: not in table"), None);
    }

    #[test]
    fn el_aparato_del_wifi_sale_de_la_lista() {
        let lista = "\nHardware Port: Ethernet\nDevice: en5\n\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: x\n";
        assert_eq!(aparato_del_wifi(lista).as_deref(), Some("en0"));
        assert_eq!(
            aparato_del_wifi("Hardware Port: Wi-Fi\nDevice: en0; rm"),
            None
        );
    }

    /// Con los programas de verdad, y sin comparar con nada de este Mac: que se entienda lo que dicen hoy.
    #[tokio::test]
    async fn este_macos_contesta_como_se_espera() {
        assert!(carga().await.is_some_and(|c| !c.programas.is_empty()));
        assert!(desvelan().await.is_some());
        assert!(externos().await.is_some());
    }
}
