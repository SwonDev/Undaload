//! Quita de Aplicaciones un programa que puso ahí la propia app. Va a la Papelera, y lo que haya guardado
//! de la persona se queda donde está, salvo que pida llevárselo también.
//!
//! Solo se ofrecen las carpetas que llevan justo el identificador del programa: es suyo y de nadie más. Las
//! que solo se llaman parecido se dicen y no se tocan. Nada de lo que hay que borrar lo decide una lista de
//! Internet ni el paquete: el identificador lo escribió su autor, y se comprueba antes de formar una ruta.
//!
//! De un juego de `ScummVM` se quitan los datos que la app sacó de su descarga. El programa que lo abre y las
//! partidas guardadas, que son suyas y van mezcladas con las de otros juegos, se quedan.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use crate::apps::{QuienMas, Sitios, es_de_otra};
use crate::instalar::{equipo_de, identificador_de};
use crate::salud::{Tirado, tirar_lo_de};
use crate::store::Instalada;

/// Algo que el programa guarda en la biblioteca de la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resto {
    /// Dónde está.
    pub ruta: PathBuf,
    /// Qué es, con palabras.
    pub que: &'static str,
    /// Cuánto ocupa; de lo que macOS guarda aparte no se sabe, porque macOS preguntaría a la persona solo por mirar.
    pub ocupa: Option<u64>,
}

/// Lo que se sabe de un programa antes de quitarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revisado {
    /// Cuál es.
    pub app: Instalada,
    /// Lo que es suyo con seguridad.
    pub restos: Vec<Resto>,
    /// Lo que se llama como él y podría no serlo: se dice y no se toca.
    pub dudosos: Vec<PathBuf>,
}

/// Por qué no se puede quitar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Impedimento {
    /// Ya no está donde se puso.
    NoEsta,
    /// Hay otra cosa en su sitio.
    EsOtro,
    /// Está abierto.
    Abierto,
    /// macOS no ha dejado, y por qué.
    Fallo(String),
}

/// Cómo ha quedado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quitado {
    /// Lo suyo que se ha quedado donde estaba.
    pub quedan: Vec<PathBuf>,
    /// Lo que se pidió llevar y no se pudo.
    pub fallos: Vec<PathBuf>,
    /// Lo que se ha llevado, para apuntarlo.
    pub tirados: Vec<Tirado>,
}

/// Dónde guarda cada cosa un programa, con su identificador en lugar de `{}`.
pub(crate) const SITIOS: [(&str, &str); 11] = [
    ("Library/Application Support/{}", "Sus datos"),
    (
        "Library/Containers/{}",
        "Sus datos, guardados aparte por macOS",
    ),
    ("Library/Preferences/{}.plist", "Sus ajustes"),
    ("Library/Caches/{}", "Archivos temporales"),
    ("Library/HTTPStorages/{}", "Lo que guardó de sus conexiones"),
    ("Library/HTTPStorages/{}.binarycookies", "Sus sesiones web"),
    ("Library/Cookies/{}.binarycookies", "Sus sesiones web"),
    ("Library/WebKit/{}", "Datos de sus páginas"),
    (
        "Library/Saved Application State/{}.savedState",
        "Cómo estaban sus ventanas",
    ),
    ("Library/Application Scripts/{}", "Sus programas auxiliares"),
    (
        "Library/LaunchAgents/{}.plist",
        "Lo que abre al iniciar sesión",
    ),
];

/// ¿Vale para formar rutas? Con puntos y al menos dos partes, sin nada que lleve a otra carpeta, y que no
/// sea de Apple: en las suyas hay cosas del sistema.
pub(crate) fn vale(identificador: &str) -> bool {
    let partes: Vec<&str> = identificador.split('.').collect();
    identificador.len() <= 155
        && partes.len() >= 2
        && partes.iter().all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        && !identificador.to_ascii_lowercase().starts_with("com.apple.")
}

/// Lo que hay suyo en la carpeta personal.
fn restos_de(app: &Instalada, casa: &Path, quien_mas: &QuienMas) -> (Vec<Resto>, Vec<PathBuf>) {
    // Si hay otra que dice ser la misma, lo guardado puede ser de la otra.
    let mut sitios = Sitios::de_este_mac(casa);
    sitios
        .aplicaciones
        .extend(app.ruta.parent().map(Path::to_path_buf));
    if !vale(&app.identificador) || es_de_otra(&app.identificador, &app.ruta, &sitios, quien_mas) {
        return (Vec::new(), Vec::new());
    }
    let restos: Vec<Resto> = SITIOS
        .iter()
        .map(|(donde, que)| (casa.join(donde.replace("{}", &app.identificador)), *que))
        .filter(|(ruta, _)| ruta.symlink_metadata().is_ok())
        .map(|(ruta, que)| Resto {
            ocupa: (!ruta.starts_with(casa.join("Library/Containers"))).then(|| ocupa(&ruta)),
            ruta,
            que,
        })
        .collect();
    let nombre_llano = !app.nombre.is_empty()
        && !app.nombre.contains('/')
        && !app.nombre.starts_with('.')
        && app.nombre != app.identificador;
    let dudosos = ["Library/Application Support", "Library/Caches"]
        .iter()
        .filter(|_| nombre_llano)
        .map(|donde| casa.join(donde).join(&app.nombre))
        .filter(|ruta| ruta.symlink_metadata().is_ok())
        .collect();
    (restos, dudosos)
}

/// Lo que ocupa, sin seguir enlaces ni pasar de un número de archivos: es para decirlo, no una cuenta.
pub(crate) fn ocupa(ruta: &Path) -> u64 {
    const TOPE: usize = 50_000;
    let (mut suma, mut vistos) = (0, 0);
    let mut pendientes = vec![ruta.to_owned()];
    while let Some(ruta) = pendientes.pop() {
        vistos += 1;
        if vistos > TOPE {
            break;
        }
        let Ok(datos) = ruta.symlink_metadata() else {
            continue;
        };
        if datos.is_dir() {
            let dentro = std::fs::read_dir(&ruta).into_iter().flatten().flatten();
            pendientes.extend(dentro.map(|e| e.path()));
        } else if datos.is_file() {
            suma += datos.len();
        }
    }
    suma
}

/// Comprueba que lo que hay en su sitio es lo que se instaló.
async fn es_ella(app: &Instalada) -> Result<(), Impedimento> {
    match app.ruta.symlink_metadata() {
        Ok(datos) if datos.is_dir() => {}
        Ok(_) => return Err(Impedimento::EsOtro),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Impedimento::NoEsta),
        Err(e) => return Err(Impedimento::Fallo(crate::fallos::causa(&e))),
    }
    // Puede haberse puesto al día sola: la versión cambia, su identificador y quien la firma, no.
    let mismo = identificador_de(&app.ruta).await.as_deref() == Some(app.identificador.as_str());
    if !mismo {
        return Err(Impedimento::EsOtro);
    }
    match equipo_de(&app.ruta).await {
        Ok(equipo) if equipo == app.equipo => Ok(()),
        _ => Err(Impedimento::EsOtro),
    }
}

/// ¿Hay algún proceso que salga de dentro de ella? Sin poder mirarlo no se quita.
pub(crate) async fn abierta(app: &Path) -> Result<bool, Impedimento> {
    let salida = Command::new("/bin/ps")
        .args(["-axo", "comm="])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))?;
    // Con el Mac muy apretado puede no contestar: una lista vacía no dice que esté cerrada.
    if !salida.status.success() || salida.stdout.is_empty() {
        return Err(Impedimento::Fallo(
            "No se ha podido saber si está abierta. Prueba otra vez".to_owned(),
        ));
    }
    let dentro = format!("{}/", app.display());
    Ok(String::from_utf8_lossy(&salida.stdout)
        .lines()
        .any(|l| l.starts_with(&dentro)))
}

/// Mira qué hay que quitar y qué quedaría. No toca nada.
///
/// # Errors
/// Si no está, ya no es la misma o está abierta.
pub async fn mirar(
    app: &Instalada,
    casa: &Path,
    quien_mas: &QuienMas,
) -> Result<Revisado, Impedimento> {
    es_ella(app).await?;
    if abierta(&app.ruta).await? {
        return Err(Impedimento::Abierto);
    }
    let (suya, casa, quien_mas) = (app.clone(), casa.to_owned(), quien_mas.clone());
    let (restos, dudosos) =
        tokio::task::spawn_blocking(move || restos_de(&suya, &casa, &quien_mas))
            .await
            .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))?;
    Ok(Revisado {
        app: app.clone(),
        restos,
        dudosos,
    })
}

/// La manda a la Papelera y, con ella, lo suyo que se haya elegido. Se vuelve a comprobar todo: desde que se
/// preguntó puede haber cambiado.
///
/// # Errors
/// Si no se puede quitar el programa; entonces sus datos siguen donde estaban.
pub async fn quitar(
    app: &Instalada,
    casa: &Path,
    quien_mas: &QuienMas,
    elegidos: &[PathBuf],
) -> Result<Quitado, Impedimento> {
    let revisado = mirar(app, casa, quien_mas).await?;
    let elegidos = elegidos.to_vec();
    tokio::task::spawn_blocking(move || {
        let suya = &revisado.app.ruta;
        let mut fin = Quitado {
            tirados: vec![tirar_lo_de(suya, suya).map_err(Impedimento::Fallo)?],
            ..Quitado::default()
        };
        for resto in revisado.restos {
            // Solo lo que se acaba de comprobar que es suyo: de lo elegido no se fía.
            if !elegidos.contains(&resto.ruta) {
                fin.quedan.push(resto.ruta);
                continue;
            }
            match tirar_lo_de(&resto.ruta, &resto.ruta) {
                Ok(tirado) => fin.tirados.push(tirado),
                Err(e) => {
                    undaload_sistema::diario::anotar("desinstalar", e);
                    fin.fallos.push(resto.ruta);
                }
            }
        }
        fin.quedan.extend(revisado.dudosos);
        Ok(fin)
    })
    .await
    .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))?
}

/// Mira si se puede quitar un juego y dice cuánto ocupa. `programas` es dónde puede estar `ScummVM`: mientras
/// esté abierto puede estar leyéndolo.
///
/// # Errors
/// Si no está, no es una carpeta o el programa está abierto.
pub async fn mirar_juego(carpeta: &Path, programas: &[PathBuf]) -> Result<u64, Impedimento> {
    match carpeta.symlink_metadata() {
        Ok(datos) if datos.is_dir() => {}
        Ok(_) => return Err(Impedimento::EsOtro),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Impedimento::NoEsta),
        Err(e) => return Err(Impedimento::Fallo(crate::fallos::causa(&e))),
    }
    for programa in programas {
        if abierta(programa).await? {
            return Err(Impedimento::Abierto);
        }
    }
    let carpeta = carpeta.to_owned();
    tokio::task::spawn_blocking(move || ocupa(&carpeta))
        .await
        .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))
}

/// Manda los datos de un juego a la Papelera, después de volver a mirarlo.
///
/// # Errors
/// Si no se puede; entonces sigue donde estaba.
pub async fn quitar_juego(
    carpeta: &Path,
    titulo: &str,
    programas: &[PathBuf],
) -> Result<Tirado, Impedimento> {
    mirar_juego(carpeta, programas).await?;
    let (carpeta, titulo) = (carpeta.to_owned(), titulo.to_owned());
    tokio::task::spawn_blocking(move || tirar_juego(&carpeta, &titulo))
        .await
        .map_err(|e| Impedimento::Fallo(crate::fallos::causa(&e)))?
        .map_err(Impedimento::Fallo)
}

/// Lo manda a la Papelera con el nombre del juego: su carpeta se llama con cifras que no dicen nada.
///
/// # Errors
/// Con la causa, y todo donde estaba.
pub(crate) fn tirar_juego(carpeta: &Path, titulo: &str) -> Result<Tirado, String> {
    let causa = |e: std::io::Error| crate::fallos::causa(&e);
    // Oculta y al lado: quien repasa los juegos no la toma por uno.
    let aparte = crate::de_paso::carpeta(carpeta.parent().unwrap_or(carpeta), "quitando")
        .map_err(crate::fallos::en_frase)?;
    let con_nombre = aparte.join(crate::directa::sanear_nombre(titulo));
    let fin = std::fs::rename(carpeta, &con_nombre)
        .map_err(causa)
        .and_then(|()| {
            // Si vuelve, a la carpeta en la que se busca.
            tirar_lo_de(&con_nombre, carpeta).inspect_err(|_| {
                let _ = std::fs::rename(&con_nombre, carpeta);
            })
        });
    let _ = std::fs::remove_dir(&aparte);
    fin
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nombre_de;

    fn nadie_mas() -> QuienMas {
        std::sync::Arc::new(|_| Vec::new())
    }

    fn restos_de(app: &Instalada, casa: &Path) -> (Vec<Resto>, Vec<PathBuf>) {
        super::restos_de(app, casa, &nadie_mas())
    }

    async fn mirar(app: &Instalada, casa: &Path) -> Result<Revisado, Impedimento> {
        super::mirar(app, casa, &nadie_mas()).await
    }

    async fn quitar(app: &Instalada, casa: &Path, con_datos: bool) -> Result<Quitado, Impedimento> {
        let suyo = if con_datos {
            super::mirar(app, casa, &nadie_mas()).await?.restos
        } else {
            Vec::new()
        };
        let elegidos: Vec<PathBuf> = suyo.into_iter().map(|r| r.ruta).collect();
        super::quitar(app, casa, &nadie_mas(), &elegidos).await
    }

    /// Una carpeta personal de mentira, con una app sin firmar dentro.
    struct Casa(PathBuf);

    impl Casa {
        fn nueva(nombre: &str) -> Self {
            let base = std::env::temp_dir().join(format!(
                "undaload-desinstalar-{nombre}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("carpeta");
            Self(base.canonicalize().expect("ruta"))
        }

        fn poner(&self, ruta: &str, contenido: &str) -> PathBuf {
            let ruta = self.0.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("crear");
            std::fs::write(&ruta, contenido).expect("escribir");
            ruta
        }

        fn app(&self, identificador: &str) -> Instalada {
            self.poner(
                "Aplicaciones/Faena.app/Contents/Info.plist",
                &format!(
                    r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{identificador}</string></dict></plist>"#
                ),
            );
            Instalada {
                ruta: self.0.join("Aplicaciones/Faena.app"),
                identificador: identificador.to_owned(),
                nombre: "Faena".to_owned(),
                version: None,
                equipo: None,
                descarga: None,
            }
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Un programa puede decir que es otro que ya se tenía: quitarlo no se lleva lo del otro.
    #[test]
    fn con_otra_del_mismo_identificador_no_se_ofrecen_sus_datos() {
        let casa = Casa::nueva("doble");
        let app = casa.app("org.faena.app");
        casa.poner("Library/Preferences/org.faena.app.plist", "x");
        casa.poner("Library/Caches/Faena/a", "x");
        let (restos, dudosos) = restos_de(&app, &casa.0);
        assert_eq!((restos.len(), dudosos.len()), (1, 1));
        // Fuera de Aplicaciones lo sabe macOS.
        let fuera = casa.poner("Descargas/La buena.app/x", "x");
        let fuera = fuera.parent().expect("paquete").to_owned();
        let quien: QuienMas = std::sync::Arc::new(move |_| vec![fuera.clone()]);
        assert!(super::restos_de(&app, &casa.0, &quien).0.is_empty());
        let ficha = casa.0.join("Aplicaciones/Faena.app/Contents/Info.plist");
        let ficha = std::fs::read_to_string(ficha).expect("ficha");
        casa.poner("Aplicaciones/La de siempre.app/Contents/Info.plist", &ficha);
        assert_eq!(restos_de(&app, &casa.0), (Vec::new(), Vec::new()));
    }

    #[test]
    fn un_identificador_hostil_no_forma_rutas() {
        for malo in [
            "",
            "sin-puntos",
            "../../Documents",
            "org..faena",
            "org.faena/../../..",
            ".org.faena",
            "org.faena.",
            "com.apple.finder",
            "COM.Apple.Safari",
            "org.faéna",
            "org.faena\n",
        ] {
            assert!(!vale(malo), "{malo:?}");
        }
        assert!(vale("org.videolan.vlc") && vale("com.knollsoft.Rectangle-2"));
    }

    #[tokio::test]
    async fn va_a_la_papelera_y_dice_lo_que_se_queda() {
        let casa = Casa::nueva("queda");
        let app = casa.app("org.faena.prueba");
        let suyo = casa.poner(
            "Library/Application Support/org.faena.prueba/datos",
            "12345",
        );
        let ajustes = casa.poner("Library/Preferences/org.faena.prueba.plist", "x");
        let parecido = casa.poner("Library/Application Support/Faena/otra", "y");
        let ajeno = casa.poner("Library/Preferences/org.faena.prueba2.plist", "z");

        let visto = mirar(&app, &casa.0).await.expect("se puede quitar");
        assert_eq!(visto.restos.len(), 2, "{visto:?}");
        assert_eq!(visto.restos[0].ocupa, Some(5));
        assert_eq!(visto.dudosos, [parecido.parent().expect("carpeta")]);

        let fin = quitar(&app, &casa.0, false).await.expect("quitar");
        assert!(!app.ruta.exists());
        assert_eq!(fin.quedan.len(), 3);
        assert!(suyo.exists() && ajustes.exists() && parecido.exists() && ajeno.exists());
        assert_eq!(
            mirar(&app, &casa.0).await,
            Err(Impedimento::NoEsta),
            "ya no está"
        );
    }

    /// Se lleva lo elegido y lo demás se queda. Pedir algo que no es suyo no sirve de nada.
    #[tokio::test]
    async fn se_va_solo_lo_elegido_y_solo_si_es_suyo() {
        let casa = Casa::nueva("elegido");
        let app = casa.app("org.faena.prueba");
        let suyo = casa.poner("Library/Application Support/org.faena.prueba/datos", "1");
        let ajustes = casa.poner("Library/Preferences/org.faena.prueba.plist", "x");
        let ajeno = casa.poner("Library/Preferences/org.faena.prueba2.plist", "z");
        let elegidos = [ajustes.clone(), ajeno.clone()];
        let fin = super::quitar(&app, &casa.0, &nadie_mas(), &elegidos)
            .await
            .expect("quitar");
        assert!(!app.ruta.exists() && !ajustes.exists());
        assert!(suyo.exists() && ajeno.exists());
        assert_eq!(fin.quedan, [suyo.parent().expect("carpeta")]);
        for tirado in &fin.tirados {
            let _ = std::fs::remove_dir_all(&tirado.a).or_else(|_| std::fs::remove_file(&tirado.a));
        }
    }

    #[tokio::test]
    async fn con_sus_datos_se_va_lo_suyo_y_nada_mas() {
        let casa = Casa::nueva("todo");
        let app = casa.app("org.faena.prueba");
        let suyo = casa.poner("Library/Caches/org.faena.prueba/a", "1");
        let parecido = casa.poner("Library/Caches/Faena/a", "1");
        let fin = quitar(&app, &casa.0, true).await.expect("quitar");
        assert!(!app.ruta.exists() && !suyo.exists());
        assert!(parecido.exists(), "solo se llama igual");
        assert!(fin.fallos.is_empty() && fin.quedan.len() == 1);
        let de: Vec<_> = fin.tirados.iter().map(|t| t.de.clone()).collect();
        assert_eq!(
            de,
            [app.ruta, casa.0.join("Library/Caches/org.faena.prueba")],
            "el programa y lo suyo, para poder devolverlos"
        );
    }

    #[tokio::test]
    async fn si_hay_otra_en_su_sitio_no_se_toca() {
        let casa = Casa::nueva("otra");
        let mut app = casa.app("org.faena.prueba");
        app.identificador = "org.faena.original".to_owned();
        assert_eq!(quitar(&app, &casa.0, true).await, Err(Impedimento::EsOtro));
        app.identificador = "org.faena.prueba".to_owned();
        app.equipo = Some("ABCDE12345".to_owned());
        assert_eq!(
            quitar(&app, &casa.0, true).await,
            Err(Impedimento::EsOtro),
            "no la firma quien la firmaba"
        );
        assert!(app.ruta.exists());
        // Un enlace en su sitio llevaría a otra carpeta.
        std::fs::rename(&app.ruta, casa.0.join("Aparte.app")).expect("mover");
        std::os::unix::fs::symlink(casa.0.join("Aparte.app"), &app.ruta).expect("enlace");
        assert_eq!(mirar(&app, &casa.0).await, Err(Impedimento::EsOtro));
    }

    #[tokio::test]
    async fn abierta_no_se_quita() {
        let casa = Casa::nueva("abierta");
        let app = casa.app("org.faena.prueba");
        let programa = app.ruta.join("Contents/MacOS/Faena");
        std::fs::create_dir_all(programa.parent().expect("carpeta")).expect("crear");
        // Un enlace y no una copia: a una app con un programa ajeno dentro, macOS la da por dañada y saca
        // una ventana en la pantalla de quien esté trabajando.
        std::os::unix::fs::symlink("/bin/sleep", &programa).expect("programa");
        let mut proceso = std::process::Command::new(&programa)
            .arg("30")
            .spawn()
            .expect("abrir");
        // Recién lanzado, el sistema aún puede llamarlo como a quien lo lanza.
        let hasta = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut visto = mirar(&app, &casa.0).await;
        while visto.is_ok() && std::time::Instant::now() < hasta {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            visto = mirar(&app, &casa.0).await;
        }
        let _ = proceso.kill();
        let _ = proceso.wait();
        assert_eq!(visto, Err(Impedimento::Abierto));
    }

    #[tokio::test]
    async fn un_juego_va_a_la_papelera_con_su_nombre_y_lo_demas_se_queda() {
        let casa = Casa::nueva("juego");
        casa.poner("juegos/3fa9/datos/uno.dat", "12345");
        casa.poner("juegos/77bb/otro.dat", "otro");
        let carpeta = casa.0.join("juegos/3fa9");
        assert_eq!(mirar_juego(&carpeta, &[]).await, Ok(5));
        let tirado = quitar_juego(&carpeta, "Beneath a Steel Sky", &[])
            .await
            .expect("se quita");
        assert!(!carpeta.exists());
        assert_eq!(tirado.de, carpeta, "si vuelve, donde se busca");
        assert!(nombre_de(&tirado.a).starts_with("Beneath a Steel Sky"));
        let quedan: Vec<_> = std::fs::read_dir(casa.0.join("juegos"))
            .expect("juegos")
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(quedan, ["77bb"], "ni restos ni otros juegos");
        assert_eq!(
            quitar_juego(&carpeta, "Beneath a Steel Sky", &[]).await,
            Err(Impedimento::NoEsta)
        );
        // Un enlace en su sitio no es un juego.
        std::os::unix::fs::symlink(casa.0.join("juegos/77bb"), &carpeta).expect("enlace");
        assert_eq!(mirar_juego(&carpeta, &[]).await, Err(Impedimento::EsOtro));
    }
}
