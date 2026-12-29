use super::*;

/// Una casa de mentira. Las películas, con huecos: miden y no ocupan.
struct Casa(PathBuf);

impl Casa {
    fn nueva(que: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-cerca-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        Self(base.canonicalize().unwrap())
    }

    fn poner(&self, ruta: &str, mide: u64) {
        let ruta = self.0.join(ruta);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::File::create(ruta).unwrap().set_len(mide).unwrap();
    }

    fn peliculas(&self, en: &str, cuantas: usize) {
        for i in 1..=cuantas {
            self.poner(
                &format!("{en}/{i:03} - [UCM] Obra {i} ({}).mkv", 1950 + i % 70),
                700_000_000,
            );
        }
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn libres(casa: &Casa) -> Vec<Sitio> {
    sitios(&casa.0, None, None, true)
}

#[test]
fn encuentra_la_carpeta_que_se_echa_en_falta_y_dice_como_se_llega() {
    let casa = Casa::nueva("hallada");
    casa.peliculas("Documents/aMule Downloads/Películas", 76);
    casa.poner("Documents/aMule Downloads/suelto.txt", 10);
    casa.poner("Documents/Facturas/enero.pdf", 10);
    // Unas pocas, o vídeos de nada, no son una colección.
    casa.peliculas("Movies/Del verano", 4);
    for i in 0..30 {
        casa.poner(&format!("Movies/Trozos/Obra {i} (2001).mkv"), 1_000);
    }
    let no = BTreeSet::new();
    let Cerca::Hallada(h) = mirar(&libres(&casa), &[], &no) else {
        panic!("no la encuentra");
    };
    assert_eq!((h.clase, h.cuantas), (Clase::Peliculas, 76));
    assert_eq!(h.camino, "aMule Downloads › Películas");
    let (dicho, nota) = dicho(&Cerca::Hallada(h.clone())).unwrap();
    assert_eq!(dicho, "Tienes 76 películas en aMule Downloads › Películas");
    assert!(nota.contains("No se comparte nada"));
    // Si ya se enseña o se dijo que no, no se ofrece.
    assert_eq!(
        mirar(&libres(&casa), std::slice::from_ref(&h.carpeta), &no),
        Cerca::Nada
    );
    assert_eq!(
        mirar(&libres(&casa), &[], &BTreeSet::from([h.carpeta])),
        Cerca::Nada
    );
}

#[test]
fn repartidas_en_carpetas_se_ofrece_la_que_las_tiene_todas() {
    let casa = Casa::nueva("repartidas");
    for i in 0..15 {
        casa.poner(
            &format!("Movies/Cine/Obra {i} (1999)/Obra {i} (1999).mkv"),
            700_000_000,
        );
    }
    let Cerca::Hallada(h) = mirar(&libres(&casa), &[], &BTreeSet::new()) else {
        panic!("no la encuentra");
    };
    assert_eq!((h.carpeta, h.cuantas), (casa.0.join("Movies/Cine"), 15));
}

/// Leer Documentos o Descargas haría salir el aviso de macOS: sin saber que se puede, ni se abren.
#[test]
fn lo_que_macos_guarda_no_se_lee_sin_preguntar() {
    let casa = Casa::nueva("permiso");
    casa.peliculas("Documents/Cine", 20);
    let suya = casa.0.join("Downloads/Undaload");
    let de = |suya: Option<&Path>, todo| {
        let hay = sitios(
            &casa.0,
            Some(casa.0.join("Documents/aMule Downloads")),
            suya,
            todo,
        );
        hay.into_iter()
            .map(|s| {
                (
                    s.ruta.file_name().unwrap().to_string_lossy().into_owned(),
                    s.libre,
                )
            })
            .collect::<Vec<_>>()
    };
    let con = |documentos, descargas| {
        vec![
            ("Documents".to_owned(), documentos),
            ("Movies".to_owned(), true),
            ("Downloads".to_owned(), descargas),
        ]
    };
    // La de aMule está en Documentos: va con ella.
    assert_eq!(de(None, false), con(false, false));
    assert_eq!(
        de(Some(&suya), false),
        con(false, false),
        "aún no ha guardado nada"
    );
    std::fs::create_dir_all(&suya).unwrap();
    assert_eq!(de(Some(&suya), false), con(false, true), "ya guarda ahí");
    assert_eq!(de(None, true), con(true, true));
    let cerrados = mirar(&sitios(&casa.0, None, None, false), &[], &BTreeSet::new());
    let Cerca::PorPermiso(suyos) = &cerrados else {
        panic!("{cerrados:?}");
    };
    assert_eq!(suyos.len(), 2);
    let (dicho, nota) = dicho(&cerrados).unwrap();
    assert_eq!(
        dicho,
        "¿Tienes películas, música o libros en Documentos o Descargas?"
    );
    assert!(nota.contains("macOS te preguntará"));
    let no = suyos.iter().cloned().collect();
    assert_eq!(
        mirar(&sitios(&casa.0, None, None, false), &[], &no),
        Cerca::Nada
    );
}

#[test]
fn un_no_vale_para_siempre_y_un_si_la_anade() {
    let mut s = State::default();
    let hallada = Hallada {
        carpeta: "/yo/Cine".into(),
        clase: Clase::Peliculas,
        cuantas: 20,
        camino: "Cine".into(),
    };
    s.biblioteca.cerca = Cerca::Hallada(hallada.clone());
    contestar(&mut s, false);
    assert_eq!(s.biblioteca.cerca, Cerca::Nada);
    assert!(
        s.preferencias
            .biblioteca
            .no_ofrecer
            .contains(Path::new("/yo/Cine"))
    );
    // Si entre tanto se ha añadido a mano, ya no hay nada que ofrecer.
    s.biblioteca.carpetas = vec![("/yo".into(), None)];
    recibir(&mut s, Cerca::Hallada(hallada));
    assert_eq!(s.biblioteca.cerca, Cerca::Nada);
}

/// Con solo abrir lo de las apps TV y Música, macOS pregunta si se le deja la biblioteca de Apple Music.
#[test]
fn en_lo_de_las_apps_tv_y_musica_no_se_entra() {
    let casa = Casa::nueva("apple");
    casa.peliculas("Movies/TV/Media.localized/Movies", 30);
    casa.peliculas("Movies/Cine", 14);
    let Cerca::Hallada(h) = mirar(&libres(&casa), &[], &BTreeSet::new()) else {
        panic!("no la encuentra");
    };
    assert_eq!((h.carpeta, h.cuantas), (casa.0.join("Movies/Cine"), 14));
}

/// Quien ya ha añadido una carpeta de Documentos no necesita que se le pregunte si tiene algo en Documentos.
#[test]
fn con_una_carpeta_suya_de_ahi_no_se_vuelve_a_ofrecer() {
    let sitios = || {
        Cerca::PorPermiso(vec![
            PathBuf::from("/yo/Documents"),
            PathBuf::from("/yo/Downloads"),
        ])
    };
    let mut s = State::default();
    s.biblioteca.general = Some("/yo/Downloads/Undaload".into());
    recibir(&mut s, sitios());
    assert_eq!(s.biblioteca.cerca, sitios(), "aún no ha añadido ninguna");
    s.biblioteca.carpetas = vec![("/yo/Documents/aMule Downloads".into(), None)];
    repasar(&mut s);
    assert_eq!(
        s.biblioteca.cerca,
        Cerca::PorPermiso(vec!["/yo/Downloads".into()])
    );
    s.biblioteca
        .carpetas
        .push(("/yo/Downloads/Cine".into(), None));
    recibir(&mut s, sitios());
    assert_eq!(s.biblioteca.cerca, Cerca::Nada);
}
