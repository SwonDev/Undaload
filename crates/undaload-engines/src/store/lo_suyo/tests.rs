use super::*;
use crate::musica::{Lista, Oida, Pieza};
use crate::store::{Ambito, Coleccion, Marca, Raiz};

/// Sin lo que solo sabe la interfaz: lo último visto manda si va más lejos, y los apuntes se ponen detrás.
fn como() -> Como<'static> {
    Como {
        aporta: &|m, aqui| aqui.is_none_or(|a| a.cuando < m.cuando && a.segundo < m.segundo),
        juntar: &|aqui, alli| match aqui {
            None => Some(alli.to_owned()),
            Some(aqui) if aqui.contains(alli) => None,
            Some(aqui) => Some(format!("{aqui}+{alli}")),
        },
        quiero_ver: None,
    }
}

fn en_disco(ruta: &str, tamano: u64, modificado: i64) -> EnDisco {
    EnDisco {
        ruta: ruta.into(),
        tamano,
        modificado,
        inodo: tamano + modificado.cast_unsigned(),
        ..EnDisco::default()
    }
}

fn mirar(s: &Store, carpeta: &str, hay: &[EnDisco]) {
    s.poner_vistos(&Ambito::Carpeta(Path::new(carpeta)), hay, 1_000)
        .expect("mirar");
}

fn numero(s: &Store, ruta: &str) -> i64 {
    let hay = s.elementos().expect("índice");
    let suyo = hay.iter().find(|e| e.ruta == Path::new(ruta));
    suyo.unwrap_or_else(|| panic!("falta {ruta}: {hay:?}")).id
}

/// Un Mac con algo de cada.
fn alli() -> Store {
    let s = Store::en_memoria().expect("base");
    mirar(
        &s,
        "/alli",
        &[
            en_disco("/alli/libro.epub", 10, 5),
            en_disco("/alli/playa.mp4", 20, 6),
            en_disco("/alli/otra.mp4", 30, 7),
        ],
    );
    let (libro, playa) = (
        numero(&s, "/alli/libro.epub"),
        numero(&s, "/alli/playa.mp4"),
    );
    s.poner_favoritos(&[playa], true, 50).expect("favorito");
    let grupo = Coleccion {
        id: s.crear_coleccion("Verano").expect("colección"),
        nombre: "Verano".into(),
        elementos: vec![playa, libro],
        regla: None,
    };
    s.guardar_coleccion(&grupo).expect("colección");
    s.guardar_adultos(&[(libro, Some(false))]).expect("adultos");
    s.marcar_privada("/alli/playa.mp4").expect("privada");
    s.poner_raiz(
        &Raiz {
            ruta: "/alli".into(),
            aviso: None,
        },
        1,
    )
    .expect("carpeta");
    let marca = Marca {
        parte: 3,
        de: 9,
        donde: "3:0".into(),
    };
    s.guardar_lectura("epub:10:5", &marca, 60).expect("lectura");
    s.guardar_apuntes("epub:10:5", Some("nota"), 60)
        .expect("apuntes");
    s.guardar_vistos(&[(
        "descarga:suyo:/alli/playa.mp4#playa.mp4".into(),
        Some(Visto {
            visto: true,
            cuando: 70,
            titulo: "Playa".into(),
            ruta: "/alli/playa.mp4".into(),
            ..Visto::default()
        }),
    )])
    .expect("visto");
    s.guardar_miradas(&[Mirada {
        obra: "descarga:suyo:/alli/playa.mp4".into(),
        ruta: "/alli/playa.mp4".into(),
        titulo: "Playa".into(),
        segundo: 40.0,
        cuando: 70,
        ..Mirada::default()
    }])
    .expect("mirada");
    s.guardar_obras(&[super::super::Apuntada {
        clave: "serie:silo".into(),
        titulo: Some("Silo".into()),
        estrellas: Some(5),
        ficha: Some("{}".into()),
        ..super::super::Apuntada::default()
    }])
    .expect("obra");
    let cancion = Pieza {
        id: 7,
        ruta: "/alli/m/a.flac".into(),
        tamano: 100,
        modificado: 8,
        descarga: None,
    };
    s.poner_canciones(std::slice::from_ref(&cancion), 9)
        .expect("canción");
    s.guardar_oida(
        &cancion.ruta,
        &Oida {
            veces: 4,
            ultima: 80,
            ..Oida::default()
        },
    )
    .expect("oída");
    s.guardar_lista(&Lista {
        nombre: "Coche".into(),
        rutas: vec![cancion.ruta.clone(), cancion.ruta],
        ..Lista::default()
    })
    .expect("lista");
    s
}

/// Con sus carpetas donde están aquí.
fn mudado(s: &Store) -> LoSuyo {
    let mut suyo = s.lo_suyo().expect("lo suyo");
    suyo.mudar(&|r| Some(Path::new("/aqui").join(r.strip_prefix("/alli").ok()?)));
    suyo
}

#[test]
fn traerlo_dos_veces_es_como_traerlo_una() {
    let suyo = mudado(&alli());
    let aqui = Store::en_memoria().expect("base");
    let ensayo = aqui.que_sumaria(&suyo, &como(), 500).expect("ensayo");
    assert_eq!(aqui.lo_suyo().expect("nada"), LoSuyo::default());
    let una = aqui.sumar_lo_suyo(&suyo, &como(), 500).expect("sumar");
    assert_eq!(una, ensayo, "se hace lo que se dijo");
    assert_eq!(
        (
            una.favoritos,
            una.colecciones,
            una.en_colecciones,
            una.obras
        ),
        (1, 1, 2, 1)
    );
    assert_eq!((una.vistos, una.miradas, una.lecturas), (1, 1, 1));
    assert_eq!((una.libros, una.canciones), (1, 1));
    assert_eq!((una.listas, una.en_listas), (1, 2));
    let queda = aqui.lo_suyo().expect("lo suyo");
    let otra = aqui.sumar_lo_suyo(&suyo, &como(), 501).expect("sumar");
    let nada = Sumado {
        esperan: otra.esperan,
        ..Sumado::default()
    };
    assert_eq!(otra, nada);
    assert_eq!(aqui.lo_suyo().expect("lo suyo"), queda);
    // Y de aquí a un tercero va lo mismo, aunque los archivos no hayan aparecido nunca.
    let tercero = Store::en_memoria().expect("base");
    tercero.sumar_lo_suyo(&queda, &como(), 502).expect("sumar");
    let alla = tercero.lo_suyo().expect("lo suyo");
    assert_eq!(alla.archivos, queda.archivos);
    assert_eq!((alla.miradas, alla.apuntes), (queda.miradas, queda.apuntes));
}

#[test]
fn lo_de_un_archivo_espera_y_va_con_el_aparezca_donde_aparezca() {
    let aqui = Store::en_memoria().expect("base");
    aqui.sumar_lo_suyo(&mudado(&alli()), &como(), 500)
        .expect("sumar");
    let falta = numero(&aqui, "/aqui/playa.mp4");
    let suyo = aqui.elemento(falta).expect("lee").expect("está");
    assert!(suyo.falta && suyo.favorito, "se ve aunque falte");

    let mut avisos = aqui.aparecidos();
    // En otra carpeta, y con la fecha de haberse copiado hoy.
    mirar(
        &aqui,
        "/nuevo",
        &[
            en_disco("/nuevo/playa.mp4", 20, 900),
            en_disco("/nuevo/libro.epub", 10, 901),
            en_disco("/nuevo/otra cosa.mp4", 20, 902),
        ],
    );
    let playa = aqui
        .elemento(numero(&aqui, "/nuevo/playa.mp4"))
        .expect("lee")
        .expect("está");
    assert_eq!(playa.id, falta, "es el mismo");
    assert!(playa.favorito && !playa.falta && playa.privado);
    let otra = numero(&aqui, "/nuevo/otra cosa.mp4");
    assert!(!aqui.elemento(otra).expect("lee").expect("está").privado);
    let libro = numero(&aqui, "/nuevo/libro.epub");
    assert_eq!(
        aqui.colecciones().expect("lee")[0].elementos,
        [falta, libro]
    );
    let suyo = aqui.elemento(libro).expect("lee").expect("está");
    assert_eq!(suyo.adulto, Some(false), "lo que dijo la persona");
    assert_eq!(aqui.elementos().expect("lee").len(), 3, "sin repetir");

    assert_eq!(aqui.lecturas().expect("lee")["epub:10:901"].parte, 3);
    let nota = aqui.apuntes("epub:10:901").expect("lee");
    assert_eq!(nota.as_deref(), Some("nota"));
    let clave = "descarga:suyo:/nuevo/playa.mp4#playa.mp4";
    assert!(aqui.vistos().expect("lee")[clave].visto);
    let mirada = &aqui.miradas().expect("lee")[0];
    assert_eq!(mirada.obra, "descarga:suyo:/nuevo/playa.mp4");
    assert_eq!(mirada.ruta, "/nuevo/playa.mp4");

    let dichos = avisos.try_recv().expect("avisa");
    assert_eq!(dichos.len(), 2);
    let del_libro = dichos.iter().find(|x| x.a.ends_with("libro.epub"));
    let del_libro = del_libro.expect("el libro");
    assert_eq!(
        (del_libro.antes.as_str(), del_libro.ahora.as_str()),
        ("epub:10:5", "epub:10:901")
    );
    // Volver a mirar no cambia nada, y nada queda esperando.
    let queda = aqui.lo_suyo().expect("lo suyo");
    mirar(
        &aqui,
        "/nuevo",
        &[
            en_disco("/nuevo/playa.mp4", 20, 900),
            en_disco("/nuevo/libro.epub", 10, 901),
            en_disco("/nuevo/otra cosa.mp4", 20, 902),
        ],
    );
    assert_eq!(aqui.lo_suyo().expect("lo suyo"), queda);
    assert!(!se_espera_algo(&aqui.db()).expect("lee"));
}

#[test]
fn encima_de_lo_de_aqui_no_quita_nada() {
    let aqui = Store::en_memoria().expect("base");
    // El mismo libro ya está, en otra carpeta y más adelante.
    mirar(
        &aqui,
        "/mio",
        &[
            en_disco("/mio/libro.epub", 10, 5),
            en_disco("/mio/mio.mp4", 40, 1),
        ],
    );
    let (libro, mio) = (
        numero(&aqui, "/mio/libro.epub"),
        numero(&aqui, "/mio/mio.mp4"),
    );
    let suya = Coleccion {
        id: aqui.crear_coleccion("Verano").expect("colección"),
        nombre: "Verano".into(),
        elementos: vec![mio],
        regla: None,
    };
    aqui.guardar_coleccion(&suya).expect("colección");
    let marca = Marca {
        parte: 7,
        de: 9,
        donde: "7:0".into(),
    };
    aqui.guardar_lectura("epub:10:5", &marca, 40)
        .expect("lectura");
    aqui.guardar_apuntes("epub:10:5", Some("la mía"), 40)
        .expect("apuntes");
    aqui.guardar_obras(&[super::super::Apuntada {
        clave: "serie:silo".into(),
        titulo: Some("Wool".into()),
        ..super::super::Apuntada::default()
    }])
    .expect("obra");
    let lista = Lista {
        nombre: "Coche".into(),
        rutas: vec!["/mio/b.flac".into(), "/aqui/m/a.flac".into()],
        ..Lista::default()
    };
    aqui.guardar_lista(&lista).expect("lista");

    for _ in 0..2 {
        aqui.sumar_lo_suyo(&mudado(&alli()), &como(), 500)
            .expect("sumar");
        let grupos = aqui.colecciones().expect("lee");
        assert_eq!(grupos.len(), 1, "la que se llama igual es la misma");
        let playa = numero(&aqui, "/aqui/playa.mp4");
        assert_eq!(grupos[0].elementos, [mio, playa, libro]);
        assert_eq!(aqui.lecturas().expect("lee")["epub:10:5"].parte, 7);
        let notas = aqui.apuntes("epub:10:5").expect("lee");
        assert_eq!(notas.as_deref(), Some("la mía+nota"));
        let obras = aqui.obras().expect("lee");
        assert_eq!(
            (obras[0].titulo.as_deref(), obras[0].estrellas),
            (Some("Wool"), Some(5))
        );
        let listas = aqui.listas().expect("lee");
        assert_eq!(
            listas[0].rutas,
            ["/mio/b.flac", "/aqui/m/a.flac", "/aqui/m/a.flac"].map(PathBuf::from)
        );
    }
}

#[test]
fn una_cancion_que_llega_despues_trae_lo_oido_y_sigue_en_su_lista() {
    let aqui = Store::en_memoria().expect("base");
    aqui.sumar_lo_suyo(&mudado(&alli()), &como(), 500)
        .expect("sumar");
    assert!(aqui.canciones().expect("lee").is_empty(), "aún no está");
    let llega = Pieza {
        id: 33,
        ruta: "/nuevo/a.flac".into(),
        tamano: 100,
        modificado: 999,
        descarga: None,
    };
    aqui.poner_canciones(std::slice::from_ref(&llega), 600)
        .expect("canción");
    let hay = aqui.canciones().expect("lee");
    assert_eq!((hay.len(), &hay[0].pieza), (1, &llega));
    assert_eq!(hay[0].oida.veces, 4);
    let listas = aqui.listas().expect("lee");
    assert_eq!(listas[0].rutas, [llega.ruta.clone(), llega.ruta]);
}

/// Un archivo de fuera no apunta nada a una ruta relativa ni sube de carpeta.
#[test]
fn una_ruta_rara_no_entra() {
    let aqui = Store::en_memoria().expect("base");
    let raro = |ruta: &str| Archivo {
        ruta: ruta.into(),
        tamano: 1,
        favorito: Some(1),
        ..Archivo::default()
    };
    let suyo = LoSuyo {
        archivos: ["x.mp4", "/a/../b.mp4", "/"].map(raro).into(),
        ..LoSuyo::default()
    };
    let sumado = aqui.sumar_lo_suyo(&suyo, &como(), 1).expect("sumar");
    assert_eq!(sumado, Sumado::default());
    assert!(aqui.elementos().expect("lee").is_empty());
}

/// Cada tabla que viaja, fila a fila: con qué se reconoce y lo que dice. Sin números propios de cada base.
const VOLCADO: &[(&str, &str)] = &[
    (
        "obras",
        "SELECT clave, json_array(va_con, titulo, anio, autor, saga, numero, elegida, estrellas) FROM obras",
    ),
    (
        "vistos",
        "SELECT clave, json_array(visto, cuando, titulo, ruta, adulto) FROM vistos",
    ),
    (
        "miradas",
        "SELECT obra, json_array(ruta, titulo, segundo, cuando, oculta) FROM miradas",
    ),
    ("como_se_ve", "SELECT obra, ajustes FROM como_se_ve"),
    (
        "lecturas",
        "SELECT clave, json_array(parte, de, donde, cuando) FROM lecturas",
    ),
    ("apuntes", "SELECT clave, datos FROM apuntes"),
    ("de_adultos", "SELECT clave, deducida FROM de_adultos"),
    ("privadas", "SELECT clave, dudosa FROM privadas"),
    (
        "favoritos",
        "SELECT e.ruta, f.cuando FROM favoritos f JOIN elementos e ON e.id = f.elemento",
    ),
    ("colecciones", "SELECT nombre, regla FROM colecciones"),
    (
        "en_coleccion",
        "SELECT c.nombre || '|' || e.ruta, 1 FROM en_coleccion x
         JOIN colecciones c ON c.id = x.coleccion JOIN elementos e ON e.id = x.elemento",
    ),
    ("musica", "SELECT CAST(ruta AS TEXT), propio FROM musica"),
    (
        "musica_oida",
        "SELECT CAST(ruta AS TEXT), json_array(veces, ultima, segundo, velocidad, libro) FROM musica_oida",
    ),
    ("musica_lista", "SELECT nombre, reglas FROM musica_lista"),
    (
        "musica_en_lista",
        "SELECT l.nombre || '|' || CAST(x.ruta AS TEXT), count(*) FROM musica_en_lista x
         JOIN musica_lista l ON l.id = x.lista GROUP BY 1",
    ),
];

type Volcado = BTreeMap<&'static str, BTreeMap<String, String>>;

fn volcado(s: &Store) -> Volcado {
    let db = s.db();
    let filas = |consulta: &str| {
        db.prepare(consulta)
            .expect("consulta")
            .query_map([], |f| {
                let dice: rusqlite::types::Value = f.get(1)?;
                Ok((f.get(0)?, format!("{dice:?}")))
            })
            .expect("lee")
            .collect::<rusqlite::Result<_>>()
            .expect("filas")
    };
    VOLCADO.iter().map(|(t, q)| (*t, filas(q))).collect()
}

/// De `desde` a `hasta`: un libro, una película y una canción de cada número, con algo apuntado en todas las tablas.
fn llenar(s: &Store, quien: &str, desde: u32, hasta: u32, cuando: i64) {
    let n = format!(
        "WITH RECURSIVE n(i) AS (SELECT {desde} UNION ALL SELECT i + 1 FROM n WHERE i + 1 < {hasta})"
    );
    let todas = format!(
        "BEGIN;
         {n} INSERT INTO elementos (id, ruta, tamano, modificado, anadido, inodo, en_carpeta)
             SELECT i + 1, '/m/libro ' || i || '.epub', 1000 + i, 5, 1, i + 1, 1 FROM n;
         {n} INSERT INTO favoritos SELECT i + 1, {cuando} FROM n WHERE i % 5 = 0;
         INSERT INTO colecciones (id, nombre, puesto) VALUES (1, 'De los dos', 1), (2, 'De {quien}', 2);
         {n} INSERT INTO en_coleccion SELECT 1 + i % 2, i + 1, i FROM n WHERE i % 3 = 0;
         {n} INSERT INTO obras (clave, titulo, estrellas, ficha)
             SELECT 'cine:obra ' || i, 'De {quien} ' || i, 1 + i % 5, '{{}}' FROM n;
         {n} INSERT INTO vistos SELECT 'cine:obra ' || i, 1, {cuando}, 'Obra', '/m/' || i, NULL, 0 FROM n;
         {n} INSERT INTO miradas (obra, indice, ruta, titulo, segundo, de_audio, adulta, cuando)
             SELECT 'descarga:suyo:/m/libro ' || i || '.epub', 0, '/m/libro ' || i || '.epub', 'Obra', 60, 0, 0,
                 {cuando} FROM n;
         {n} INSERT INTO como_se_ve SELECT 'cine:obra ' || i, '{{\"de\":\"{quien}\"}}' FROM n;
         {n} INSERT INTO lecturas SELECT 'epub:' || (1000 + i) || ':5', 3, 9, '3:0', {cuando} FROM n;
         {n} INSERT INTO apuntes SELECT 'epub:' || (1000 + i) || ':5', 'nota de {quien} ' || i, {cuando}
             FROM n WHERE i % 5 = 0;
         {n} INSERT INTO privadas SELECT printf('%040x', i), 0 FROM n;
         {n} INSERT INTO musica (ruta, id, tamano, modificado, anadida)
             SELECT CAST('/m/a' || i || '.flac' AS BLOB), i + 1, 5000 + i, 5, 1 FROM n;
         {n} INSERT INTO musica_oida SELECT CAST('/m/a' || i || '.flac' AS BLOB), 2, {cuando}, 0, 1.5, 0 FROM n;
         INSERT INTO musica_lista (id, nombre) VALUES (1, 'De los dos');
         {n} INSERT INTO musica_en_lista SELECT 1, i, CAST('/m/a' || i || '.flac' AS BLOB) FROM n WHERE i % 2 = 0;
         COMMIT;"
    );
    s.db().execute_batch(&todas).expect("llenar");
}

/// Lo más que ha llegado a ocupar este proceso, en MB.
fn memoria() -> i64 {
    // SAFETY: `rusage` solo lleva números, y se le pasa una entera.
    let uso = unsafe {
        let mut uso: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &raw mut uso);
        uso
    };
    uso.ru_maxrss >> 20
}

fn midiendo<T>(que: &str, hacer: impl FnOnce() -> T) -> T {
    let desde = std::time::Instant::now();
    let fin = hacer();
    let tarda = desde.elapsed();
    eprintln!("copia grande · {que}: {tarda:.2?}, {} MB", memoria());
    // Sin optimizar y con el Mac ocupado. Si algo mira todo por cada cosa, pasa de sobra.
    assert!(tarda.as_secs() < 30, "{que} tarda {tarda:?}");
    fin
}

struct EnCarpeta(PathBuf);

impl EnCarpeta {
    fn nueva(nombre: &str) -> Self {
        let c = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).expect("carpeta");
        Self(c)
    }

    fn base(&self, nombre: &str) -> Store {
        Store::abrir(&self.0.join(nombre)).expect("base")
    }
}

impl Drop for EnCarpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Diez mil obras y dos mil notas, a un Mac vacío y a otro con cosas suyas, dos veces, tabla a tabla.
#[test]
fn a_lo_grande_no_se_pierde_una_fila() {
    let c = EnCarpeta::nueva("copia-grande");
    let alli = c.base("alli.db");
    llenar(&alli, "alli", 0, 10_000, 100);
    let suyo = midiendo("sacarlo", || alli.lo_suyo().expect("lo suyo"));
    let escrito = midiendo("escribirlo", || serde_json::to_vec(&suyo).expect("json"));
    eprintln!("copia grande · ocupa {} MB", escrito.len() >> 20);
    let suyo: LoSuyo = midiendo("leerlo", || serde_json::from_slice(&escrito).expect("json"));
    let de_alli = volcado(&alli);
    assert_eq!(de_alli["obras"].len(), 10_000);
    assert_eq!(de_alli["apuntes"].len(), 2_000);

    let vacio = c.base("vacio.db");
    for vez in ["a uno vacío", "otra vez"] {
        let suma = midiendo(vez, || {
            vacio.sumar_lo_suyo(&suyo, &como(), 200).expect("sumar")
        });
        let hay = volcado(&vacio);
        for (tabla, filas) in &de_alli {
            assert_eq!(&hay[tabla], filas, "{tabla}, {vez}");
        }
        assert_eq!(suma.obras, if vez == "otra vez" { 0 } else { 10_000 });
    }

    // Mil son los mismos en los dos.
    let mio = c.base("mio.db");
    llenar(&mio, "aqui", 9_000, 12_000, 150);
    let antes = volcado(&mio);
    let mut despues = Volcado::new();
    for vez in ["a uno con cosas", "y otra vez"] {
        midiendo(vez, || {
            mio.sumar_lo_suyo(&suyo, &como(), 200).expect("sumar")
        });
        let hay = volcado(&mio);
        for (tabla, filas) in &antes {
            for (clave, dice) in filas {
                let ahora = hay[tabla].get(clave);
                let igual = match *tabla {
                    // Lo de los dos, junto: lo de aquí delante.
                    "apuntes" => ahora.is_some_and(|a| a.starts_with(dice.trim_end_matches("\")"))),
                    _ => ahora == Some(dice),
                };
                assert!(
                    igual,
                    "{tabla}, {vez}: {clave} decía {dice} y dice {ahora:?}"
                );
            }
        }
        for (tabla, filas) in &de_alli {
            let mios = &antes[tabla];
            for (clave, dice) in filas.iter().filter(|(k, _)| !mios.contains_key(*k)) {
                assert_eq!(hay[tabla].get(clave), Some(dice), "{tabla}, {vez}: {clave}");
            }
            let de_mas = hay[tabla]
                .keys()
                .find(|k| !filas.contains_key(*k) && !mios.contains_key(*k));
            assert_eq!(de_mas, None, "{tabla}, {vez}: de nadie");
        }
        if vez == "y otra vez" {
            assert_eq!(hay, despues, "la segunda no cambia nada");
        }
        despues = hay;
    }

    // Y llegan todos los archivos de golpe, a otra carpeta y con otra fecha.
    let llegan: Vec<EnDisco> = (0..10_000_u64)
        .map(|i| EnDisco {
            ruta: format!("/nuevo/libro {i}.epub").into(),
            tamano: 1_000 + i,
            modificado: 9,
            inodo: 50_000 + i,
            ..EnDisco::default()
        })
        .collect();
    midiendo("que aparezcan todos", || mirar(&vacio, "/nuevo", &llegan));
    let hay = volcado(&vacio);
    assert_eq!(hay["favoritos"].len(), de_alli["favoritos"].len());
    assert!(hay["favoritos"].keys().all(|r| r.starts_with("/nuevo/")));
    assert!(hay["en_coleccion"].keys().all(|r| r.contains("|/nuevo/")));
    assert!(hay["apuntes"].keys().all(|c| c.ends_with(":9")));
    assert!(hay["lecturas"].keys().all(|c| c.ends_with(":9")));
    let miradas = &hay["miradas"];
    assert!(miradas.len() == 10_000 && miradas.keys().all(|c| c.contains(":/nuevo/")));
    midiendo("volver a mirarlos", || mirar(&vacio, "/nuevo", &llegan));
}

/// Si se llena el disco o algo no se deja escribir a mitad, la base queda como estaba, y después entra entera.
#[test]
fn un_corte_a_mitad_no_deja_media_copia() {
    let c = EnCarpeta::nueva("copia-cortada");
    let alli = c.base("alli.db");
    llenar(&alli, "alli", 0, 2_000, 100);
    let suyo = alli.lo_suyo().expect("lo suyo");
    let aqui = c.base("aqui.db");
    llenar(&aqui, "aqui", 1_900, 2_100, 150);
    let antes = volcado(&aqui);
    let esperan = |s: &Store| se_espera_algo(&s.db()).expect("lee");

    // Lo último que se escribe: todo lo demás ya estaba puesto.
    aqui.sin_dejar("INSERT ON musica_en_lista");
    aqui.sumar_lo_suyo(&suyo, &como(), 200)
        .expect_err("no se deja");
    assert!(volcado(&aqui) == antes && !esperan(&aqui));
    aqui.dejar();

    // Sin sitio: la base puede crecer veinte páginas, y hacen falta cientos.
    let paginas = |orden: &str| -> i64 {
        let db = aqui.db();
        db.query_row(orden, [], |f| f.get(0)).expect("páginas")
    };
    let hay = paginas("PRAGMA page_count");
    paginas(&format!("PRAGMA max_page_count = {}", hay + 20));
    let lleno = aqui
        .sumar_lo_suyo(&suyo, &como(), 200)
        .expect_err("no cabe");
    assert!(lleno.to_string().contains("full"), "{lleno}");
    assert!(volcado(&aqui) == antes && !esperan(&aqui));

    paginas("PRAGMA max_page_count = 1073741823");
    aqui.sumar_lo_suyo(&suyo, &como(), 200).expect("ahora sí");
    assert_eq!(volcado(&aqui)["obras"].len(), 2_100);
}

/// Corregir la ficha de un libro o escribir en un PDF con otra app cambia el archivo, y con él la clave: al volver a
/// abrirlo empezaba por el principio, y el PDF, sin sus marcas.
#[test]
fn un_archivo_cambiado_en_su_sitio_no_pierde_por_donde_se_iba() {
    let s = Store::en_memoria().expect("base");
    let (libro, plano) = ("/aqui/libro.epub", "/aqui/plano.pdf");
    let igual = en_disco("/aqui/tebeo.cbz", 30, 7);
    let antes = [
        en_disco(libro, 10, 5),
        en_disco(plano, 20, 6),
        igual.clone(),
    ];
    mirar(&s, "/aqui", &antes);
    for (parte, clave) in [(1, "epub:10:5"), (2, "pdf:20:6"), (3, "cbz:30:7")] {
        let marca = Marca {
            parte,
            de: 9,
            donde: String::new(),
        };
        s.guardar_lectura(clave, &marca, 50).expect("lectura");
    }
    for (clave, datos) in [
        ("epub:10:5", r#"{"subrayados":[]}"#),
        ("pdf:20:6", r#"{"marcas":[],"noche":true}"#),
    ] {
        s.guardar_apuntes(clave, Some(datos), 60).expect("apuntes");
    }
    let mut avisos = s.aparecidos();
    // Uno lo ve la Biblioteca; el otro se abre antes de que mire.
    mirar(
        &s,
        "/aqui",
        &[en_disco(libro, 11, 80), antes[1].clone(), igual],
    );
    assert_eq!(avisos.try_recv().expect("avisa")[0].ahora, "epub:11:80");
    let abierto = s.se_abre(Path::new(plano), 25, 90).expect("abre");
    assert_eq!(abierto.expect("ha cambiado").antes, "pdf:20:6");
    assert_eq!(s.se_abre(Path::new(plano), 25, 90).expect("otra vez"), None);

    let sitios = s.lecturas().expect("lee");
    let parte = |clave: &str| sitios.get(clave).map(|m| m.parte);
    assert_eq!(
        ["epub:11:80", "pdf:25:90", "cbz:30:7"].map(parte),
        [Some(1), Some(2), Some(3)]
    );
    assert_eq!(sitios.len(), 3);
    let del_pdf = s.apuntes("pdf:25:90").expect("lee").expect("van con él");
    assert!(del_pdf.contains(r#""noche":true"#) && del_pdf.contains(r#""mudado":true"#));
    // Los de un libro se ponen por su texto al abrirlo, y se buscan donde estaban.
    assert_eq!(s.apuntes("epub:11:80").expect("lee"), None);
    assert!(s.apuntes("epub:10:5").expect("lee").is_some());
}
