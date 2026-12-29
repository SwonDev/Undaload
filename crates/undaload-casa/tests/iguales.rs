//! Dos Mac de la persona con una carpeta igual, por la interfaz de este Mac y con el disco de verdad. No se espera a los
//! avisos de macOS, que con el Mac ocupado tardan: los suyos se prueban en `undaload_engines::fsevents`.

use undaload_encierro as _;

mod comun;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use comun::{Casa, contenido, esperar, mios, un_rato};
use undaload_casa::iguales::{Igual, Marcha, NoVale};

fn pone(ruta: &Path, que: &[u8], hace: u64) {
    fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    // Como lo guarda un programa: entero, y de una vez.
    let antes = ruta.with_extension("crdownload");
    fs::write(&antes, que).unwrap();
    let archivo = fs::File::options().write(true).open(&antes).unwrap();
    let cuando = SystemTime::now() - Duration::from_secs(hace);
    archivo.set_modified(cuando).unwrap();
    fs::rename(&antes, ruta).unwrap();
}

fn carpeta(casa: &Casa) -> PathBuf {
    let suya = casa.dentro("Documentos");
    fs::create_dir_all(&suya).unwrap();
    suya
}

fn una(casa: &Casa) -> Option<Igual> {
    casa.casa.mirar_iguales().borrow().carpetas.first().cloned()
}

fn marcha(casa: &Casa) -> Option<Marcha> {
    una(casa).map(|i| i.marcha)
}

fn dice(ruta: &Path) -> Option<Vec<u8>> {
    fs::read(ruta).ok()
}

/// Uno la propone y el otro la acepta.
async fn iguales(uno: &Casa, otro: &Casa) -> (PathBuf, PathBuf) {
    mios(uno, otro).await;
    let (a, b) = (carpeta(uno), carpeta(otro));
    let id = uno.casa.tener_igual(&otro.casa.huella(), &a).unwrap();
    let propuestas = otro.casa.mirar_iguales();
    esperar(|| !propuestas.borrow().propuestas.is_empty()).await;
    let suya = propuestas.borrow().propuestas[0].clone();
    assert_eq!(
        (suya.id.as_str(), suya.nombre.as_str()),
        (id.as_str(), "Documentos")
    );
    otro.casa.aceptar_igual(&id, &b).unwrap();
    esperar(|| marcha(uno) == Some(Marcha::Iguales) && marcha(otro) == Some(Marcha::Iguales)).await;
    (a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_se_pone_se_cambia_y_se_quita_en_uno_pasa_al_otro() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    pone(&carpeta(&salon).join("Informes/año.txt"), b"uno", 60);
    let grande = contenido(7_000_000);
    pone(&carpeta(&estudio).join("grande.bin"), &grande, 60);
    let (a, b) = iguales(&salon, &estudio).await;
    esperar(|| dice(&b.join("Informes/año.txt")).as_deref() == Some(b"uno")).await;
    esperar(|| dice(&a.join("grande.bin")).as_ref() == Some(&grande)).await;
    pone(&b.join("Informes/año.txt"), b"dos", 30);
    estudio.casa.revisar_iguales();
    esperar(|| dice(&a.join("Informes/año.txt")).as_deref() == Some(b"dos")).await;
    fs::remove_file(a.join("grande.bin")).unwrap();
    salon.casa.revisar_iguales();
    esperar(|| !b.join("grande.bin").exists()).await;
    pone(&a.join("nueva/dentro/uno.txt"), b"nuevo", 30);
    salon.casa.revisar_iguales();
    esperar(|| dice(&b.join("nueva/dentro/uno.txt")).as_deref() == Some(b"nuevo")).await;
}

/// Con el otro apagado se cambia lo mismo en los dos.
#[tokio::test(flavor = "multi_thread")]
async fn si_los_dos_lo_cambian_sin_verse_se_quedan_las_dos() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    pone(&carpeta(&salon).join("Carta.txt"), b"antes", 900);
    let (a, b) = iguales(&salon, &estudio).await;
    esperar(|| b.join("Carta.txt").exists()).await;
    estudio.casa.apagar();
    pone(&a.join("Carta.txt"), b"la del salon", 60);
    pone(&b.join("Carta.txt"), b"la del estudio", 30);
    un_rato().await;
    estudio.casa.encender_en(vec![undaload_casa::Red::propia()]);
    salon.llamar(&estudio).await;
    let copia = "Carta (cambiado en Salón).txt";
    for c in [&a, &b] {
        esperar(|| dice(&c.join("Carta.txt")).as_deref() == Some(b"la del estudio")).await;
        esperar(|| dice(&c.join(copia)).as_deref() == Some(b"la del salon")).await;
    }
    esperar(|| una(&salon).is_some_and(|i| i.dobles == [a.canonicalize().unwrap().join(copia)]))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hasta_que_se_acepta_no_sale_nada_y_a_quien_no_es_suyo_nunca() {
    let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    ana.fiarse(&luis).await;
    let a = carpeta(&ana);
    let no = ana.casa.tener_igual(&luis.casa.huella(), &a);
    assert_eq!(no, Err(NoVale::NoEsMio));
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    mios(&salon, &estudio).await;
    let a = carpeta(&salon);
    pone(&a.join("secreta.txt"), b"x", 60);
    let id = salon.casa.tener_igual(&estudio.casa.huella(), &a).unwrap();
    esperar(|| marcha(&salon) == Some(Marcha::SinAceptar)).await;
    assert!(estudio.base.iguales_por_hacer(&id).unwrap().is_empty());
    // No la quiere: en el otro también se deja, y los archivos se quedan.
    estudio.casa.no_quiero_igual(&id);
    salon.casa.apagar();
    salon.casa.encender_en(vec![undaload_casa::Red::propia()]);
    salon.llamar(&estudio).await;
    esperar(|| una(&salon).is_none()).await;
    assert!(a.join("secreta.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn vaciarla_en_uno_no_la_vacia_en_el_otro_sin_preguntar() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    for n in 0..30 {
        pone(
            &carpeta(&salon).join(format!("{n}.txt")),
            format!("el {n}").as_bytes(),
            60,
        );
    }
    let (a, b) = iguales(&salon, &estudio).await;
    let hay = |c: &Path| {
        fs::read_dir(c)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().extension().is_some())
            .count()
    };
    esperar(|| hay(&b) == 30).await;
    esperar(|| marcha(&estudio) == Some(Marcha::Iguales)).await;
    for n in 0..30 {
        fs::remove_file(a.join(format!("{n}.txt"))).unwrap();
    }
    salon.casa.revisar_iguales();
    // Puede enterarse en dos veces, y entonces solo se pregunta por las que quedan.
    esperar(|| matches!(marcha(&estudio), Some(Marcha::SeQuitanMuchos { .. }))).await;
    assert!(hay(&b) > 10);
    let id = una(&estudio).unwrap().id;
    let quedaban = hay(&b);
    estudio.casa.quitarlos_tambien(&id, false);
    esperar(|| hay(&a) == quedaban).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn al_dejar_de_ser_suyo_se_deja_de_pasar_y_no_se_borra_nada() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    pone(&carpeta(&salon).join("Carta.txt"), b"una", 60);
    let (a, b) = iguales(&salon, &estudio).await;
    esperar(|| b.join("Carta.txt").exists()).await;
    assert!(salon.casa.es_mio(&estudio.casa.huella(), false));
    esperar(|| una(&salon).is_none()).await;
    pone(&b.join("otra.txt"), b"dos", 60);
    estudio.casa.revisar_iguales();
    un_rato().await;
    assert!(a.join("Carta.txt").exists() && b.join("Carta.txt").exists());
    assert!(!a.join("otra.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn hay_carpetas_que_no_pueden_ser() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    mios(&salon, &estudio).await;
    let con = estudio.casa.huella();
    let casa = std::env::var("HOME").unwrap();
    for mala in ["/", "/Applications", "/Volumes", casa.as_str(), "/Users"] {
        let no = salon.casa.tener_igual(&con, Path::new(mala));
        assert!(matches!(no, Err(NoVale::Demasiado)), "{mala}: {no:?}");
    }
    let a = carpeta(&salon);
    fs::create_dir_all(a.join("dentro")).unwrap();
    salon.casa.tener_igual(&con, &a).unwrap();
    assert_eq!(
        salon.casa.tener_igual(&con, &a.join("dentro")),
        Err(NoVale::YaEsta)
    );
    assert_eq!(salon.casa.tener_igual(&con, &a), Err(NoVale::YaEsta));
}
