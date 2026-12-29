use super::*;
use crate::engine::EstadoDescarga;
use crate::manager::detalle::tests::{con_obra, entera};
use crate::manager::pruebas::{Disco, gestor};
use crate::salud::basura::{Basura, papelera};
use crate::store::Elemento;

#[path = "lleno.rs"]
mod lleno;
#[path = "muchas.rs"]
mod muchas;

struct Banco {
    base: PathBuf,
    m: EngineManager,
}

impl Banco {
    fn nuevo(que: &str) -> Self {
        let base = temporal().join(format!("undaload-obra-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas")).unwrap();
        let base = base.canonicalize().unwrap();
        let m = gestor(&base.join("bajadas"));
        Self { base, m }
    }

    fn poner(&self, ruta: &str, texto: &str) -> PathBuf {
        let ruta = self.base.join(ruta);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, texto).unwrap();
        ruta
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn leer(ruta: &Path) -> String {
    std::fs::read_to_string(ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()))
}

fn a(de: &Path, carpeta: &Path, nombre: &str) -> Cambio {
    Cambio {
        de: de.to_owned(),
        carpeta: carpeta.to_owned(),
        nombre: nombre.to_owned(),
    }
}

/// Sin enlaces: así dan sus rutas los motores.
fn temporal() -> PathBuf {
    std::env::temp_dir().canonicalize().unwrap()
}

fn nada(_: usize, _: usize) {}

fn elemento(m: &EngineManager, ruta: &Path) -> Option<Elemento> {
    let todos = m.store().elementos().unwrap();
    todos.into_iter().find(|e| e.ruta == ruta)
}

#[tokio::test]
async fn varios_se_mueven_a_la_vez_y_se_deshacen_enteros_tambien_despues_de_cerrar() {
    let b = Banco::nuevo("mover");
    let (uno, dos) = (
        b.poner("bajadas/uno.txt", "1"),
        b.poner("bajadas/dos.txt", "2"),
    );
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    let id = elemento(&b.m, &uno).unwrap().id;
    b.m.store().poner_favoritos(&[id], true, 1).unwrap();
    let cine = b.base.join("bajadas/Cine/Mudo");
    let hecho =
        b.m.cambiar_de_sitio(
            "Mover",
            vec![a(&uno, &cine, "Uno.txt"), a(&dos, &cine, "dos.txt")],
            nada,
        )
        .await
        .unwrap();
    assert_eq!(hecho.quedan, [cine.join("Uno.txt"), cine.join("dos.txt")]);
    assert_eq!(
        (leer(&cine.join("Uno.txt")).as_str(), uno.exists()),
        ("1", false)
    );
    let movido = elemento(&b.m, &cine.join("Uno.txt")).unwrap();
    assert!(movido.id == id && movido.favorito, "es el mismo");

    // El diario está en la base: otra sesión lo deshace igual.
    let apuntes = b.m.store().cambios_apuntados(Estado::Hecho).unwrap();
    assert_eq!(apuntes[0].id, hecho.apunte);
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!((leer(&uno), leer(&dos)), ("1".into(), "2".into()));
    assert!(
        !b.base.join("bajadas/Cine").exists(),
        "las carpetas nuevas se van"
    );
    assert!(elemento(&b.m, &uno).unwrap().favorito);
    assert!(b.m.deshacer(hecho.apunte).await.is_err(), "una sola vez");
}

#[tokio::test]
async fn si_uno_no_se_puede_no_se_mueve_ninguno() {
    let b = Banco::nuevo("todo-o-nada");
    let (uno, dos) = (
        b.poner("bajadas/uno.txt", "1"),
        b.poner("bajadas/dos.txt", "2"),
    );
    let cine = b.base.join("Cine");
    // El segundo desaparece entre que se pide y se hace.
    let cambios = vec![
        a(&uno, &cine, "uno.txt"),
        a(&b.base.join("bajadas/no.txt"), &cine, "no.txt"),
    ];
    let e =
        b.m.cambiar_de_sitio("Mover", cambios, nada)
            .await
            .unwrap_err();
    assert!(e.to_string().contains("«no.txt»"), "{e}");
    assert!(uno.exists() && dos.exists() && !cine.exists());
    assert!(
        b.m.store()
            .cambios_apuntados(Estado::Hecho)
            .unwrap()
            .is_empty()
    );
    assert!(
        b.m.store()
            .cambios_apuntados(Estado::AMedias)
            .unwrap()
            .is_empty()
    );
    for malo in ["", "../fuera.txt", "a/b.txt", ".."] {
        let no =
            b.m.cambiar_de_sitio("x", vec![a(&uno, &cine, malo)], nada)
                .await;
        assert!(no.is_err(), "{malo:?}");
    }
    // Nunca pisa: el que llega lleva un número.
    let otro = b.poner("Cine/uno.txt", "ajeno");
    let hecho =
        b.m.cambiar_de_sitio("Mover", vec![a(&uno, &cine, "uno.txt")], nada)
            .await
            .unwrap();
    assert_eq!(
        (leer(&otro), leer(&hecho.quedan[0])),
        ("ajeno".into(), "1".into())
    );
    // Con su sitio de antes ocupado, no se deshace a ciegas.
    b.poner("bajadas/uno.txt", "nuevo");
    assert!(b.m.deshacer(hecho.apunte).await.is_err());
    assert_eq!(leer(&uno), "nuevo");
    assert_eq!(leer(&hecho.quedan[0]), "1");
}

#[tokio::test]
async fn lo_que_ha_cambiado_despues_no_se_deshace() {
    let b = Banco::nuevo("cambiado");
    let uno = b.poner("bajadas/uno.txt", "1");
    let hecho = b.m.duplicar("Duplicar", vec![uno.clone()]).await.unwrap();
    let copia = b.base.join("bajadas/uno copia.txt");
    assert_eq!(hecho.quedan, std::slice::from_ref(&copia));
    std::fs::write(&copia, "la he editado").unwrap();
    let e = b.m.deshacer(hecho.apunte).await.unwrap_err();
    assert!(e.to_string().contains("ha cambiado"), "{e}");
    assert_eq!(leer(&copia), "la he editado");
    // Otra, sin tocar, sí se va.
    let hecho = b.m.duplicar("Duplicar", vec![uno.clone()]).await.unwrap();
    assert_eq!(hecho.quedan, [b.base.join("bajadas/uno copia 2.txt")]);
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert!(!hecho.quedan[0].exists() && uno.exists());
}

/// De una carpeta no se sabe si alguien ha guardado algo dentro: deshacer no puede borrarlo.
#[tokio::test]
async fn deshacer_una_carpeta_copiada_no_borra_lo_que_se_guardo_dentro() {
    let b = Banco::nuevo("carpeta-copiada");
    let dentro = b.poner("bajadas/fotos/uno.txt", "1");
    let zip = b.base.join("bajadas/cosas.zip");
    let fin = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k"])
        .args([dentro.parent().unwrap(), &zip])
        .status()
        .unwrap();
    assert!(fin.success());
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    let hecho =
        b.m.descomprimir("Descomprimir", zip.clone(), false, Default::default())
            .await
            .unwrap();
    let carpeta = b.base.join("bajadas/cosas");
    assert_eq!(hecho.quedan, std::slice::from_ref(&carpeta));
    let indice = b.m.store().elementos().unwrap();
    assert!(
        indice.iter().any(|e| e.ruta.starts_with(&carpeta)),
        "se ve en el acto"
    );
    // Dos veces no: la carpeta ya está, y es de quien sea.
    assert!(
        b.m.descomprimir("Descomprimir", zip.clone(), false, Default::default())
            .await
            .is_err()
    );
    assert!(carpeta.is_dir());

    let mia = carpeta.join(format!("mia-{}.txt", std::process::id()));
    std::fs::write(&mia, "mía").unwrap();
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert!(!carpeta.exists() && zip.exists());
    let queda = salud::adonde_fue(&carpeta).expect("está en la Papelera");
    assert_eq!(leer(&queda.join(mia.file_name().unwrap())), "mía");
    std::fs::remove_dir_all(queda).unwrap();
}

#[tokio::test]
async fn si_la_app_se_cierra_a_mitad_al_abrir_vuelve_todo() {
    let b = Banco::nuevo("corte");
    let (uno, dos) = (
        b.poner("bajadas/uno.txt", "1"),
        b.poner("bajadas/dos.txt", "2"),
    );
    let cine = b.base.join("Cine");
    std::fs::create_dir_all(&cine).unwrap();
    let store = b.m.store();
    let id = store.abrir_apunte("Mover", 1).unwrap();
    // Uno hecho y apuntado; otro hecho y sin llegar a apuntarlo; el tercero, ni empezado.
    let tres = b.poner("bajadas/tres.txt", "3");
    let previsto = |de: &Path| Paso {
        de: de.to_owned(),
        a: cine.join(de.file_name().unwrap()),
        como: Como::Movido,
        senas: Senas::de(de),
    };
    for (i, (de, hecho)) in [(&uno, true), (&dos, false), (&tres, false)]
        .into_iter()
        .enumerate()
    {
        store.apuntar_paso(id, i, &previsto(de), hecho).unwrap();
    }
    std::fs::rename(&uno, cine.join("uno.txt")).unwrap();
    std::fs::rename(&dos, cine.join("dos.txt")).unwrap();
    assert_eq!(b.m.reparar_diario().await.unwrap(), 1);
    assert_eq!([leer(&uno), leer(&dos), leer(&tres)], ["1", "2", "3"]);
    assert_eq!(b.m.reparar_diario().await.unwrap(), 0);
}

/// Lo que se apunta antes de mover `de` a `a`.
fn intento(de: &Path, a: &Path) -> Paso {
    Paso {
        de: de.to_owned(),
        a: a.to_owned(),
        como: Como::Movido,
        senas: Senas::de(de),
    }
}

#[tokio::test]
async fn un_corte_tras_llevarlo_a_otro_disco_no_lo_pierde_de_vista() {
    let b = Banco::nuevo("corte-disco");
    let disco = Disco::montar(&b.base);
    let (uno, dos) = (
        b.poner("bajadas/uno.txt", "1"),
        b.poner("bajadas/dos.txt", "2"),
    );
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    let (de_uno, de_dos) = (
        elemento(&b.m, &uno).unwrap().id,
        elemento(&b.m, &dos).unwrap().id,
    );
    let store = b.m.store();
    // De este ya se había quitado el original, y la base aún no lo sabía.
    let ido = disco.0.join("uno.txt");
    let id = store.abrir_apunte("Mover", 1).unwrap();
    store
        .apuntar_paso(id, 0, &intento(&uno, &ido), false)
        .unwrap();
    crate::restos::copiar(&uno, &ido, None).unwrap();
    std::fs::remove_file(&uno).unwrap();
    // De este, todavía no: sobra la copia.
    let copia = disco.0.join("dos.txt");
    crate::restos::copiar(&dos, &copia, None).unwrap();
    let id = store.abrir_apunte("Mover", 2).unwrap();
    let hecha = Paso::hecho(dos.clone(), copia.clone(), Como::Movido);
    store.apuntar_paso(id, 0, &hecha, false).unwrap();

    assert_eq!(b.m.reparar_diario().await.unwrap(), 2);
    assert_eq!(elemento(&b.m, &ido).map(|e| e.id), Some(de_uno));
    assert_eq!(leer(&ido), "1");
    assert_eq!(elemento(&b.m, &dos).map(|e| e.id), Some(de_dos));
    assert_eq!(leer(&dos), "2");
    assert!(!copia.exists());
    // Lo que se quedó allí se puede deshacer como si no se hubiera cortado.
    let hechos = store.cambios_apuntados(Estado::Hecho).unwrap();
    assert_eq!(hechos.len(), 1);
    b.m.deshacer(hechos[0].id).await.unwrap();
    assert_eq!(leer(&uno), "1");
}

#[tokio::test]
async fn sin_su_disco_el_apunte_espera() {
    let b = Banco::nuevo("sin-disco");
    let uno = b.poner("bajadas/uno.txt", "1");
    let fuera = format!("/Volumes/undaload-no-esta-{}/uno.txt", std::process::id());
    let store = b.m.store();
    let id = store.abrir_apunte("Mover a Cine", 1).unwrap();
    let paso = intento(&uno, Path::new(&fuera));
    store.apuntar_paso(id, 0, &paso, false).unwrap();
    std::fs::remove_file(&uno).unwrap();
    for _ in 0..2 {
        assert_eq!(b.m.reparar_diario().await.unwrap(), 0);
        let siguen = store.cambios_apuntados(Estado::AMedias).unwrap();
        assert_eq!(siguen.len(), 1);
        assert_eq!(siguen[0].pasos, std::slice::from_ref(&paso));
    }
}

#[tokio::test]
async fn si_el_nombre_estaba_cogido_tambien_se_encuentra() {
    let b = Banco::nuevo("corte-cogido");
    let uno = b.poner("bajadas/uno.txt", "1");
    let otro = b.poner("Cine/uno.txt", "de antes");
    let store = b.m.store();
    let id = store.abrir_apunte("Mover", 1).unwrap();
    store
        .apuntar_paso(id, 0, &intento(&uno, &otro), false)
        .unwrap();
    std::fs::rename(&uno, b.base.join("Cine/uno 2.txt")).unwrap();
    assert_eq!(b.m.reparar_diario().await.unwrap(), 1);
    assert_eq!(
        (leer(&uno), leer(&otro)),
        ("1".to_owned(), "de antes".to_owned())
    );
}

/// Un archivo bloqueado no se deja borrar: la carpeta original no puede quedarse a medias y sin copia.
#[tokio::test]
async fn una_carpeta_que_no_se_deja_borrar_entera_no_pierde_nada() {
    let b = Banco::nuevo("bloqueada");
    let disco = Disco::montar(&b.base);
    for i in 0..8 {
        b.poner(&format!("bajadas/Faena/{i}.txt"), &i.to_string());
    }
    let carpeta = b.base.join("bajadas/Faena");
    let marca = |como: &str, que: &Path| {
        let mut orden = std::process::Command::new("/usr/bin/chflags");
        assert!(
            orden
                .args(["-R", como])
                .arg(que)
                .status()
                .unwrap()
                .success()
        );
    };
    marca("uchg", &carpeta.join("4.txt"));
    let fin =
        b.m.cambiar_de_sitio("Mover", vec![a(&carpeta, &disco.0, "Faena")], nada)
            .await;
    let nueva = disco.0.join("Faena");
    let esta = if fin.is_ok() { &nueva } else { &carpeta };
    let hay: Vec<String> = (0..8)
        .map(|i| leer(&esta.join(format!("{i}.txt"))))
        .collect();
    if let Some(tirada) = salud::adonde_fue(&nueva) {
        marca("nouchg", &tirada);
    }
    marca("nouchg", esta);
    assert_eq!(hay, ["0", "1", "2", "3", "4", "5", "6", "7"]);
}

#[tokio::test]
async fn cambiar_solo_mayusculas_se_deshace() {
    let b = Banco::nuevo("mayusculas");
    let uno = b.poner("bajadas/uno.txt", "1");
    let cambio = vec![a(&uno, &b.base.join("bajadas"), "UNO.txt")];
    let hecho =
        b.m.cambiar_de_sitio("Renombrar", cambio, nada)
            .await
            .unwrap();
    b.m.deshacer(hecho.apunte).await.unwrap();
    let nombres: Vec<_> = std::fs::read_dir(b.base.join("bajadas"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(nombres, ["uno.txt"]);
}

/// exFAT no sabe mover sin pisar. Dos que eligen el mismo nombre a la vez, uno detrás de otro, muchas veces.
#[test]
fn en_exfat_dos_a_la_vez_no_se_pisan() {
    const VECES: usize = 150;
    let b = Banco::nuevo("exfat");
    let disco = Disco::con_formato(&b.base, "ExFAT");
    let destino = disco.0.join("Cine");
    std::fs::create_dir(&destino).unwrap();
    let salida = std::sync::Barrier::new(2);
    let fallos = std::sync::Mutex::new(Vec::new());
    let llevar = |quien: usize| {
        for i in 0..VECES {
            let (origen, texto) = (disco.0.join(format!("{quien}-{i}")), format!("{quien}-{i}"));
            // Uno de cada diez es una carpeta.
            if i % 10 == 0 {
                std::fs::create_dir(&origen).unwrap();
                std::fs::write(origen.join("x"), texto).unwrap();
            } else {
                std::fs::write(&origen, texto).unwrap();
            }
            salida.wait();
            // Sin parar al primer fallo: el otro hilo se quedaría esperándolo.
            if let Err(e) = biblio::mover_a_libre(&origen, &destino, &format!("obra {i}")) {
                fallos.lock().unwrap().push(e.to_string());
            }
        }
    };
    std::thread::scope(|h| {
        h.spawn(|| llevar(0));
        h.spawn(|| llevar(1));
    });
    let mut hay: Vec<String> = std::fs::read_dir(&destino)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|r| !r.file_name().unwrap().to_string_lossy().starts_with("._"))
        .map(|r| {
            if r.is_dir() {
                leer(&r.join("x"))
            } else {
                leer(&r)
            }
        })
        .collect();
    hay.sort();
    hay.dedup();
    let fallos = fallos.into_inner().unwrap();
    assert_eq!(
        (hay.len(), fallos),
        (2 * VECES, vec![]),
        "se ha pisado alguno"
    );
}

#[test]
fn deshacer_no_toca_los_ajustes_de_una_carpeta_que_se_queda() {
    let b = Banco::nuevo("ajustes");
    let ajustes = b.poner("Cine/.DS_Store", "cómo la tiene puesta");
    let suyo = b.poner("Cine/suyo.txt", "suyo");
    let cine = b.base.join("Cine");
    let paso = Paso::hecho(cine.clone(), cine.clone(), Como::Carpeta);
    paso.deshacer().unwrap().borrar();
    assert_eq!(leer(&ajustes), "cómo la tiene puesta");
    std::fs::remove_file(suyo).unwrap();
    paso.deshacer().unwrap().borrar();
    assert!(!cine.exists(), "solo con lo del Finder sí se quita");
}

#[tokio::test]
async fn lo_que_tira_la_app_por_su_cuenta_vuelve_como_lo_demas() {
    let b = Banco::nuevo("mejora");
    let directas = crate::directa::Directas::nueva_para_pruebas(&b.base.join("directas"));
    *b.m.inner.directas.lock().unwrap() = Some(directas);
    let uno = b.poner("bajadas/uno.mkv", "1");
    let d = Descarga {
        infohash: "video:uno".into(),
        nombre: "uno.mkv".into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(1),
        ruta: Some(uno.display().to_string()),
    };
    b.m.store().alta(&d).unwrap();
    assert!(!b.m.se_ha_movido(&uno).unwrap());
    let hecho = b.m.tirar_descarga("Cambiar «uno»", "video:uno").await;
    let hecho = hecho.unwrap();
    assert!(!uno.exists());
    assert!(b.m.store().obtener("video:uno").unwrap().is_none());
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(leer(&uno), "1");
    let vuelve = b.m.store().obtener("video:uno").unwrap();
    assert_eq!(vuelve, Some(d), "también a la lista");
    let cambio = vec![a(&uno, &b.base.join("Cine"), "uno.mkv")];
    b.m.cambiar_de_sitio("Mover", cambio, nada).await.unwrap();
    assert!(b.m.se_ha_movido(&b.base.join("Cine/uno.mkv")).unwrap());
    // Su motor ya no la conoce: aun así se le cambia el nombre, y la lista lo sabe.
    let dos = b.m.renombrar("video:uno", "dos").await.unwrap();
    assert_eq!(leer(&dos), "1");
    let queda = b.m.store().obtener("video:uno").unwrap().unwrap();
    assert_eq!(
        (queda.nombre.as_str(), queda.ruta.as_deref()),
        ("dos.mkv", dos.to_str())
    );
}

#[tokio::test]
async fn a_otro_disco_va_una_copia_comprobada_y_el_original_se_va() {
    let b = Banco::nuevo("disco");
    let disco = Disco::montar(&b.base);
    let suelto = b.poner("bajadas/a.txt", "a");
    b.poner("bajadas/Faena.app/Contents/x", "x");
    let app = b.base.join("bajadas/Faena.app");
    let cambios = vec![
        a(&suelto, &disco.0, "a.txt"),
        a(&app, &disco.0, "Faena.app"),
    ];
    let hecho = b.m.cambiar_de_sitio("Mover", cambios, nada).await.unwrap();
    assert!(!suelto.exists() && !app.exists());
    assert_eq!(leer(&disco.0.join("Faena.app/Contents/x")), "x");
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(
        (leer(&suelto), leer(&app.join("Contents/x"))),
        ("a".into(), "x".into())
    );
    assert!(!disco.0.join("a.txt").exists());
}

/// Lo de un torrent entero lo mueve su motor: sigue entero, compartiéndose y con su huella.
#[tokio::test]
async fn un_torrent_se_mueve_y_cambia_de_nombre_sin_dejar_de_compartirse() {
    let base = temporal().join(format!("undaload-obra-torrent-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let destino = base.join("bajadas/Series/Silo");
    let hecho = m
        .cambiar_de_sitio("Mover", vec![a(&carpeta, &destino, "Temporada 1")], nada)
        .await
        .unwrap();
    let nueva = destino.join("Temporada 1");
    assert_eq!(
        (hecho.quedan.as_slice(), hecho.copias),
        (&[nueva.clone()][..], 0)
    );
    assert!(!carpeta.exists() && nueva.is_dir());
    entera(&m, &hash).await;
    let motor = m.rqbit().await.unwrap();
    assert_eq!(motor.listar()[0].infohash, hash);
    assert_ne!(motor.listar()[0].estado, EstadoDescarga::Pausada);
    m.deshacer(hecho.apunte).await.unwrap();
    entera(&m, &hash).await;
    assert!(carpeta.is_dir() && !base.join("bajadas/Series").exists());
    drop(motor);
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// De uno de sus archivos: el nombre, por el motor; llevárselo a otra carpeta, con una copia.
#[tokio::test]
async fn un_archivo_de_un_torrent_no_se_le_quita_al_torrent() {
    let base = temporal().join(format!("undaload-obra-parte-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let archivos = m.detalle(&hash).await.unwrap().archivos;
    let grande = carpeta.join(&archivos[1].ruta);
    assert!(matches!(
        m.dueno_de(&grande).unwrap(),
        Dueno::DeTorrent { indice: 1, .. }
    ));
    let hecho = m
        .cambiar_de_sitio("Renombrar", vec![a(&grande, &carpeta, "Grande.bin")], nada)
        .await
        .unwrap();
    assert!(carpeta.join("Grande.bin").is_file() && !grande.exists());
    entera(&m, &hash).await;
    m.deshacer(hecho.apunte).await.unwrap();
    assert!(grande.is_file());
    entera(&m, &hash).await;

    let aparte = base.join("bajadas/Aparte");
    let hecho = m
        .cambiar_de_sitio("Mover", vec![a(&grande, &aparte, "Copia.bin")], nada)
        .await
        .unwrap();
    assert_eq!(hecho.copias, 1);
    assert_eq!(
        std::fs::read(&hecho.quedan[0]).unwrap(),
        std::fs::read(&grande).unwrap()
    );
    entera(&m, &hash).await;
    // Su carpeta no se toca creyendo que es de la persona.
    let ajena = carpeta.join("mía.txt");
    std::fs::write(&ajena, "mía").unwrap();
    assert_eq!(m.dueno_de(&ajena).unwrap(), Dueno::Nadie);
    assert!(
        m.dueno_de(&base.join("bajadas")).is_err(),
        "contiene un torrent"
    );
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que la persona comparte desde su carpeta y lo de eD2k se quedan donde están.
#[tokio::test]
async fn lo_que_se_comparte_desde_su_sitio_se_queda_y_lo_que_se_lleva_es_una_copia() {
    let base = temporal().join(format!("undaload-obra-suyo-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    m.store()
        .registrar_compartido_propio(&hash, None, None)
        .unwrap();
    assert!(m.dueno_de(&carpeta).unwrap().se_copia());
    let aparte = base.join("bajadas/Aparte");
    let hecho = m
        .cambiar_de_sitio("Mover", vec![a(&carpeta, &aparte, "Obra")], nada)
        .await
        .unwrap();
    assert_eq!(hecho.copias, 1);
    assert_eq!(std::fs::read_dir(aparte.join("Obra")).unwrap().count(), 3);
    assert!(carpeta.is_dir());
    let e = m.tirar("Tirar", vec![carpeta.clone()]).await.unwrap_err();
    assert!(e.to_string().contains("deja de compartirlo"), "{e}");
    assert!(carpeta.is_dir());

    let mula = m.carpeta_de_ed2k().unwrap().join("mula.avi");
    std::fs::create_dir_all(mula.parent().unwrap()).unwrap();
    std::fs::write(&mula, "mula").unwrap();
    let hecho = m
        .cambiar_de_sitio("Mover", vec![a(&mula, &aparte, "Otra.avi")], nada)
        .await
        .unwrap();
    assert!(mula.is_file() && hecho.copias == 1);
    // Duplicarlo tampoco deja nada nuevo a la vista de los demás.
    let hecho = m.duplicar("Duplicar", vec![mula.clone()]).await.unwrap();
    assert_eq!(hecho.quedan, [base.join("bajadas/mula copia.avi")]);
    // Por un enlace sigue siendo lo que se comparte.
    let enlace = base.join("atajo");
    std::os::unix::fs::symlink(&carpeta, &enlace).unwrap();
    assert!(m.dueno_de(&enlace).unwrap().se_copia());
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn de_la_papelera_se_vuelve_con_todo_lo_que_se_sabia() {
    let b = Banco::nuevo("papelera");
    let _basura = Basura::de(&b.base);
    let nombre = format!("tirado-{}.txt", std::process::id());
    let uno = b.poner(&format!("bajadas/{nombre}"), "1");
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    let id = elemento(&b.m, &uno).unwrap().id;
    b.m.store().poner_favoritos(&[id], true, 1).unwrap();
    let hecho = b.m.tirar("Tirar", vec![uno.clone()]).await.unwrap();
    assert!(!uno.exists());
    let hay = b.m.papelera().unwrap();
    assert_eq!((hay.len(), &hay[0].de), (1, &uno));
    assert!(hay[0].a.starts_with(papelera()));
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    assert_eq!(
        b.m.store().elemento(id).unwrap().unwrap().tirado,
        hecho.apunte
    );
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(leer(&uno), "1");
    let vuelto = elemento(&b.m, &uno).unwrap();
    assert!(vuelto.id == id && vuelto.favorito && vuelto.tirado == 0);
    assert!(b.m.papelera().unwrap().is_empty());

    // Si alguien vacía la Papelera por su cuenta, deja de enseñarse.
    b.m.tirar("Tirar", vec![uno.clone()]).await.unwrap();
    std::fs::remove_file(&b.m.papelera().unwrap()[0].a).unwrap();
    // Se dice cuántas faltan, una vez.
    assert_eq!(b.m.papelera_y_las_idas().unwrap(), (Vec::new(), 1));
    assert_eq!(b.m.papelera_y_las_idas().unwrap(), (Vec::new(), 0));
    assert!(b.m.store().elemento(id).unwrap().is_none());

    // Y desde aquí se borra solo lo que se elige.
    let (x, y) = (
        b.poner(&format!("bajadas/x-{nombre}"), "x"),
        b.poner(&format!("bajadas/y-{nombre}"), "y"),
    );
    let fuera = b.m.tirar("Tirar", vec![x]).await.unwrap().apunte;
    b.m.tirar("Tirar", vec![y.clone()]).await.unwrap();
    assert_eq!(b.m.vaciar_papelera(&[fuera]).unwrap(), 1);
    let queda = b.m.papelera().unwrap();
    assert_eq!((queda.len(), &queda[0].de), (1, &y));
}

/// De unos que se tiraron juntos se borra uno desde el Finder: los demás se siguen pudiendo devolver.
#[tokio::test]
async fn si_falta_uno_los_demas_vuelven() {
    let b = Banco::nuevo("falta-uno");
    let _basura = Basura::de(&b.base);
    let nombre = |n: &str| format!("{n}-{}.txt", std::process::id());
    let suyos = ["uno", "dos", "tres"].map(|n| b.poner(&format!("bajadas/{}", nombre(n)), n));
    b.m.mirar_en(&b.base.join("bajadas"), Hondo::Todo).unwrap();
    let ids = suyos.each_ref().map(|r| elemento(&b.m, r).unwrap().id);
    b.m.store().poner_favoritos(&ids, true, 1).unwrap();
    let hecho = b.m.tirar("Tirar", suyos.to_vec()).await.unwrap();
    let en_ella = |r: &PathBuf| {
        let hay = b.m.papelera().unwrap();
        hay.into_iter().find(|p| p.de == *r).map(|p| p.a)
    };
    // Antes de tocar nada: mirar la Papelera ya cuenta los que falten, y se dicen una vez.
    let [uno, dos] = [0, 1].map(|i| en_ella(&suyos[i]).unwrap());
    std::fs::remove_file(uno).unwrap();
    // Y otro se devuelve desde allí.
    std::fs::rename(dos, &suyos[1]).unwrap();
    let (quedan, idas) = b.m.papelera_y_las_idas().unwrap();
    assert_eq!((quedan.len(), &quedan[0].de, idas), (1, &suyos[2], 1));
    assert_eq!(b.m.papelera_y_las_idas().unwrap().1, 0, "se dice una vez");
    assert!(b.m.store().elemento(ids[0]).unwrap().is_none());
    let vuelto = elemento(&b.m, &suyos[1]).unwrap();
    assert!(
        vuelto.id == ids[1] && vuelto.favorito && vuelto.tirado == 0,
        "del que ha vuelto se sabe lo mismo"
    );
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(leer(&suyos[2]), "tres");
    assert!(!suyos[0].exists() && leer(&suyos[1]) == "dos");
    assert!(elemento(&b.m, &suyos[2]).unwrap().favorito);
    assert!(b.m.papelera().unwrap().is_empty());
}

/// La app se cierra a la mitad de devolver unos cuantos, o uno no puede volver: el resto no se pierde de vista.
#[tokio::test]
async fn devolver_a_medias_se_puede_acabar() {
    let b = Banco::nuevo("a-la-mitad");
    let _basura = Basura::de(&b.base);
    let nombre = |n: &str| format!("mitad-{n}-{}.txt", std::process::id());
    let suyos = ["uno", "dos"].map(|n| b.poner(&format!("bajadas/{}", nombre(n)), n));
    let hecho = b.m.tirar("Tirar", suyos.to_vec()).await.unwrap();
    // Como queda si se cierra entre uno y otro: en su sitio, y sin haberlo podido apuntar.
    let dos = b.m.papelera().unwrap();
    let dos = dos.iter().find(|p| p.de == suyos[1]).unwrap().a.clone();
    std::fs::rename(&dos, &suyos[1]).unwrap();
    // Y el sitio del otro está cogido.
    std::fs::write(&suyos[0], "otro").unwrap();
    assert!(b.m.deshacer(hecho.apunte).await.is_err());
    let hay = b.m.papelera().unwrap();
    assert_eq!(
        (hay.len(), &hay[0].de, hay[0].apunte),
        (1, &suyos[0], hecho.apunte),
        "sigue con su número"
    );
    std::fs::remove_file(&suyos[0]).unwrap();
    b.m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(
        (leer(&suyos[0]), leer(&suyos[1])),
        ("uno".into(), "dos".into())
    );
}

/// Lo que ha borrado la app no se cuenta como que se lo ha llevado otro, aunque se cerrara antes de apuntarlo. Y de lo que ha
/// cambiado allí se dice que no se ha borrado.
#[tokio::test]
async fn al_vaciar_se_dice_lo_que_pasa() {
    let b = Banco::nuevo("vaciar");
    let _basura = Basura::de(&b.base);
    let suyo = b.poner(&format!("bajadas/vaciar-{}.txt", std::process::id()), "1");
    let apunte = b.m.tirar("Tirar", vec![suyo.clone()]).await.unwrap().apunte;
    let alli = b.m.papelera().unwrap()[0].a.clone();
    std::fs::write(&alli, "otra cosa").unwrap();
    let no = b.m.vaciar_papelera(&[apunte]).unwrap_err().to_string();
    assert!(no.contains("ha cambiado desde que se tiró"), "{no}");
    assert!(alli.exists() && b.m.papelera().unwrap().len() == 1);
    // Se pidió borrarlo, y al abrirse otra vez ya no está.
    std::fs::remove_file(&alli).unwrap();
    assert_eq!(b.m.papelera_y_las_idas().unwrap(), (Vec::new(), 0));
}

/// Una quitada al empezar tiene su sitio apartado, pero no ocupa nada.
#[tokio::test]
async fn lo_que_iba_a_medias_ocupa_lo_que_lleva() {
    let b = Banco::nuevo("con-huecos");
    let _basura = Basura::de(&b.base);
    let suyo = b.poner(&format!("bajadas/huecos-{}.mkv", std::process::id()), "");
    let archivo = std::fs::File::options().write(true).open(&suyo).unwrap();
    archivo.set_len(2_600_000_000).unwrap();
    drop(archivo);
    b.m.tirar("Tirar", vec![suyo]).await.unwrap();
    assert_eq!(b.m.papelera().unwrap()[0].tamano, 0);
}

/// De un torrent se borra un archivo desde el Finder: vuelve con los demás. Si no queda ninguno, ponerlo en la lista lo
/// bajaría otra vez.
#[test]
fn sin_ningun_archivo_no_vuelve_la_descarga() {
    let paso = |ida: bool, seguia: Option<&str>| {
        let ficha = seguia.map(|id| {
            Box::new(DeLista {
                infohash: id.to_owned(),
                nombre: id.to_owned(),
                motor: "rqbit".to_owned(),
                tamano: None,
                ruta: None,
            })
        });
        let como = Como::Papelera {
            torrent: None,
            ficha,
            seguia: seguia.map(str::to_owned),
            ida,
            borrandose: false,
        };
        Paso::hecho("/de".into(), "/a".into(), como)
    };
    let mut pasos = [
        paso(false, None),
        paso(true, Some("a")),
        paso(false, None),
        paso(true, Some("b")),
        paso(true, None),
    ];
    soltar_lo_que_no_vuelve(&mut pasos);
    let vuelve = pasos.each_ref().map(|p| match &p.como {
        Como::Papelera { ficha, seguia, .. } => ficha.is_some() && seguia.is_some(),
        _ => false,
    });
    assert_eq!(vuelve, [false, true, false, false, false]);
}

/// Lo que se saca de un archivo no se deja donde se compartiría solo.
#[test]
fn una_copia_no_se_deja_en_una_carpeta_que_se_comparte() {
    let b = Banco::nuevo("copia-fuera");
    let bajadas = b.base.join("bajadas");
    let suyo = b.poner("bajadas/libro.pdf", "1");
    assert_eq!(b.m.donde_dejar_copia(&suyo).unwrap(), bajadas);
    let de_ed2k = b.m.carpeta_de_ed2k().unwrap();
    std::fs::create_dir_all(&de_ed2k).unwrap();
    let mula = de_ed2k.join("libro.pdf");
    assert_eq!(b.m.donde_dejar_copia(&mula).unwrap(), bajadas);
    let dada = b.poner("Libros/Dentro/otro.pdf", "2");
    let mut carpeta = crate::store::carpetas::Carpeta {
        id: 1,
        ruta: b.base.join("Libros"),
        solo: None,
        nombre: "Libros".into(),
        con: crate::store::carpetas::Con::Invitados,
        red: crate::store::carpetas::Red::LaVpn,
        ed2k: false,
        lo_nuevo: false,
        sin_lugar: false,
        parada: false,
        apodo: "a".into(),
        creada: 1,
        dado: 0,
    };
    b.m.store().guardar_carpeta(&carpeta).unwrap();
    let al_lado = dada.parent().unwrap();
    assert_eq!(
        b.m.donde_dejar_copia(&dada).unwrap(),
        al_lado,
        "no sale sola"
    );
    carpeta.lo_nuevo = true;
    b.m.store().guardar_carpeta(&carpeta).unwrap();
    assert_eq!(b.m.donde_dejar_copia(&dada).unwrap(), b.base);
}

/// Desde la Papelera no se da nada: la carpeta consta donde estaba, y al sacarla de allí sigue siendo ella.
#[tokio::test]
async fn una_compartida_no_se_va_a_la_papelera_con_su_carpeta() {
    let b = Banco::nuevo("compartida-tirada");
    let suya = format!("suya-{}", std::process::id());
    b.poner(&format!("{suya}/a.txt"), "a");
    let suya = b.base.join(suya);
    let _basura = Basura::de(&suya);
    let carpeta = crate::store::carpetas::Carpeta {
        id: 1,
        ruta: suya.clone(),
        solo: None,
        nombre: "suya".into(),
        con: crate::store::carpetas::Con::Invitados,
        red: crate::store::carpetas::Red::LaVpn,
        ed2k: false,
        lo_nuevo: true,
        sin_lugar: false,
        parada: false,
        apodo: "a".into(),
        creada: 1,
        dado: 0,
    };
    b.m.store().guardar_carpeta(&carpeta).unwrap();
    let tirada = b.m.tirar("Tirar", vec![suya.clone()]).await.unwrap().apunte;
    let consta = || b.m.store().carpetas().unwrap()[0].ruta.clone();
    assert!(!suya.exists() && consta() == suya);
    b.m.deshacer(tirada).await.unwrap();
    assert!(suya.exists() && consta() == suya);
}

/// Se cambió el nombre de uno, se movió otro y se tiró un tercero; después la carpeta aparece en otro sitio.
#[tokio::test]
async fn lo_hecho_en_una_carpeta_se_deshace_donde_esta_ahora() {
    let b = Banco::nuevo("diario-pasa");
    let (vieja, nueva) = (b.base.join("Disco/Cine"), b.base.join("Otro/Cine"));
    let nombre = |n: &str| format!("{n}-{}.txt", std::process::id());
    let de = |n: &str| b.poner(&format!("Disco/Cine/{}", nombre(n)), n);
    let (uno, dos) = (de("uno"), de("dos"));
    let raiz = crate::store::Raiz {
        ruta: vieja.clone(),
        aviso: None,
    };
    b.m.store().poner_raiz(&raiz, 1).unwrap();
    b.m.mirar_en(&vieja, Hondo::Todo).unwrap();
    let id = elemento(&b.m, &dos).unwrap().id;
    b.m.store().poner_favoritos(&[id], true, 1).unwrap();
    let movido = a(&uno, &vieja.join("Mudo"), &nombre("uno"));
    let movido = b.m.cambiar_de_sitio("Mover", vec![movido], nada);
    let movido = movido.await.unwrap().apunte;
    let _basura = Basura::de(&dos);
    let tirado = b.m.tirar("Tirar", vec![dos.clone()]).await.unwrap().apunte;

    std::fs::rename(b.base.join("Disco"), b.base.join("Otro")).unwrap();
    b.m.pasar_carpeta(&vieja, &nueva).unwrap();
    b.m.deshacer(tirado).await.unwrap();
    b.m.deshacer(movido).await.unwrap();
    assert!(!vieja.exists(), "ha vuelto a hacer la carpeta de antes");
    assert_eq!(leer(&nueva.join(nombre("uno"))), "uno");
    assert_eq!(leer(&nueva.join(nombre("dos"))), "dos");
    let vuelto = elemento(&b.m, &nueva.join(nombre("dos"))).unwrap();
    assert!(vuelto.id == id && vuelto.favorito);
}

/// Con el disco desconectado, lo que hay en su Papelera no se ve, pero sigue allí: ni se olvida ni se da por borrado.
#[test]
fn lo_tirado_en_un_disco_que_no_esta_puesto_no_se_olvida() {
    let b = Banco::nuevo("papelera-lejos");
    let disco = PathBuf::from(format!("/Volumes/UndaloadNoEsta{}", std::process::id()));
    let tirado = Tirado {
        de: disco.join("Cine/a.mkv"),
        a: disco.join(".Trashes/501/a.mkv"),
    };
    b.m.apuntar_tirados("Tirar", vec![tirado]).unwrap();
    for _ in 0..2 {
        assert_eq!(b.m.papelera().unwrap().len(), 1, "se ha olvidado");
    }
    let apunte = b.m.papelera().unwrap()[0].apunte;
    let no = b.m.vaciar_papelera(&[apunte]).unwrap_err().to_string();
    assert!(no.contains("no está conectado"), "{no}");
    assert_eq!(b.m.papelera().unwrap().len(), 1);
}

/// Un torrent tirado vuelve a su sitio y a compartirse.
#[tokio::test]
async fn un_torrent_sale_de_la_papelera_y_vuelve_a_la_lista() {
    let base = temporal().join(format!("undaload-obra-vuelve-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let _basura = Basura::de(&base);
    let hecho = m.tirar("Tirar", vec![carpeta.clone()]).await.unwrap();
    assert!(m.store().obtener(&hash).unwrap().is_none());
    assert_eq!(m.papelera().unwrap().len(), 3);
    m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(std::fs::read_dir(&carpeta).unwrap().count(), 3);
    assert!(
        m.store().obtener(&hash).unwrap().is_some(),
        "vuelve a la lista"
    );
    entera(&m, &hash).await;
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// «A la Papelera» desde Descargas no pasaba por el diario: ni salía en la Papelera de la app ni se podía
/// devolver.
#[tokio::test]
async fn una_descarga_tirada_desde_la_lista_tambien_se_puede_devolver() {
    let base = temporal().join(format!("undaload-obra-lista-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let _basura = Basura::de(&base);
    let hecho = m
        .tirar_descarga("Mover a la Papelera", &hash)
        .await
        .unwrap();
    assert!(m.store().obtener(&hash).unwrap().is_none());
    assert_eq!(m.papelera().unwrap().len(), 3);
    m.deshacer(hecho.apunte).await.unwrap();
    assert_eq!(std::fs::read_dir(&carpeta).unwrap().count(), 3);
    assert!(m.store().obtener(&hash).unwrap().is_some());
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Uno que aún bajaba vuelve con lo que llevaba, y sigue: parado se quedaría sin que nadie lo notara.
#[tokio::test]
async fn un_torrent_a_medias_vuelve_bajando() {
    let base = temporal().join(format!("undaload-obra-a-medias-{}", std::process::id()));
    let (m, hash, carpeta) = con_obra(&base).await;
    let _basura = Basura::de(&base);
    let grande = std::fs::read_dir(&carpeta).unwrap().flatten();
    let grande = grande.max_by_key(|e| e.metadata().unwrap().len()).unwrap();
    std::fs::write(grande.path(), vec![0; 400_000]).unwrap();
    m.comprobar_datos(&hash).await.unwrap();
    let motor = m.rqbit().await.unwrap();
    motor.esperar_comprobacion(&hash).await.unwrap();
    m.retomar(&hash).await.unwrap();
    let baja = || {
        let suya = motor.listar().into_iter().find(|t| t.infohash == hash);
        suya.is_some_and(|t| {
            t.estado == EstadoDescarga::Descargando && !t.comprobando && t.progreso < 100.0
        })
    };
    let hasta = async |que: &str| {
        for _ in 0..200 {
            if baja() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{que}: {:?}", motor.listar());
    };
    hasta("no baja").await;
    let hecho = m.tirar_descarga("A medias", &hash).await.unwrap();
    assert!(motor.listar().is_empty());
    m.deshacer(hecho.apunte).await.unwrap();
    hasta("no sigue").await;
    m.cerrar().await;
    let _ = std::fs::remove_dir_all(&base);
}

/// Un programa, su versión anterior o un juego: con su nombre, lo que ocupan y de vuelta a su sitio.
#[tokio::test]
async fn lo_que_no_lleva_un_motor_sale_en_la_papelera_y_vuelve() {
    let b = Banco::nuevo("sin-motor");
    let _basura = Basura::de(&b.base);
    b.poner("juegos/3fa9/datos/uno.dat", "12345");
    let juego = b.base.join("juegos/3fa9");
    let tirado = crate::desinstalar::quitar_juego(&juego, "Faro", &[])
        .await
        .unwrap();
    b.m.apuntar_tirados("Quitar «Faro»", vec![tirado]).unwrap();
    let hay = b.m.papelera().unwrap();
    assert_eq!(hay.len(), 1);
    assert!(hay[0].nombre().starts_with("Faro"), "{:?}", hay[0]);
    assert_eq!((hay[0].tamano, &hay[0].de), (5, &juego));
    b.m.deshacer(hay[0].apunte).await.unwrap();
    assert_eq!(leer(&juego.join("datos/uno.dat")), "12345");
    assert!(b.m.papelera().unwrap().is_empty());
    // Sin nada que llevar no queda un apunte vacío.
    b.m.apuntar_tirados("Nada", Vec::new()).unwrap();
    assert!(
        b.m.store()
            .cambios_apuntados(Estado::Hecho)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn varios_se_comprimen_juntos_y_los_originales_siguen() {
    let b = Banco::nuevo("zip");
    let (x, y) = (
        b.poner("bajadas/a/x.txt", "equis"),
        b.poner("bajadas/b/x.txt", "otra"),
    );
    // Lo que macOS le pone a todo lo bajado no va dentro.
    crate::cuarentena::Cuarentena::nueva(&b.base)
        .marcar(&x)
        .unwrap();
    let hecho =
        b.m.comprimir(
            "Comprimir",
            vec![x.clone(), y.clone()],
            b.base.join("bajadas"),
            "Mis notas",
            crate::crear::Receta::default(),
            Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(hecho.quedan, [b.base.join("bajadas/Mis notas.zip")]);
    let dentro = crate::contenido::mirar(&hecho.quedan[0]).unwrap();
    let nombres: Vec<_> = dentro
        .iter()
        .filter(|e| !e.carpeta)
        .map(|e| e.nombre.as_str())
        .collect();
    assert_eq!(nombres.len(), 2, "{nombres:?}");
    let todo = std::process::Command::new("/usr/bin/tar")
        .arg("-tf")
        .arg(&hecho.quedan[0])
        .output()
        .unwrap();
    let todo = String::from_utf8_lossy(&todo.stdout);
    assert!(!todo.contains("__MACOSX") && !todo.contains("._"), "{todo}");
    assert!(x.exists() && y.exists());
    let sobra = std::fs::read_dir(b.base.join("bajadas"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".undaload"))
        .count();
    assert_eq!(sobra, 0);
}

#[tokio::test]
async fn el_indice_se_pone_al_dia_con_los_avisos_y_un_disco_fuera_no_es_una_carpeta_vacia() {
    let b = Banco::nuevo("avisos");
    let bajadas = b.base.join("bajadas");
    b.poner("bajadas/a.txt", "a");
    assert!(b.m.mirar_en(&bajadas, Hondo::Todo).unwrap());
    // Una carpeta que llega entera solo avisa de la que la recibe.
    b.poner("bajadas/Nueva/dentro/b.txt", "b");
    let aviso = |carpeta: &Path| fsevents::Cambio {
        carpeta: carpeta.to_owned(),
        entera: false,
        numero: 1,
    };
    assert!(b.m.atender_cambios(&[aviso(&bajadas)]));
    assert!(elemento(&b.m, &bajadas.join("Nueva/dentro/b.txt")).is_some());
    std::fs::remove_dir_all(bajadas.join("Nueva")).unwrap();
    assert!(b.m.atender_cambios(&[aviso(&bajadas.join("Nueva/dentro"))]));
    assert!(elemento(&b.m, &bajadas.join("Nueva/dentro/b.txt")).is_none());
    // Fuera de lo que se mira no se mira.
    let ajena = b.poner("ajena/c.txt", "c");
    assert!(!b.m.atender_cambios(&[aviso(ajena.parent().unwrap())]));

    let fuera = PathBuf::from("/Volumes/No está puesto/Cine");
    let store = b.m.store();
    let raiz = crate::store::Raiz {
        ruta: fuera.clone(),
        aviso: None,
    };
    store.poner_raiz(&raiz, 1).unwrap();
    let visto = biblio::Visto {
        ruta: fuera.join("a.mkv"),
        ..biblio::Visto::default()
    };
    store
        .poner_vistos(&Ambito::Carpeta(&fuera), &[visto], 1)
        .unwrap();
    assert!(b.m.mirar_en(&fuera, Hondo::Todo).is_err());
    assert!(
        elemento(&b.m, &fuera.join("a.mkv")).is_some(),
        "se sigue sabiendo de él"
    );
}

fn bajando(b: &Banco, id: &str, ruta: &Path) {
    let d = Descarga {
        infohash: id.into(),
        nombre: "x".into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Descargando,
        progreso: 10.0,
        tamano: None,
        ruta: Some(ruta.display().to_string()),
    };
    b.m.store().alta(&d).unwrap();
}

/// Con mil a medias, cada aviso volvía a preguntar por todas y la Biblioteca ocupaba un núcleo entero.
#[tokio::test]
async fn con_cientos_a_medias_no_se_pregunta_por_todas_en_cada_aviso() {
    const CUANTAS: usize = 300;
    let b = Banco::nuevo("cientos");
    let mut avisos = Vec::new();
    for i in 0..CUANTAS {
        // Todas se llaman igual: es cuando más habría que preguntar.
        let suya = b.poner(&format!("bajadas/{i:03}/obra.mkv"), "a medias");
        b.poner(&format!("bajadas/{i:03}/de antes {i}.txt"), "mío");
        bajando(&b, &format!("directa:{i}"), &suya);
        avisos.push(fsevents::Cambio {
            carpeta: suya.parent().unwrap().to_owned(),
            entera: false,
            numero: 1,
        });
    }
    let empieza = Instant::now();
    let (cambia, (listas, preguntas)) =
        sin_acabar::cuentas::durante(|| b.m.atender_cambios(&avisos));
    let caben = 1 + empieza.elapsed().as_millis() / SE_SABE.as_millis();
    assert!(cambia);
    assert!(listas as u128 <= caben, "{listas} listas, y caben {caben}");
    assert_eq!(preguntas, 0, "están donde dice su motor");
    let hay = b.m.store().elementos().unwrap();
    assert_eq!(hay.len(), CUANTAS);
    assert!(
        hay.iter()
            .all(|e| e.ruta.extension().is_some_and(|x| x == "txt"))
    );

    // Una de la persona que se llama igual sí sale. Para saberlo se mira cada una, y una sola vez.
    let mia = b.poner("bajadas/mía/obra.mkv", "entera");
    let otra = b.poner("bajadas/mía también/obra.mkv", "entera");
    let avisos = [&mia, &otra].map(|r| fsevents::Cambio {
        carpeta: r.parent().unwrap().to_owned(),
        entera: false,
        numero: 2,
    });
    let empieza = Instant::now();
    let (_, (_, preguntas)) = sin_acabar::cuentas::durante(|| b.m.atender_cambios(&avisos));
    let caben = 1 + empieza.elapsed().as_millis() / SE_SABE.as_millis();
    assert!(preguntas as u128 <= CUANTAS as u128 * caben, "{preguntas}");
    assert!(elemento(&b.m, &mia).is_some() && elemento(&b.m, &otra).is_some());
}

/// El motor puede tenerla por un enlace, o con otras mayúsculas y otras tildes que el disco. Sigue siendo la misma.
#[tokio::test]
async fn lo_que_se_esta_bajando_no_sale_aunque_su_motor_lo_llame_de_otra_forma() {
    let b = Banco::nuevo("llamada");
    let bajadas = b.base.join("bajadas");
    let entera = b.poner("bajadas/Entera.mkv", "x");
    b.poner("bajadas/Por enlace.mkv", "x");
    b.poner("bajadas/Canci\u{f3}n.mkv", "x");
    b.poner("bajadas/Suelta/dentro.mkv", "x");
    std::os::unix::fs::symlink(&bajadas, b.base.join("enlace")).unwrap();
    bajando(&b, "a", &b.base.join("enlace/Por enlace.mkv"));
    // En un disco que distinga mayúsculas serían dos archivos.
    let otra = bajadas.join("CANCIO\u{301}N.MKV");
    let distingue = !otra.exists();
    bajando(&b, "b", &otra);
    // De la que aún no se sabe qué trae, se conoce su carpeta.
    bajando(&b, "c", &bajadas.join("Suelta"));
    b.m.mirar_en(&bajadas, Hondo::Todo).unwrap();
    let hay = b.m.store().elementos().unwrap();
    assert!(hay.iter().any(|e| e.ruta == entera));
    assert_eq!(hay.len(), 1 + usize::from(distingue), "{hay:#?}");
    // Al acabar, sale.
    b.m.store().quitar("a").unwrap();
    b.m.mirar_en(&bajadas, Hondo::Todo).unwrap();
    assert!(elemento(&b.m, &bajadas.join("Por enlace.mkv")).is_some());
}

/// macOS avisa a veces de la carpeta en la que se ha creado la que se mira: se mira la suya sin abrir la otra.
#[tokio::test]
async fn si_avisa_de_la_de_encima_se_mira_la_suya_sin_abrirla() {
    use std::os::unix::fs::PermissionsExt as _;
    let b = Banco::nuevo("encima");
    let suya = b.poner("Downloads/Suya/a.txt", "a");
    let (raiz, encima) = (suya.parent().unwrap(), b.base.join("Downloads"));
    let de_la_biblioteca = crate::store::Raiz {
        ruta: raiz.to_owned(),
        aviso: None,
    };
    b.m.store().poner_raiz(&de_la_biblioteca, 1).unwrap();
    let poner = |modo| {
        std::fs::set_permissions(&encima, std::fs::Permissions::from_mode(modo)).unwrap();
    };
    poner(0o300);
    let aviso = fsevents::Cambio {
        carpeta: encima.clone(),
        entera: false,
        numero: 1,
    };
    let cambia = b.m.atender_cambios(&[aviso]);
    poner(0o755);
    assert!(cambia && elemento(&b.m, &suya).is_some());
}

/// Una que se va y vuelve se mira otra vez; y la carpeta de eD2k, que es de todas, no se da por de una.
#[tokio::test]
async fn una_descarga_que_vuelve_entra_otra_vez_y_la_carpeta_de_ed2k_no_es_de_ninguna() {
    let b = Banco::nuevo("regresa");
    let suyo = b.poner("lejos/Nosferatu.mkv", "x");
    b.poner("ed2k/de otra.mkv", "y");
    let alta = |id: &str, motor, ruta: &Path| {
        let d = Descarga {
            infohash: id.into(),
            nombre: "x".into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(ruta.display().to_string()),
        };
        b.m.store().alta(&d).unwrap();
    };
    alta("a", EngineKind::Directa, &suyo);
    alta("b", EngineKind::Amule, &b.base.join("ed2k"));
    let mut ya = HashSet::new();
    assert!(b.m.mirar_descargas(&mut ya).unwrap());
    assert_eq!(b.m.store().elementos().unwrap().len(), 1);
    assert!(!b.m.mirar_descargas(&mut ya).unwrap(), "ya se sabe");
    let otro = b.base.join("fuera.mkv");
    std::fs::rename(&suyo, &otro).unwrap();
    b.m.mirar_descargas(&mut ya).unwrap();
    assert!(ya.is_empty(), "se fue");
    std::fs::rename(&otro, &suyo).unwrap();
    b.m.mirar_descargas(&mut ya).unwrap();
    assert_eq!(ya.len(), 1);
    // Al quitarla de la lista deja de salir, y si vuelve sale otra vez sin reabrir la app.
    b.m.store().quitar("a").unwrap();
    assert!(b.m.mirar_descargas(&mut ya).unwrap(), "hay que releer");
    assert!(ya.is_empty() && b.m.store().elementos().unwrap().is_empty());
    assert!(!b.m.mirar_descargas(&mut ya).unwrap(), "una vez");
    alta("a", EngineKind::Directa, &suyo);
    assert!(b.m.mirar_descargas(&mut ya).unwrap());
    assert_eq!(b.m.store().elementos().unwrap().len(), 1);
}

/// Una subcarpeta que no se deja leer, o un disco que se va, no borran nada de lo que se sabía.
#[test]
fn lo_que_solo_esta_lejos_no_se_da_por_borrado() {
    use std::os::unix::fs::PermissionsExt as _;
    let b = Banco::nuevo("lejos");
    let nas = b.base.join("nas");
    let (una, dos) = (
        b.poner("nas/Cine/Metropolis.mkv", "x"),
        b.poner("nas/Series/Silo S01E01.mkv", "y"),
    );
    let store = b.m.store();
    let raiz = crate::store::Raiz {
        ruta: nas.clone(),
        aviso: None,
    };
    store.poner_raiz(&raiz, 1).unwrap();
    assert!(b.m.mirar_en(&nas, Hondo::Todo).unwrap());

    // No se puede entrar en una: lo suyo se queda, y en la otra se nota lo que falta.
    let modo = |m| {
        let suya = std::fs::Permissions::from_mode(m);
        std::fs::set_permissions(nas.join("Series"), suya).unwrap();
    };
    modo(0o000);
    std::fs::remove_file(&una).unwrap();
    let cambia = b.m.mirar_en(&nas, Hondo::Todo);
    modo(0o755);
    assert!(cambia.unwrap());
    assert!(elemento(&b.m, &una).is_none() && elemento(&b.m, &dos).is_some());

    // Era de la red, y al desmontarla queda una carpeta vacía de este Mac.
    store
        .poner_origen(&nas, Some("//ana@nas.local/Cosas"))
        .unwrap();
    let aparte = b.base.join("aparte");
    std::fs::rename(&nas, &aparte).unwrap();
    for vacia in [false, true] {
        if vacia {
            std::fs::create_dir(&nas).unwrap();
        }
        assert_eq!(b.m.disco_ausente(&nas).as_deref(), Some("Cosas"));
        assert!(b.m.mirar_en(&nas, Hondo::Todo).is_err());
        assert!(elemento(&b.m, &dos).is_some_and(|e| !e.falta));
    }
    // Vuelve con lo que tenía.
    std::fs::remove_dir(&nas).unwrap();
    std::fs::rename(&aparte, &nas).unwrap();
    assert!(b.m.disco_ausente(&nas).is_none());
    b.m.mirar_en(&nas, Hondo::Todo).unwrap();
    assert!(elemento(&b.m, &dos).is_some());
}

/// Con miles, lo primero sale antes de que se acabe de leer, y al acabar es lo mismo que mirarla de una vez.
#[test]
fn una_carpeta_nueva_se_va_poniendo_segun_se_lee() {
    let b = Banco::nuevo("poco-a-poco");
    for i in 0..900 {
        b.poner(&format!("Suyas/{}/{i:04}.txt", i % 3), "x");
    }
    let suya = b.base.join("Suyas");
    let raiz = crate::store::Raiz {
        ruta: suya.clone(),
        aviso: None,
    };
    b.m.store().poner_raiz(&raiz, 1).unwrap();
    let cuantos = || b.m.store().elementos().unwrap().len();
    let mut iban = Vec::new();
    b.m.mirar_poco_a_poco(&suya, || iban.push(cuantos()))
        .unwrap();
    assert!(iban.len() >= 3 && iban[0] < 900, "{iban:?}");
    assert_eq!((iban.last(), cuantos()), (Some(&900), 900));
    assert!(
        !b.m.mirar_en(&suya, Hondo::Todo).unwrap(),
        "no queda nada por poner"
    );
}
