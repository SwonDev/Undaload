//! Los juegos que se abren con `ScummVM`: deja listos sus datos y los abre con el programa oficial.
//!
//! Se parte de los `zip` ya bajados. De cada uno se aparta una copia, se exige que su huella sea la
//! publicada y que el análisis la dé por limpia, y solo esa copia se descomprime. Los datos van a una
//! carpeta de la app, no a la de descargas: ahí nadie los mueve sin querer, y se rehacen cuando falten.

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::Result;
use crate::descomprimir::{Como, Cupo, marcar, repasar};
use crate::escaneo_local::LimitesExtraccion;
use crate::fallos::{Sirve, con_arreglo};
use crate::gate::Gate;
use crate::instalar;
use crate::salud::Tirado;

/// Cómo se llama el programa que los abre y con qué se le reconoce.
const PROGRAMA: (&str, &str) = ("ScummVM.app", "org.scummvm.app");
/// El equipo con el que lo firma su proyecto, visto en su imagen oficial. El de Homebrew es ese mismo.
const EQUIPO: &str = "W5BM726PG6";
/// Lo que ocupa descargarlo, más o menos, para decirlo antes.
pub const BYTES: u64 = 169_280_944;
/// Un juego en CD tarda; el análisis ya ha puesto el tope de tamaño.
const TIEMPO: Duration = Duration::from_secs(600);

/// Un archivo bajado y la huella que publica quien lo reparte.
#[derive(Clone, Debug)]
pub struct Bajado {
    /// Dónde está.
    pub ruta: PathBuf,
    /// Su SHA-256, en hexadecimal y en minúsculas.
    pub sha256: String,
}

/// Dónde está `ScummVM` en este Mac, si está. Con ese nombre pero otra identidad no es él.
///
/// # Errors
/// Si el único que hay dice que lo es y no lleva la firma de su proyecto. Quizá lo ha compilado la persona,
/// y quizá lo ha puesto otro para que se abra en su lugar: no se abre ni se sustituye sin contárselo.
pub async fn programa(aplicaciones: &[PathBuf]) -> Result<Option<PathBuf>> {
    let mut sin_su_firma = None;
    for carpeta in aplicaciones {
        let app = carpeta.join(PROGRAMA.0);
        let suya = instalar::identificador_de(&app).await;
        if suya.as_deref() != Some(PROGRAMA.1) {
            continue;
        }
        match exigir_su_firma(&app).await {
            Ok(()) => return Ok(Some(app)),
            Err(e) => sin_su_firma = sin_su_firma.or(Some(e)),
        }
    }
    sin_su_firma.map_or(Ok(None), Err)
}

/// Lleva a la Papelera el `ScummVM` oficial que se ha estropeado: así se puede poner otro en su sitio. El que ha compilado
/// la persona no dice ser del proyecto, y no se toca.
pub async fn retirar_el_danado(aplicaciones: &[PathBuf]) -> Vec<Tirado> {
    let mut tirados = Vec::new();
    for carpeta in aplicaciones {
        let app = carpeta.join(PROGRAMA.0);
        let es_el = instalar::identificador_de(&app).await.as_deref() == Some(PROGRAMA.1);
        if !es_el || !danado(&app, EQUIPO).await {
            continue;
        }
        let fin = tokio::task::spawn_blocking(move || crate::salud::tirar_lo_de(&app, &app)).await;
        match fin.map_err(|e| crate::fallos::causa(&e)).flatten() {
            Ok(suyo) => tirados.push(suyo),
            Err(e) => undaload_sistema::diario::anotar("juegos", e),
        }
    }
    tirados
}

/// ¿Dice ser de ese equipo y su contenido ya no es el que firmó?
async fn danado(app: &Path, equipo: &str) -> bool {
    if instalar::equipo_que_dice(app).await.as_deref() != Some(equipo) {
        return false;
    }
    let comprobado = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await;
    // Con 1 lo ha mirado y no cuadra. Cualquier otro fallo es de la comprobación, y no dice nada de la app.
    comprobado.is_ok_and(|fin| fin.code() == Some(1))
}

/// El identificador lo escribe cualquiera; la firma, no.
async fn exigir_su_firma(app: &Path) -> Result<()> {
    if matches!(instalar::equipo_de(app).await, Ok(Some(equipo)) if equipo == EQUIPO) {
        return Ok(());
    }
    let donde = app.parent().unwrap_or(app).display();
    Err(format!(
        "El ScummVM que tienes en {donde} no lleva la firma de su proyecto. Si lo has compilado tú, sigue \
         funcionando: ábrelo desde el Finder. Para jugar desde aquí, llévalo a otra carpeta y vuelve a \
         pulsar Jugar: se instalará el oficial"
    )
    .into())
}

/// Deja en `destino` lo que traen los archivos, junto. Si ya estaba, no hace nada.
///
/// # Errors
/// Si alguno no es el publicado, no sale limpio, no se puede abrir o no cabe.
pub async fn preparar(
    archivos: &[Bajado],
    gate: &Gate,
    trabajo: &Path,
    destino: &Path,
) -> Result<()> {
    if destino.is_dir() {
        return Ok(());
    }
    let padre = destino.parent().ok_or("No hay carpeta para los juegos")?;
    tokio::fs::create_dir_all(padre).await?;
    let mut apartados = Vec::new();
    for a in archivos {
        let (abierto, copia) = instalar::apartar_zip(&a.ruta, gate, trabajo).await?;
        let (ruta, esperada) = (copia.clone(), a.sha256.clone());
        let igual =
            tokio::task::spawn_blocking(move || crate::hash::sha256_archivo(&ruta)).await??;
        if igual != esperada {
            return Err("El archivo no es el que publica su autor: no se abre".into());
        }
        apartados.push((abierto, copia));
    }
    let destino = destino.to_owned();
    tokio::task::spawn_blocking(move || {
        let copias: Vec<&Path> = apartados.iter().map(|(_, c)| c.as_path()).collect();
        juntar(&copias, &destino)
    })
    .await?
}

/// Carpeta a medias: si algo falla, no queda nada.
struct AMedias(PathBuf);

impl Drop for AMedias {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn juntar(zips: &[&Path], destino: &Path) -> Result<()> {
    let padre = destino.parent().ok_or("No hay carpeta para el juego")?;
    let oculta = AMedias(crate::de_paso::carpeta(padre, "juego")?);
    let junto = oculta.0.join("junto");
    std::fs::create_dir_all(&junto)?;
    let mut cupo = Cupo::default();
    for (i, zip) in zips.iter().enumerate() {
        let suyo = oculta.0.join(i.to_string());
        std::fs::create_dir_all(&suyo)?;
        let limites = LimitesExtraccion {
            tiempo_max: TIEMPO,
            ..LimitesExtraccion::por_defecto()
        };
        cupo.sacar(zip, &suyo, limites, Como::default())?;
        repasar(&suyo, &suyo.canonicalize()?, false)?;
        for entrada in std::fs::read_dir(raiz(&suyo)?)? {
            let entrada = entrada?;
            let sitio = junto.join(entrada.file_name());
            // Los «léeme» se repiten: vale el del juego, que va delante.
            if entrada.file_name() != "__MACOSX" && sitio.symlink_metadata().is_err() {
                std::fs::rename(entrada.path(), sitio)?;
            }
        }
    }
    if std::fs::read_dir(&junto)?.next().is_none() {
        return Err(con_arreglo(
            Sirve::OtraCopia,
            "el archivo comprimido está vacío",
        ));
    }
    dejar_escribir(&junto)?;
    marcar(&junto)?;
    std::fs::rename(&junto, destino)?;
    Ok(())
}

/// Hay juegos que vienen con sus archivos de solo lectura, y a esos macOS no deja ponerles la marca de
/// descargados.
fn dejar_escribir(carpeta: &Path) -> Result<()> {
    for entrada in std::fs::read_dir(carpeta)? {
        let ruta = entrada?.path();
        let datos = ruta.symlink_metadata()?;
        if datos.is_symlink() {
            continue;
        }
        let mut permisos = datos.permissions();
        permisos.set_mode(permisos.mode() | 0o600);
        std::fs::set_permissions(&ruta, permisos)?;
        if datos.is_dir() {
            dejar_escribir(&ruta)?;
        }
    }
    Ok(())
}

/// Dónde empieza el juego: si todo viene en una carpeta, dentro de ella. La de la música conserva su
/// nombre, que es por el que se la busca.
fn raiz(carpeta: &Path) -> Result<PathBuf> {
    let mut entradas = std::fs::read_dir(carpeta)?
        .flatten()
        .filter(|e| e.file_name() != "__MACOSX");
    Ok(match (entradas.next(), entradas.next()) {
        (Some(unica), None)
            if unica.file_type().is_ok_and(|t| t.is_dir()) && unica.file_name() != "audio" =>
        {
            unica.path()
        }
        _ => carpeta.to_owned(),
    })
}

/// La carpeta de un juego que abre `ScummVM`, si `ruta` lo es, está dentro o la lleva dentro. Se reconoce por los archivos
/// que trae siempre; los que no se conocen no se ofrecen. Solo mira nombres: no abre ni toca nada.
#[must_use]
pub fn carpeta_de_un_juego(ruta: &Path) -> Option<PathBuf> {
    let carpeta = if ruta.is_dir() { ruta } else { ruta.parent()? };
    if lo_trae(carpeta) {
        return Some(carpeta.to_owned());
    }
    let dentro = raiz(carpeta).ok()?;
    (ruta.is_dir() && dentro != carpeta && lo_trae(&dentro)).then_some(dentro)
}

/// Más de estos archivos no los tiene ningún juego de estos: es otra cosa, y leerla entera tardaría.
const CABEN: usize = 5_000;

fn lo_trae(carpeta: &Path) -> bool {
    /// Con todos los de una línea, lo es.
    const SENAS: &[&[&str]] = &[
        // LucasArts: los que no se llaman como el juego.
        &["00.lfl", "01.lfl"],
        &["monster.sou"],
        // Sierra.
        &["resource.map", "resource.000"],
        &["resource.map", "resource.001"],
        &["logdir", "picdir", "viewdir"],
        // Bajo un cielo de acero, Flight of the Amazon Queen, Lure of the Temptress y Drascula.
        &["sky.dnr", "sky.dsk"],
        &["queen.1"],
        &["queen.1c"],
        &["disk1.vga", "disk2.vga"],
        &["packet.001", "drascula.exe"],
        // Broken Sword, Simon the Sorcerer, Mundodisco, DreamWeb y Blade Runner.
        &["swordres.rif"],
        &["general.clu", "text.clu"],
        &["simon.gme"],
        &["simon2.gme"],
        &["dw.scn"],
        &["dreamweb.r00"],
        &["startup.mix", "hdframes.dat"],
    ];
    let Ok(entradas) = std::fs::read_dir(carpeta) else {
        return false;
    };
    let mut hay = HashSet::new();
    for e in entradas.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            hay.insert(e.file_name().to_string_lossy().to_lowercase());
        }
        if hay.len() > CABEN {
            return false;
        }
    }
    let todos = |senas: &&[&str]| senas.iter().all(|s| hay.contains(*s));
    // Los demás de LucasArts se llaman como el juego: «MONKEY2.000» y «MONKEY2.001», «COMI.LA0» y «COMI.LA1». Un archivo
    // partido en trozos sigue con el «.002».
    let parejas = [
        ("000", "001", Some("002")),
        ("la0", "la1", None),
        ("he0", "he1", None),
    ];
    SENAS.iter().any(todos)
        || hay
            .iter()
            .filter_map(|n| n.rsplit_once('.'))
            .any(|(nombre, fin)| {
                parejas.iter().any(|(uno, dos, sobra)| {
                    fin == *uno
                        && hay.contains(&format!("{nombre}.{dos}"))
                        && !sobra.is_some_and(|s| hay.contains(&format!("{nombre}.{s}")))
                })
            })
}

/// Con lo que `ScummVM` empieza si nunca se ha abierto; a quien ya lo usa no le cambia nada. Sin esto,
/// la primera vez pregunta por sus actualizaciones y el juego espera detrás: se le deja mirarlas cada
/// semana.
const DE_ENTRADA: &str = "[scummvm]\nupdates_check=604800\ngui_language=es\n";

/// Escribe esa configuración en la carpeta de los juegos de la app, nunca en la de la persona, y dice dónde.
fn de_entrada(juegos: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(juegos)?;
    // Oculta, para que [`barrer`] no la tome por un juego.
    let ruta = juegos.join(".de-entrada.ini");
    std::fs::write(&ruta, DE_ENTRADA)?;
    Ok(ruta)
}

/// Lo que se le dice a `ScummVM`: mira en esta carpeta, y abre el juego que haya, en este idioma. Si no se sabe cuál trae,
/// lo mira él.
fn argumentos(datos: &Path, entrada: &Path, idioma: &str) -> Vec<OsString> {
    let con = |nombre: &str, ruta: &Path| {
        let mut dicho = OsString::from(nombre);
        dicho.push(ruta);
        dicho
    };
    let mut dichos = vec![con("--initial-cfg=", entrada), con("--path=", datos)];
    if !idioma.is_empty() {
        dichos.push(format!("--language={idioma}").into());
    }
    dichos.push("--auto-detect".into());
    dichos
}

/// Abre el juego que hay en `datos`; `juegos` es la carpeta de la app. Pasa por `open`, como si se pulsara el programa: así
/// la primera apertura la sigue decidiendo macOS. Espera con `-W` para poder contar cuánto dura la sesión.
///
/// Devuelve `Some(child)` si sigue abierto pasados unos instantes, o `None` si ya salió bien.
///
/// # Errors
/// Si el programa ya no lleva su firma o macOS no puede abrirlo.
pub async fn abrir_esperando(
    programa: &Path,
    datos: &Path,
    juegos: &Path,
    idioma: &str,
) -> Result<Option<tokio::process::Child>> {
    // Desde que se encontró han podido pasar minutos de descarga.
    exigir_su_firma(programa).await?;
    let entrada = de_entrada(juegos)?;
    let mut hijo = Command::new("/usr/bin/open")
        .arg("-W")
        .arg("-n")
        .arg("-a")
        .arg(programa)
        .arg("--args")
        .args(argumentos(datos, &entrada, idioma))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Ok(fin) = tokio::time::timeout(std::time::Duration::from_millis(400), hijo.wait()).await
    {
        return if fin?.success() {
            Ok(None)
        } else {
            Err("macOS no ha podido abrir ScummVM".into())
        };
    }
    Ok(Some(hijo))
}

/// Manda a la Papelera los datos de los juegos cuya descarga ya no está. Las partidas guardadas las lleva `ScummVM` en
/// su carpeta y no se tocan. Dice lo que se ha llevado, para apuntarlo.
pub fn barrer(carpeta: &Path, vivos: &HashSet<String>) -> Vec<Tirado> {
    let mut tirados = Vec::new();
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        // Lo oculto se está preparando ahora mismo.
        if !nombre.starts_with('.') && !vivos.contains(&nombre) {
            match crate::desinstalar::tirar_juego(&entrada.path(), "Juego de ScummVM") {
                Ok(tirado) => tirados.push(tirado),
                Err(e) => undaload_sistema::diario::anotar("juegos", e),
            }
        }
    }
    tirados
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Store, VeredictoMalware};
    use std::process::Command as Orden;

    fn base(nombre: &str) -> PathBuf {
        let b =
            std::env::temp_dir().join(format!("undaload-partidas-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("carpeta");
        b.canonicalize().expect("carpeta")
    }

    fn zip(en: &Path, nombre: &str, archivos: &[(&str, &str)]) -> Bajado {
        let origen = en.join(format!("{nombre}-origen"));
        for (ruta, texto) in archivos {
            let ruta = origen.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
            std::fs::write(ruta, texto).expect("escribir");
        }
        let ruta = en.join(format!("{nombre}.zip"));
        let bien = Orden::new("/usr/bin/tar")
            .args(["-a", "-c", "-f"])
            .arg(&ruta)
            .args(
                std::fs::read_dir(&origen)
                    .expect("origen")
                    .flatten()
                    .map(|e| e.file_name()),
            )
            .current_dir(&origen)
            .status()
            .expect("tar");
        assert!(bien.success());
        Bajado {
            sha256: crate::hash::sha256_archivo(&ruta).expect("huella"),
            ruta,
        }
    }

    fn analizador(limpios: &[&Bajado]) -> Gate {
        let store = Store::en_memoria().expect("registro");
        for b in limpios {
            store
                .guardar_en_cache(&b.sha256, VeredictoMalware::Limpio, &["prueba".to_owned()])
                .expect("caché");
        }
        Gate::nueva(store, std::env::temp_dir())
    }

    /// Los nombres son los que traen de verdad. Nada se abre ni se cambia: solo se miran.
    #[test]
    fn se_reconoce_la_carpeta_de_un_juego_y_no_otra() {
        let b = base("carpeta");
        let con = |nombre: &str, archivos: &[&str]| {
            let c = b.join(nombre);
            std::fs::create_dir_all(&c).expect("carpeta");
            for a in archivos {
                std::fs::write(c.join(a), "x").expect("archivo");
            }
            c
        };
        for (nombre, archivos) in [
            ("Monkey Island 2", &["MONKEY2.000", "MONKEY2.001"][..]),
            ("The Curse", &["COMI.LA0", "comi.la1"]),
            ("Cuaderno", &["resource.MAP", "RESOURCE.001", "léeme.txt"]),
            ("Cielo", &["sky.dnr", "sky.dsk"]),
        ] {
            let c = con(nombre, archivos);
            assert_eq!(carpeta_de_un_juego(&c).as_ref(), Some(&c), "{nombre}");
            // Desde uno de sus archivos también se llega a ella.
            assert_eq!(carpeta_de_un_juego(&c.join(archivos[0])), Some(c));
        }
        let envuelta = b.join("Copia");
        let dentro = con("Copia/Drascula", &["PACKET.001", "Drascula.exe"]);
        assert_eq!(carpeta_de_un_juego(&envuelta), Some(dentro));
        for (nombre, archivos) in [
            ("Partido", &["cine.000", "cine.001", "cine.002"][..]),
            ("Fotos", &["a.jpg", "b.jpg"]),
            ("Suelto", &["RESOURCE.MAP"]),
            ("Vacía", &[]),
        ] {
            assert_eq!(
                carpeta_de_un_juego(&con(nombre, archivos)),
                None,
                "{nombre}"
            );
        }
        assert_eq!(carpeta_de_un_juego(&b.join("no está")), None);
        // Sin saber el idioma no se le dice ninguno.
        let dice = |idioma| format!("{:?}", argumentos(&b, &b, idioma));
        assert!(dice("es").contains("--language=es") && !dice("").contains("--language"));
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn junta_el_juego_con_sus_anadidos_y_no_lo_repite() {
        let b = base("junta");
        let juego = zip(
            &b,
            "juego",
            &[("Packet.001", "datos"), ("readme.txt", "del juego")],
        );
        let musica = zip(&b, "musica", &[("audio/track1.ogg", "son")]);
        let textos = zip(
            &b,
            "textos",
            &[
                ("textos-1.1/PACKET.002", "es"),
                ("textos-1.1/readme.txt", "otro"),
            ],
        );
        let gate = analizador(&[&juego, &musica, &textos]);
        let destino = b.join("juegos/clave");
        let todos = [juego, musica, textos];
        preparar(&todos, &gate, &b.join("tmp"), &destino)
            .await
            .expect("se prepara");
        let lee = |r: &str| std::fs::read_to_string(destino.join(r)).ok();
        assert_eq!(lee("Packet.001").as_deref(), Some("datos"));
        assert_eq!(lee("PACKET.002").as_deref(), Some("es"));
        assert_eq!(lee("audio/track1.ogg").as_deref(), Some("son"));
        assert_eq!(lee("readme.txt").as_deref(), Some("del juego"));
        // Ni copias ni carpetas a medias.
        assert_eq!(std::fs::read_dir(b.join("tmp")).expect("tmp").count(), 0);
        assert_eq!(
            std::fs::read_dir(b.join("juegos")).expect("juegos").count(),
            1
        );
        // Con el juego ya listo no hacen falta los archivos.
        std::fs::remove_file(&todos[0].ruta).expect("borrar");
        preparar(&todos, &gate, &b.join("tmp"), &destino)
            .await
            .expect("ya estaba");
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn un_archivo_de_solo_lectura_no_impide_jugar() {
        let b = base("lectura");
        let origen = b.join("disco-origen");
        std::fs::create_dir_all(&origen).expect("carpeta");
        let disco = origen.join("DISCO.DSK");
        std::fs::write(&disco, "datos").expect("escribir");
        std::fs::set_permissions(&disco, std::fs::Permissions::from_mode(0o444)).expect("permisos");
        let juego = zip(&b, "disco", &[]);
        let gate = analizador(&[&juego]);
        let destino = b.join("juegos/x");
        preparar(&[juego], &gate, &b.join("tmp"), &destino)
            .await
            .expect("se prepara");
        assert!(destino.join("DISCO.DSK").is_file());
        let _ = std::fs::remove_dir_all(&b);
    }

    #[tokio::test]
    async fn sin_la_huella_publicada_no_se_abre_nada() {
        let b = base("huella");
        let bueno = zip(&b, "bueno", &[("a", "a")]);
        let gate = analizador(&[&bueno]);
        let cambiado = Bajado {
            sha256: "0".repeat(64),
            ..bueno
        };
        let destino = b.join("juegos/x");
        let error = preparar(&[cambiado], &gate, &b.join("tmp"), &destino)
            .await
            .expect_err("no es el publicado");
        assert!(
            error.to_string().contains("no es el que publica"),
            "{error}"
        );
        assert!(!destino.exists());
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Bastaba con declarar el identificador para que se abriera en su lugar.
    ///
    /// Con `UNDALOAD_SCUMMVM=/ruta/ScummVM.app` comprueba además el oficial.
    #[tokio::test]
    async fn solo_vale_el_programa_autentico() {
        let b = base("programa");
        let app = |en: &str, id: &str| {
            let dentro = b.join(en).join("ScummVM.app/Contents");
            std::fs::create_dir_all(&dentro).expect("carpeta");
            std::fs::write(
                dentro.join("Info.plist"),
                format!(
                    r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"#
                ),
            )
            .expect("escribir");
        };
        app("otra", "com.otra");
        app("sin firma", "org.scummvm.app");
        app("firmada en casa", "org.scummvm.app");
        let hecha = b.join("firmada en casa/ScummVM.app");
        std::fs::create_dir_all(hecha.join("Contents/MacOS")).expect("carpeta");
        std::fs::copy("/usr/bin/true", hecha.join("Contents/MacOS/ScummVM")).expect("programa");
        let firma = Orden::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&hecha)
            .output()
            .expect("codesign");
        assert!(firma.status.success(), "{firma:?}");
        let en = |lista: &[&str]| lista.iter().map(|c| b.join(c)).collect::<Vec<_>>();
        let hay = programa(&en(&["vacia", "otra"])).await;
        assert_eq!(hay.expect("no está"), None);
        for falsa in ["sin firma", "firmada en casa"] {
            let dicho = programa(&en(&["otra", falsa])).await;
            let dicho = dicho.expect_err("no es el suyo").to_string();
            assert!(
                dicho.contains(falsa) && dicho.contains("compilado tú"),
                "{dicho}"
            );
            let datos = b.join("juegos/uno");
            std::fs::create_dir_all(&datos).expect("datos");
            let app = b.join(falsa).join("ScummVM.app");
            let abierta = abrir_esperando(&app, &datos, &b.join("juegos"), "es").await;
            assert_eq!(abierta.expect_err("no se abre").to_string(), dicho);
            assert!(retirar_el_danado(&en(&["otra", falsa])).await.is_empty());
            assert!(app.is_dir(), "lo que puede ser de la persona no se quita");
        }
        if let Some(oficial) = std::env::var_os("UNDALOAD_SCUMMVM").map(PathBuf::from) {
            let mut donde = en(&["sin firma"]);
            donde.push(oficial.parent().expect("carpeta").to_owned());
            assert_eq!(programa(&donde).await.expect("es el suyo"), Some(oficial));
        }
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Con `UNDALOAD_FIRMADA=/ruta/Una.app`, una app pequeña firmada por alguien: se copia, y se estropea la copia.
    #[tokio::test]
    #[ignore = "necesita una app firmada"]
    async fn en_vivo_una_estropeada_se_distingue_de_una_entera() {
        let suya = PathBuf::from(std::env::var_os("UNDALOAD_FIRMADA").expect("una app"));
        let b = base("estropeada");
        let app = b.join("Copia.app");
        let copiada = Orden::new("/bin/cp")
            .arg("-cR")
            .arg(&suya)
            .arg(&app)
            .status();
        assert!(copiada.expect("cp").success());
        let equipo = instalar::equipo_que_dice(&app).await.expect("con equipo");
        assert!(!danado(&app, &equipo).await, "entera");
        std::fs::write(app.join("Contents/Resources/de-mas.txt"), "x").expect("estropearla");
        assert!(danado(&app, &equipo).await, "estropeada");
        assert!(!danado(&app, "OTROEQUIPO").await, "de otro no se dice nada");
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn se_abre_la_carpeta_del_juego_aunque_lleve_espacios() {
        let dichos = argumentos(
            Path::new("/Users/a b/juegos/x"),
            Path::new("/Users/a b/juegos/.e.ini"),
            "es",
        );
        assert_eq!(
            dichos,
            [
                "--initial-cfg=/Users/a b/juegos/.e.ini",
                "--path=/Users/a b/juegos/x",
                "--language=es",
                "--auto-detect"
            ]
        );
    }

    #[test]
    fn solo_se_borran_los_datos_de_lo_que_ya_no_esta() {
        let b = base("barrer");
        for c in ["vivo", "ido", ".undaload-juego-1-otro"] {
            std::fs::create_dir_all(b.join(c)).expect("carpeta");
        }
        let tirados = barrer(&b, &HashSet::from(["vivo".to_owned()]));
        assert_eq!(tirados.len(), 1, "y se dice, para apuntarlo");
        assert!(b.join("vivo").exists() && b.join(".undaload-juego-1-otro").exists());
        assert!(!b.join("ido").exists());
        let _ = std::fs::remove_dir_all(&b);
    }

    /// Los juegos y el programa de verdad, por el análisis de la app y con lo mismo que se le dice a
    /// `ScummVM` al abrirlos; solo cambian la configuración y la pantalla, que es simulada.
    ///
    /// `UNDALOAD_JUEGOS` es una carpeta con los archivos de abajo, el `.dmg` y `dmg/ScummVM.app`;
    /// `UNDALOAD_FIRMAS`, una copia de las firmas de ClamAV.
    #[tokio::test]
    #[ignore = "necesita los juegos y ScummVM bajados"]
    async fn en_vivo_todos_salen_limpios_y_arrancan() {
        const JUEGOS: [(&[&str], &str); 10] = [
            (&["lure-es-1.1.zip"], "es"),
            (
                &[
                    "drascula-1.0.zip",
                    "drascula-audio-2.0.zip",
                    "drascula-int-1.1.zip",
                ],
                "es",
            ),
            (&["bass-f.zip"], "es"),
            (&["got.zip"], "en"),
            (&["nip.zip"], "en"),
            (&["sol.zip"], "es"),
            (&["mys.zip"], "en"),
            (&["fotaq.zip"], "en"),
            (&["dream.zip"], "en"),
            (&["sfinx.zip"], "en"),
        ];
        let bajados = PathBuf::from(std::env::var("UNDALOAD_JUEGOS").expect("carpeta"));
        let firmas = std::env::var("UNDALOAD_FIRMAS").expect("copia de las firmas");
        let b = base("vivo");
        let gate = Gate::nueva(Store::en_memoria().expect("registro"), b.join("cuarentena"))
            .con_firmas(&crate::firmas::Firmas::nueva(firmas));
        let app = programa(&[bajados.join("dmg")])
            .await
            .expect("firma")
            .expect("ScummVM");
        let mut fallos = Vec::new();
        let limpio = |nombre: String| {
            let (gate, ruta) = (&gate, bajados.join(&nombre));
            async move {
                let r = crate::verificacion::verificar_contenido(gate, &nombre, &ruta)
                    .await
                    .expect("se analiza");
                let bien = r.aislados.is_empty()
                    && r.sin_aislar.is_empty()
                    && r.dudosos.is_empty()
                    && r.sin_analizar.is_empty()
                    && !r.parcial;
                (!bien).then(|| format!("{nombre} no sale limpio: {r:?}"))
            }
        };
        let imagen = std::fs::read_dir(&bajados)
            .expect("carpeta")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.ends_with(".dmg"))
            .expect("el .dmg");
        fallos.extend(limpio(imagen.clone()).await);
        match instalar::buscar(&bajados.join(&imagen), &gate, &b.join("tmp"), &b).await {
            Ok(instalar::Hallado::App(p)) => println!("{imagen}: {:?} {}", p.firma, p.sin_dudas()),
            otro => fallos.push(format!("{imagen}: {otro:?}")),
        }
        for (nombres, idioma) in JUEGOS {
            let antes = std::time::Instant::now();
            for n in nombres {
                fallos.extend(limpio((*n).to_owned()).await);
            }
            let archivos: Vec<Bajado> = nombres
                .iter()
                .map(|n| {
                    let ruta = bajados.join(n);
                    let sha256 = crate::hash::sha256_archivo(&ruta).expect("huella");
                    Bajado { ruta, sha256 }
                })
                .collect();
            let datos = b.join("juegos").join(nombres[0]);
            if let Err(e) = preparar(&archivos, &gate, &b.join("tmp"), &datos).await {
                fallos.push(format!("{}: {e}", nombres[0]));
                continue;
            }
            let mut config = OsString::from("--config=");
            config.push(b.join("scummvm.ini"));
            let diario = b.join("salida.txt");
            let mut dice = String::new();
            let entrada = de_entrada(&b.join("juegos")).expect("configuración");
            let mut arranca = None;
            // La pantalla simulada falla al azar antes de empezar («SDL_BlitSurface»): eso se repite.
            for _ in 0..8 {
                let _ = std::fs::remove_file(b.join("scummvm.ini"));
                let _ = std::fs::remove_file(&diario);
                // Con `script` lo que dice se ve al momento, como en un Terminal.
                let mut proceso = Orden::new("/usr/bin/script")
                    .args(["-q", "-F"])
                    .arg(&diario)
                    .arg(app.join("Contents/MacOS/scummvm"))
                    .arg(&config)
                    .arg("--gfx-mode=surfacesdl")
                    .args(argumentos(&datos, &entrada, idioma))
                    .env("SDL_VIDEODRIVER", "dummy")
                    .env("SDL_AUDIODRIVER", "dummy")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .spawn()
                    .expect("scummvm");
                for _ in 0..200 {
                    std::thread::sleep(Duration::from_millis(100));
                    dice = String::from_utf8_lossy(&std::fs::read(&diario).unwrap_or_default())
                        .into_owned();
                    if dice.contains("User picked target") || dice.contains("SDL_BlitSurface") {
                        break;
                    }
                }
                // Que siga abierto un rato: elegirlo y caerse no es arrancar.
                std::thread::sleep(Duration::from_secs(2));
                let sigue = proceso.try_wait().expect("proceso").is_none();
                let _ = Orden::new("/usr/bin/pkill")
                    .args(["-9", "-f"])
                    .arg(b.join("scummvm.ini"))
                    .status();
                let _ = proceso.wait();
                arranca = dice
                    .lines()
                    .find(|l| l.starts_with("User picked target"))
                    .filter(|_| sigue)
                    .map(str::to_owned);
                if arranca.is_some() || !dice.contains("SDL_BlitSurface") {
                    break;
                }
            }
            println!(
                "{} [{idioma}] {:?}: {arranca:?}",
                nombres[0],
                antes.elapsed()
            );
            if arranca.is_none() {
                let fin: Vec<&str> = dice.lines().rev().take(4).collect();
                fallos.push(format!("{} no arranca: {fin:?}", nombres[0]));
            }
        }
        let _ = std::fs::remove_dir_all(&b);
        assert!(fallos.is_empty(), "{}", fallos.join("\n"));
    }
}
