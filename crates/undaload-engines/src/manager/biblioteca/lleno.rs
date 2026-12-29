//! Tirar, devolver, vaciar y descomprimir con el disco lleno, o que se llena a la mitad. Todo está en una imagen pequeña que no
//! se ve: los archivos, la Papelera y la base, que es lo que le pasa a quien solo tiene un disco.

use std::mem::ManuallyDrop;

use super::*;
use crate::contenido;
use crate::store::Store;

/// Dónde está el disco, para la que se lanza dentro.
const DISCO: &str = "UNDALOAD_PRUEBA_DISCO_LLENO";
const DENTRO: &str = "manager::biblioteca::tests::lleno::lo_de_dentro_del_disco";

/// La Papelera de las pruebas va en la carpeta temporal, y se elige una vez por proceso: para que esté en el disco lleno, la
/// prueba se lanza otra vez con la temporal allí.
#[test]
fn con_el_disco_lleno_no_se_pierde_nada() {
    let base = temporal().join(format!("undaload-lleno-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let disco = Disco::montar(&base);
    let temporal = disco.0.join("t");
    std::fs::create_dir_all(&temporal).unwrap();
    let dentro = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", DENTRO, "--nocapture"])
        .env(DISCO, &disco.0)
        .env("TMPDIR", &temporal)
        // Lo suyo se va con el disco.
        .env("UNDALOAD_CONSERVAR", "1")
        .output()
        .unwrap();
    let dicho = String::from_utf8_lossy(&dentro.stdout);
    let fallo = String::from_utf8_lossy(&dentro.stderr);
    drop(disco);
    std::fs::remove_dir_all(&base).unwrap();
    assert!(dentro.status.success(), "{dicho}\n{fallo}");
    let cuenta = dicho.lines().find_map(|l| l.split_once("no han cabido: "));
    println!("{}", cuenta.expect("se ha hecho algo dentro").1);
}

/// Con distintos restos de sitio, para que se acabe en cada punto.
#[tokio::test]
async fn lo_de_dentro_del_disco() {
    let Some(donde) = std::env::var_os(DISCO) else {
        return;
    };
    // Lo desmonta quien lo ha puesto.
    let disco = ManuallyDrop::new(Disco(donde.into()));
    assert!(
        papelera().starts_with(&disco.0),
        "la Papelera no está en él"
    );
    let mut no_caben = [0; 3];
    for libre in (0..24).map(|n| n * 8_192) {
        let base = disco.0.join(format!("v{libre}"));
        let bajadas = base.join("bajadas");
        std::fs::create_dir_all(&bajadas).unwrap();
        let suyos = ["uno", "dos"].map(|n| bajadas.join(format!("{n}-{libre}.txt")));
        for s in &suyos {
            std::fs::write(s, s.to_string_lossy().repeat(200)).unwrap();
        }
        let enteros = || {
            for s in &suyos {
                assert_eq!(leer(s), s.to_string_lossy().repeat(200), "con {libre}");
            }
        };
        let m = EngineManager::nueva(Store::abrir(&base.join("undaload.db")).unwrap())
            .con_rqbit_persistente(&bajadas, &bajadas.join(".sesion"));

        // Tirar: o están los dos en la Papelera, y consta, o siguen en su sitio.
        let relleno = disco.llenar(libre);
        let fin = m.tirar("Tirar", suyos.to_vec()).await;
        disco.vaciar(&relleno);
        m.reparar_diario().await.unwrap();
        let mut hay = m.papelera().unwrap();
        for s in &suyos {
            let alli = hay.iter().any(|p| p.de == *s && p.a.exists());
            assert!(alli != s.exists(), "con {libre}: {s:?}, {hay:?}, {fin:?}");
        }
        if fin.is_err() {
            no_caben[0] += 1;
            // Lo que se quedara allí se puede devolver.
            for apunte in hay.iter().map(|p| p.apunte).collect::<BTreeSet<_>>() {
                m.deshacer(apunte).await.unwrap();
            }
            enteros();
            m.tirar("Tirar", suyos.to_vec()).await.unwrap();
            hay = m.papelera().unwrap();
        }
        assert_eq!(hay.len(), 2, "con {libre}: {hay:?}");

        // Devolver: el que no vuelva se puede devolver después.
        let apunte = hay[0].apunte;
        let relleno = disco.llenar(libre);
        let fin = m.deshacer(apunte).await;
        disco.vaciar(&relleno);
        no_caben[1] += usize::from(fin.is_err());
        let (quedan, idas) = m.papelera_y_las_idas().unwrap();
        assert_eq!(idas, 0, "con {libre}: dice que se han ido, {fin:?}");
        if !quedan.is_empty() {
            assert!(fin.is_err());
            m.deshacer(quedan[0].apunte).await.unwrap();
        }
        enteros();
        assert!(m.papelera().unwrap().is_empty());

        // Vaciar: es lo que hará quien no tiene sitio. Lo que borra la app no se cuenta como que lo ha vaciado el Mac.
        let apunte = m.tirar("Tirar", suyos.to_vec()).await.unwrap().apunte;
        let relleno = disco.llenar(libre);
        let fin = m.vaciar_papelera(&[apunte]);
        disco.vaciar(&relleno);
        no_caben[2] += usize::from(fin.is_err());
        let (quedan, idas) = m.papelera_y_las_idas().unwrap();
        assert_eq!(
            idas, 0,
            "con {libre}: dice que las ha vaciado el Mac, {fin:?}"
        );
        if !quedan.is_empty() {
            m.vaciar_papelera(&[apunte]).unwrap();
        }
        assert!(m.papelera().unwrap().is_empty());
        assert_eq!(
            std::fs::read_dir(papelera()).unwrap().count(),
            0,
            "con {libre}"
        );
        assert!(suyos.iter().all(|s| !s.exists()));
        m.cerrar().await;
        std::fs::remove_dir_all(&base).unwrap();
    }
    println!("no han cabido: {no_caben:?}, al tirar, al devolver y al vaciar");
    assert!(
        no_caben[0] > 0 && no_caben[1] > 0,
        "no se ha llegado a llenar"
    );
}

/// Se comprueba que cabe antes de empezar, y entretanto otro programa llena el disco: no queda nada a medias, y el comprimido
/// sigue entero.
#[test]
fn si_se_llena_al_descomprimir_no_queda_nada_a_medias() {
    let base = temporal().join(format!("undaload-lleno-zip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("cosas")).unwrap();
    // Que no se pueda encoger: lo que se saca mide lo mismo que lo que se lee.
    let mut azar = 0x9E37_79B9_7F4A_7C15_u64;
    let datos: Vec<u8> = (0..4 << 20)
        .map(|_| {
            azar ^= azar << 13;
            azar ^= azar >> 7;
            azar ^= azar << 17;
            azar as u8
        })
        .collect();
    for nombre in ["cosas/uno.bin", "cosas/dos.bin"] {
        std::fs::write(base.join(nombre), &datos).unwrap();
    }
    let fin = std::process::Command::new("/usr/bin/tar")
        .args(["-a", "-c", "-f", "cosas.zip", "cosas"])
        .current_dir(&base)
        .status()
        .unwrap();
    assert!(fin.success());
    // La app deja 64 MB libres: tiene que haber más que eso.
    let disco = Disco::que_mide(&base, "HFS+", "110m");
    let zip = disco.0.join("cosas.zip");
    std::fs::copy(base.join("cosas.zip"), &zip).unwrap();
    let suyos: Vec<_> = contenido::mirar(&zip)
        .unwrap()
        .into_iter()
        .filter(|e| !e.carpeta)
        .collect();
    assert_eq!(suyos.len(), 2);
    let hay = || {
        let dentro = std::fs::read_dir(&disco.0).unwrap().flatten();
        let mut dentro: Vec<String> = dentro
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.') || n.starts_with(".undaload"))
            .collect();
        dentro.sort();
        dentro
    };
    let relleno = OnceLock::new();
    // Se llena al ir a sacar el segundo.
    let vez = std::sync::atomic::AtomicUsize::new(0);
    let sigue = || {
        let uno_ya = vez.fetch_add(1, Ordering::Relaxed) > 0;
        if uno_ya {
            relleno.get_or_init(|| disco.llenar(200_000));
        }
        true
    };
    let no = contenido::sacar_elegidos(&zip, &suyos, &disco.0, sigue).unwrap_err();
    println!("dice: {no}");
    let relleno = relleno.get().expect("se ha llenado");
    assert_eq!(hay(), ["cosas.zip", "relleno"], "{no}");
    disco.vaciar(relleno);
    assert_eq!(
        std::fs::read(&zip).unwrap(),
        std::fs::read(base.join("cosas.zip")).unwrap()
    );
    // Con sitio, sale.
    let sacado = contenido::sacar_elegidos(&zip, &suyos, &disco.0, || true).unwrap();
    assert_eq!(std::fs::read(sacado.join("cosas/dos.bin")).unwrap(), datos);
    drop(disco);
    std::fs::remove_dir_all(&base).unwrap();
}
