use std::time::{Duration, SystemTime};

use super::*;

const HOY: Cuando<'static> = Cuando {
    ahora: "2026-12-29 07.40",
    guarda_desde: "2026-11-29",
};

struct Taller(PathBuf);

impl Taller {
    fn nuevo(nombre: &str) -> Self {
        let raiz = std::env::temp_dir().join(format!("respaldo-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(raiz.join("Cine")).unwrap();
        std::fs::create_dir_all(raiz.join("disco")).unwrap();
        Self(raiz.canonicalize().unwrap())
    }

    /// Escrito hace un rato: `hace`, en segundos.
    fn poner(&self, dentro: &str, que: &[u8], hace: u64) -> PathBuf {
        let ruta = self.0.join(dentro);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, que).unwrap();
        let cuando = SystemTime::now() - Duration::from_secs(hace);
        File::options()
            .write(true)
            .open(&ruta)
            .unwrap()
            .set_modified(cuando)
            .unwrap();
        ruta
    }

    fn copia(&self) -> Copia {
        let nombres = ["Copia", "Biblioteca", "Versiones anteriores"];
        Copia::crear(&self.0.join("disco"), nombres, &[self.0.join("Cine")]).unwrap()
    }

    fn fuentes(&self) -> Lista {
        Lista {
            fuentes: vec![Fuente {
                de: self.0.join("Cine"),
                a: "Cine".to_owned(),
            }],
            fuera: BTreeSet::new(),
        }
    }

    fn hacer(&self) -> Resumen {
        match self.copia().hacer(&self.fuentes(), HOY, &Marcha::default()) {
            Fin::Entera(r) => r,
            otro => panic!("{otro:?}"),
        }
    }

    /// Lo que hay en una carpeta de la copia, con lo que lleva cada archivo.
    fn hay(&self, en: &str) -> BTreeMap<String, String> {
        let raiz = self.0.join("disco/Copia").join(en);
        let mut v = Visto::default();
        v.recorrer(&raiz, "", &|| true);
        let lee =
            |c: &Cosa| String::from_utf8_lossy(&std::fs::read(&c.sitio).unwrap()).into_owned();
        v.hay.values().map(|c| (c.ruta.clone(), lee(c))).collect()
    }
}

impl Drop for Taller {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn con(pares: &[(&str, &str)]) -> BTreeMap<String, String> {
    pares
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn se_copia_todo_y_la_segunda_vez_no_se_copia_nada() {
    let t = Taller::nuevo("todo");
    t.poner("Cine/Sintel.mkv", b"dragones", 100);
    t.poner("Cine/Series/Año 1/uno.mkv", b"uno", 100);
    let r = t.hacer();
    assert_eq!((r.nuevos, r.bytes), (2, 11));
    let esta = con(&[
        ("Cine/Series/Año 1/uno.mkv", "uno"),
        ("Cine/Sintel.mkv", "dragones"),
    ]);
    assert_eq!(t.hay("Biblioteca"), esta);
    assert_eq!(t.hacer(), Resumen::default());
    // Ni restos ni nada que explicar en su carpeta.
    let ocultos: Vec<_> = std::fs::read_dir(t.0.join("disco/Copia"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(ocultos.len(), 2, "{ocultos:?}");
}

#[test]
fn lo_cambiado_y_lo_quitado_se_guarda_en_las_versiones() {
    let t = Taller::nuevo("versiones");
    t.poner("Cine/guion.txt", b"primero", 100);
    let fuera = t.poner("Cine/vieja.avi", b"la vieja", 100);
    t.hacer();
    t.poner("Cine/guion.txt", b"segundo", 10);
    std::fs::remove_file(fuera).unwrap();
    let r = t.hacer();
    assert_eq!((r.nuevos, r.cambiados, r.apartados), (1, 1, 1));
    assert_eq!(t.hay("Biblioteca"), con(&[("Cine/guion.txt", "segundo")]));
    let guardado = con(&[
        ("2026-12-29 07.40/Cine/guion.txt", "primero"),
        ("2026-12-29 07.40/Cine/vieja.avi", "la vieja"),
    ]);
    assert_eq!(t.hay("Versiones anteriores"), guardado);
    // Otra en el mismo minuto no pisa la que había.
    t.poner("Cine/guion.txt", b"tercero!", 5);
    t.hacer();
    assert_eq!(t.hay("Versiones anteriores").len(), 3);
}

#[test]
fn si_su_disco_no_esta_no_se_da_nada_por_quitado() {
    let t = Taller::nuevo("falta");
    t.poner("Cine/Sintel.mkv", b"dragones", 100);
    t.hacer();
    std::fs::rename(t.0.join("Cine"), t.0.join("otra")).unwrap();
    assert_eq!(t.hacer(), Resumen::default());
    assert_eq!(t.hay("Biblioteca"), con(&[("Cine/Sintel.mkv", "dragones")]));
}

#[test]
fn una_carpeta_que_no_se_puede_leer_no_vacia_su_copia() {
    use std::os::unix::fs::PermissionsExt as _;
    let t = Taller::nuevo("cerrada");
    t.poner("Cine/Suya/Sintel.mkv", b"dragones", 100);
    t.poner("Cine/otra.mkv", b"otra", 100);
    t.hacer();
    let suya = t.0.join("Cine/Suya");
    std::fs::set_permissions(&suya, std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = t.hacer();
    std::fs::set_permissions(&suya, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(r.apartados, 0);
    assert_eq!(t.hay("Biblioteca").len(), 2);
}

#[test]
fn mover_o_cambiar_de_nombre_no_copia_otra_vez() {
    let t = Taller::nuevo("mover");
    let grande = vec![7; 2 << 20];
    t.poner("Cine/a.mkv", &grande, 100);
    t.poner("Cine/nota.txt", b"nota", 100);
    t.hacer();
    std::fs::create_dir_all(t.0.join("Cine/Animación")).unwrap();
    std::fs::rename(
        t.0.join("Cine/a.mkv"),
        t.0.join("Cine/Animación/Sintel.mkv"),
    )
    .unwrap();
    std::fs::rename(
        t.0.join("Cine/nota.txt"),
        t.0.join("Cine/Animación/nota.txt"),
    )
    .unwrap();
    let r = t.hacer();
    assert_eq!((r.movidos, r.nuevos, r.apartados, r.bytes), (2, 0, 0, 0));
    let hay: Vec<_> = t.hay("Biblioteca").into_keys().collect();
    assert_eq!(
        hay,
        ["Cine/Animación/Sintel.mkv", "Cine/Animación/nota.txt"]
    );
}

#[test]
fn lo_que_se_quedo_sin_asegurar_se_comprueba_leyendolo() {
    let t = Taller::nuevo("dudoso");
    let suyo = t.poner("Cine/Sintel.mkv", b"dragones", 100);
    t.poner("Cine/otra.mkv", b"otra", 100);
    t.hacer();
    // Mide lo mismo y es de la misma hora, pero no es lo mismo: se fue la luz antes de acabar.
    let roto = t.0.join("disco/Copia/Biblioteca/Cine/Sintel.mkv");
    std::fs::write(&roto, b"dr\0\0\0\0\0\0").unwrap();
    let fecha = suyo.metadata().unwrap().modified().unwrap();
    File::options()
        .write(true)
        .open(&roto)
        .unwrap()
        .set_modified(fecha)
        .unwrap();
    assert_eq!(t.hacer(), Resumen::default(), "nadie lo sabe todavía");
    std::fs::write(
        t.0.join("disco/Copia").join(A_MEDIAS),
        "Cine/Sintel.mkv\0Cine/otra.mkv\0",
    )
    .unwrap();
    assert_eq!(t.hacer().nuevos, 1);
    assert_eq!(t.hay("Biblioteca")["Cine/Sintel.mkv"], "dragones");
}

#[test]
fn se_puede_parar_y_sigue_por_donde_iba() {
    let t = Taller::nuevo("parar");
    t.poner("Cine/a.mkv", b"a", 100);
    let marcha = Marcha::default();
    marcha.parar();
    assert!(matches!(
        t.copia().hacer(&t.fuentes(), HOY, &marcha),
        Fin::Parada(_)
    ));
    assert_eq!(t.hacer().nuevos, 1);
}

#[test]
fn si_se_quita_el_disco_se_dice() {
    let t = Taller::nuevo("quitado");
    t.poner("Cine/a.mkv", b"a", 100);
    let copia = t.copia();
    std::fs::rename(t.0.join("disco"), t.0.join("cajón")).unwrap();
    let fin = copia.hacer(&t.fuentes(), HOY, &Marcha::default());
    assert!(matches!(fin, Fin::SeHaIdo(_)), "{fin:?}");
    assert!(!t.0.join("disco").exists(), "no se hace otra en su sitio");
}

#[test]
fn se_encuentra_por_sus_senas_y_no_por_su_sitio() {
    let t = Taller::nuevo("senas");
    let copia = t.copia();
    assert_eq!(
        Copia::buscar(copia.id(), copia.ruta(), &[]).as_ref(),
        Some(&copia)
    );
    assert_eq!(Copia::buscar("otra", copia.ruta(), &[]), None);
    // El mismo disco con otro nombre.
    let antes = Path::new("/Volumes/Copias/disco/Copia");
    let hallada = Copia::buscar(copia.id(), antes, std::slice::from_ref(&t.0)).unwrap();
    assert_eq!(hallada.ruta(), copia.ruta());
    // Volver a elegir el mismo sitio sigue con ella.
    assert_eq!(t.copia(), copia);
}

#[test]
fn no_puede_ir_dentro_de_la_biblioteca() {
    let t = Taller::nuevo("dentro");
    let (cine, nombres) = (t.0.join("Cine"), ["C", "B", "V"]);
    assert_eq!(
        Copia::crear(&cine, nombres, std::slice::from_ref(&cine)),
        Err(NoVale::Dentro)
    );
    assert_eq!(Copia::crear(&t.0, nombres, &[cine]), Err(NoVale::Dentro));
}

#[test]
fn un_archivo_donde_habia_una_carpeta_y_al_reves() {
    let t = Taller::nuevo("cambio");
    t.poner("Cine/x/dentro.mkv", b"dentro", 100);
    t.poner("Cine/y", b"suelto", 100);
    t.hacer();
    std::fs::remove_dir_all(t.0.join("Cine/x")).unwrap();
    std::fs::remove_file(t.0.join("Cine/y")).unwrap();
    t.poner("Cine/x", b"ahora suelto", 50);
    t.poner("Cine/y/dentro.mkv", b"ahora dentro", 50);
    t.hacer();
    let esta = con(&[
        ("Cine/x", "ahora suelto"),
        ("Cine/y/dentro.mkv", "ahora dentro"),
    ]);
    assert_eq!(t.hay("Biblioteca"), esta);
    assert_eq!(t.hay("Versiones anteriores").len(), 2);
}

#[test]
fn solo_se_tira_lo_que_ha_hecho_la_app() {
    assert!(es_fecha("2026-12-29 07.40"));
    assert!(es_fecha("2026-12-29 07.40 2"));
    for no in [
        "Fotos",
        "2026",
        "2026-12-29",
        "2026/12/29 07.40",
        "abcd-12-29 07.40",
    ] {
        assert!(!es_fecha(no), "{no}");
    }
}

#[test]
fn si_falta_sitio_se_tira_lo_mas_viejo_y_nunca_lo_de_este_mes() {
    let t = Taller::nuevo("sitio");
    let copia = t.copia();
    for cuando in [
        "2026-09-01 10.00",
        "2026-10-01 10.00",
        "2026-12-01 10.00",
        "Mis cosas",
    ] {
        t.poner(
            &format!("disco/Copia/Versiones anteriores/{cuando}/Cine/a.mkv"),
            b"a",
            100,
        );
    }
    let quedan = || {
        let hay = std::fs::read_dir(copia.versiones()).unwrap().flatten();
        let mut hay: Vec<String> = hay.map(|e| e.file_name().into_string().unwrap()).collect();
        hay.sort();
        hay
    };
    let mut r = Resumen::default();
    // Con la primera basta.
    assert!(copia.hacer_sitio_hasta(&|| quedan().len() < 4, HOY.guarda_desde, &mut r));
    assert_eq!(
        quedan(),
        ["2026-10-01 10.00", "2026-12-01 10.00", "Mis cosas"]
    );
    // Ni tirando todo lo que se puede.
    assert!(!copia.hacer_sitio_hasta(&|| false, HOY.guarda_desde, &mut r));
    assert_eq!(quedan(), ["2026-12-01 10.00", "Mis cosas"]);
    assert_eq!(r.tiradas, 2);
}

/// Se hacen cosas al azar en la Biblioteca y se copia de vez en cuando: la copia queda igual, y todo lo que alguna vez
/// llegó a ella sigue ahí o en las versiones.
#[test]
fn haga_lo_que_haga_la_persona_no_se_pierde_nada() {
    for semilla in 0..40_u64 {
        let t = Taller::nuevo(&format!("azar-{semilla}"));
        let mut n = semilla.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut azar = |hasta: u64| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            n % hasta
        };
        let nombres = [
            "a", "b", "c/a", "c/b", "c/d/a", "d", "d/a", "e/ñ", "e/N", "f",
        ];
        let mut llegado = BTreeSet::new();
        for vuelta in 0..12_u64 {
            for paso in 0..azar(6) {
                let uno = t.0.join("Cine").join(nombres[azar(10) as usize]);
                let otro = t.0.join("Cine").join(nombres[azar(10) as usize]);
                match azar(4) {
                    0 => {
                        let _ =
                            std::fs::remove_file(&uno).or_else(|_| std::fs::remove_dir_all(&uno));
                    }
                    1 if !otro.starts_with(&uno) && otro.symlink_metadata().is_err() => {
                        let _ = std::fs::create_dir_all(otro.parent().unwrap());
                        let _ = std::fs::rename(&uno, &otro);
                    }
                    _ => {
                        let hondo = uno.parent().unwrap();
                        if std::fs::create_dir_all(hondo).is_ok() && !uno.is_dir() {
                            let que = format!(
                                "{semilla}-{vuelta}-{paso}-{}",
                                "x".repeat(azar(9) as usize)
                            );
                            let ruta = uno.strip_prefix(&t.0).unwrap().to_str().unwrap().to_owned();
                            t.poner(&ruta, que.as_bytes(), 1000 - vuelta * 60 - paso * 5);
                        }
                    }
                }
            }
            let fin = t.copia().hacer(&t.fuentes(), HOY, &Marcha::default());
            assert!(matches!(fin, Fin::Entera(_)), "{semilla}/{vuelta}: {fin:?}");
            let mut suyo = Visto::default();
            suyo.recorrer(&t.0.join("Cine"), "Cine", &|| true);
            let lee = |c: &Cosa| std::fs::read_to_string(&c.sitio).unwrap();
            let suyo: BTreeMap<_, _> = suyo
                .hay
                .values()
                .map(|c| (c.ruta.clone(), lee(c)))
                .collect();
            assert_eq!(t.hay("Biblioteca"), suyo, "{semilla}/{vuelta}");
            llegado.extend(suyo.into_values());
        }
        let mut queda: BTreeSet<String> = t.hay("Biblioteca").into_values().collect();
        queda.extend(t.hay("Versiones anteriores").into_values());
        assert!(
            llegado.is_subset(&queda),
            "{semilla}: {:?}",
            llegado.difference(&queda)
        );
    }
}

#[test]
fn lo_que_se_queda_fuera_no_llega_y_lo_suelto_va_a_su_sitio() {
    let t = Taller::nuevo("fuera");
    let malo = t.poner("Cine/malo.exe", b"malo", 100);
    t.poner("Cine/Sintel.mkv", b"dragones", 100);
    let suelto = t.poner("Bajado/Tears.mkv", b"lagrimas", 100);
    let mut lista = t.fuentes();
    lista.fuera.insert(malo);
    let a = "Descargas/Tears.mkv".to_owned();
    lista.fuentes.push(Fuente { de: suelto, a });
    let fin = t.copia().hacer(&lista, HOY, &Marcha::default());
    assert!(matches!(fin, Fin::Entera(_)));
    let esta = con(&[
        ("Cine/Sintel.mkv", "dragones"),
        ("Descargas/Tears.mkv", "lagrimas"),
    ]);
    assert_eq!(t.hay("Biblioteca"), esta);
}

#[test]
fn se_sabe_que_dos_partes_son_del_mismo_disco() {
    assert_eq!(el_disco("/dev/disk3s1"), Some("/dev/disk3"));
    assert_eq!(el_disco("/dev/disk12s1s1"), Some("/dev/disk12"));
    assert_eq!(el_disco("/dev/disk4"), Some("/dev/disk4"));
    assert_eq!(el_disco("//ana@nas/Cine"), None);
}
