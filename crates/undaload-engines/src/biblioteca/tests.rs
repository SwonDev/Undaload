use super::*;
use crate::store::{Ambito, Store};

struct Banco(PathBuf);

impl Banco {
    fn nuevo(que: &str) -> Self {
        let b = std::env::temp_dir().join(format!("undaload-biblio-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        Self(b.canonicalize().unwrap())
    }

    fn poner(&self, archivos: &[(&str, usize)]) {
        for (ruta, n) in archivos {
            let ruta = self.0.join(ruta);
            std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
            std::fs::write(ruta, vec![b'x'; *n]).unwrap();
        }
    }

    fn nombres(&self, vistos: &[Visto]) -> Vec<String> {
        let mut v: Vec<String> = vistos
            .iter()
            .map(|v| v.ruta.strip_prefix(&self.0).unwrap().display().to_string())
            .collect();
        v.sort();
        v
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn de_una_carpeta_cuenta_lo_que_es_algo_por_si_solo() {
    let b = Banco::nuevo("mirar");
    b.poner(&[
        ("Cine/Metropolis.mkv", 90),
        ("Cine/Metropolis.srt", 1),
        ("Cine/cartel.jpg", 2),
        ("Fotos/1.jpg", 2),
        ("Fotos/2.jpg", 2),
        ("Blender.app/Contents/MacOS/Blender", 50),
        (".oculto/a.mkv", 9),
        ("proyecto/node_modules/x/a.js", 9),
        ("bajando/a.mkv", 9),
        ("Fototeca.photoslibrary/a.jpg", 9),
        ("nota.txt", 1),
        ("a.mkv.parcial", 1),
    ]);
    std::os::unix::fs::symlink("/etc/passwd", b.0.join("enlace.txt")).unwrap();
    let a_medias = HashSet::from([b.0.join("bajando/a.mkv")]);
    let hay = mirar_carpeta(&b.0, &a_medias, Hondo::Todo).unwrap();
    assert_eq!(
        b.nombres(&hay),
        [
            "Blender.app",
            "Cine/Metropolis.mkv",
            "Fotos/1.jpg",
            "Fotos/2.jpg",
            "nota.txt"
        ]
    );
    let app = hay.iter().find(|v| v.paquete).unwrap();
    assert_eq!(app.tamano, 50);
    let aqui = mirar_carpeta(&b.0, &a_medias, Hondo::Aqui).unwrap();
    assert_eq!(b.nombres(&aqui), ["Blender.app", "nota.txt"]);
    // Que no se pueda leer no es que esté vacía.
    assert!(mirar_carpeta(&b.0.join("no está"), &a_medias, Hondo::Todo).is_err());
    let dentro = b.0.join("Blender.app/Contents/MacOS");
    assert_eq!(fuera_del_paquete(&dentro), b.0);
    assert_eq!(fuera_del_paquete(&b.0.join("Cine")), b.0.join("Cine"));
}

#[test]
fn una_descarga_de_archivos_sueltos_es_una_sola_cosa_y_una_serie_son_sus_capitulos() {
    let b = Banco::nuevo("descarga");
    b.poner(&[
        ("Juego/datos/a.dat", 900),
        ("Juego/datos/b.dat", 900),
        ("Juego/manual.pdf", 5),
        ("Serie/E1.mkv", 90),
        ("Serie/E2.mkv", 90),
        ("Serie/info.nfo", 1),
        ("Solo/raro.dat", 9),
    ]);
    let de = |n: &str| b.nombres(&mirar_descarga(&[b.0.join(n)]));
    assert_eq!(de("Juego"), ["Juego"]);
    assert_eq!(mirar_descarga(&[b.0.join("Juego")])[0].tamano, 1_805);
    assert_eq!(de("Serie"), ["Serie/E1.mkv", "Serie/E2.mkv"]);
    assert_eq!(de("Solo"), ["Solo/raro.dat"]);
    assert_eq!(de("Serie/E1.mkv"), ["Serie/E1.mkv"]);
    assert!(de("no está").is_empty());
}

#[test]
fn las_etiquetas_y_la_marca_de_descarga_se_leen_del_archivo() {
    let b = Banco::nuevo("etiquetas");
    b.poner(&[("a.txt", 1)]);
    let a = b.0.join("a.txt");
    assert!(etiquetas::leer(&a).is_empty());
    let suyas = vec!["Pendiente".to_owned(), "Año nuevo".to_owned()];
    etiquetas::poner(&a, &suyas).unwrap();
    crate::cuarentena::Cuarentena::nueva(&b.0)
        .marcar(&a)
        .unwrap();
    let v = &mirar_carpeta(&b.0, &HashSet::new(), Hondo::Aqui).unwrap()[0];
    assert_eq!(v.etiquetas, suyas);
    assert!(v.bajado);
    etiquetas::poner(&a, &[]).unwrap();
    assert!(etiquetas::leer(&a).is_empty());
}

/// Un clon y un enlace duro llevan lo mismo dentro y no ocupan: no se promete lo que no se va a recuperar.
#[test]
fn de_los_repetidos_se_dice_lo_que_se_recupera_de_verdad() {
    let b = Banco::nuevo("repetidos");
    let grande = 300 * 1024;
    b.poner(&[
        ("a.bin", grande),
        ("otro.bin", grande + 1),
        ("mini1", 5),
        ("mini2", 5),
    ]);
    let bytes: Vec<u8> = (0..grande).map(|i| (i % 251) as u8).collect();
    std::fs::write(b.0.join("a.bin"), &bytes).unwrap();
    std::fs::write(b.0.join("copia.bin"), &bytes).unwrap();
    copiar_todo(&b.0.join("a.bin"), &b.0, "clon.bin").unwrap();
    let mut distinto = bytes.clone();
    distinto[7] ^= 1;
    std::fs::write(b.0.join("casi.bin"), distinto).unwrap();
    let s = Store::en_memoria().unwrap();
    let vistos = mirar_carpeta(&b.0, &HashSet::new(), Hondo::Aqui).unwrap();
    s.poner_vistos(&Ambito::Carpeta(&b.0), &vistos, 1).unwrap();
    let elementos = s.elementos().unwrap();
    let id = |n: &str| elementos.iter().find(|e| e.ruta == b.0.join(n)).unwrap().id;
    let parar = std::sync::atomic::AtomicBool::new(false);
    let hay = duplicados::buscar(&s, &elementos, &parar, |_, _| {});
    assert_eq!(hay.len(), 1, "{hay:?}");
    let suyos: HashSet<i64> = hay[0].elementos.iter().map(|c| c.id).collect();
    assert_eq!(
        suyos,
        HashSet::from([id("a.bin"), id("copia.bin"), id("clon.bin")])
    );
    // Quedándose el original, se va la copia de verdad; el clon no devuelve nada.
    let de_verdad = hay[0].se_recupera(id("a.bin"));
    assert_eq!(de_verdad, grande as u64);
    // Quedándose la copia, se van el original y su clon, que comparten los bloques.
    assert_eq!(hay[0].se_recupera(id("copia.bin")), grande as u64);
    assert!(
        s.elementos()
            .unwrap()
            .iter()
            .filter(|e| e.huella.is_some())
            .count()
            >= 3
    );
}
