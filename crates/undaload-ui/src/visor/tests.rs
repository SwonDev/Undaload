use std::time::{Duration, Instant};

use rune::{Env, Mods, Runtime};
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use super::*;
use crate::state::{Pantalla, Verificacion};

const ID: &str = "aa";

/// Un archivo de cada especie, con alguno que engaña.
const NOMBRES: [(&str, Especie); 34] = [
    ("Metropolis.1927.mkv", Especie::Video),
    ("Tema.FLAC", Especie::Musica),
    ("Número 1.cbz", Especie::Comic),
    ("Número 1.CBR", Especie::Comic),
    ("Quijote.epub", Especie::Libro),
    ("Quijote.fb2", Especie::Libro),
    ("Faro.JPG", Especie::Imagen),
    ("Faro.heic", Especie::Imagen),
    ("Informe.pdf", Especie::Documento),
    ("léeme.txt", Especie::Documento),
    ("Tesis.djvu", Especie::Libro),
    ("fotos.zip", Especie::Comprimido),
    ("copia.tar.zst", Especie::Comprimido),
    // Partido en trozos: se abren juntos.
    ("copia.part01.rar", Especie::Comprimido),
    ("copia.7z.002", Especie::Comprimido),
    ("Blender.dmg", Especie::Programa),
    ("Ubuntu.iso", Especie::Programa),
    ("película.mkv.command", Especie::Programa),
    ("foto.jpg.app", Especie::Programa),
    ("hoja.xlsm", Especie::Documento),
    ("modelo.gguf", Especie::Modelo),
    ("sin extensión", Especie::Otro),
    ("raro.xyz", Especie::Otro),
    ("", Especie::Otro),
    ("subtítulos.srt", Especie::Documento),
    ("mareas.csv", Especie::Documento),
    ("mareas.xlsx", Especie::Documento),
    ("faros.json", Especie::Documento),
    ("nota.md", Especie::Documento),
    ("Cargo.toml", Especie::Documento),
    ("faros.torrent", Especie::Documento),
    ("Georgia.ttf", Especie::Documento),
    ("nana.mid", Especie::Documento),
    ("pesos.safetensors", Especie::Modelo),
];

#[test]
fn cada_archivo_es_de_su_especie_aunque_quiera_parecer_otra() {
    for (nombre, especie) in NOMBRES {
        assert_eq!(Especie::de(Path::new(nombre)), especie, "{nombre}");
    }
}

#[test]
fn en_una_carpeta_manda_lo_que_mas_ocupa() {
    let de = |hay: &[(&str, u64)]| Especie::que_manda(hay.iter().map(|(r, n)| (Path::new(*r), *n)));
    // Las fotos suman más que el texto, aunque ninguna lo pase.
    let album = [("1.jpg", 60), ("2.jpg", 60), ("notas.pdf", 100)];
    assert_eq!(de(&album), Especie::Imagen);
    assert_eq!(de(&[("a.mkv", 900), ("cartel.jpg", 3)]), Especie::Video);
    assert_eq!(de(&[("vacío.epub", 0)]), Especie::Libro);
    assert_eq!(de(&[]), Especie::Carpeta);
}

/// Cada visor es de una especie, y ninguna tiene dos. Un vídeo es siempre del reproductor.
#[test]
fn no_hay_dos_visores_para_lo_mismo() {
    for (i, (especie, _)) in PROPIOS.iter().enumerate() {
        assert!(
            PROPIOS[..i].iter().all(|(e, _)| e != especie),
            "{especie:?}"
        );
        assert!(!matches!(
            especie,
            Especie::Video | Especie::Musica | Especie::Carpeta
        ));
    }
}

fn analisis() -> Vec<Option<Verificacion>> {
    let hecha = |r: Resumen| Some(Verificacion::Hecha(r));
    let uno = |que: &str| vec![que.to_owned()];
    vec![
        None,
        Some(Verificacion::Analizando),
        Some(Verificacion::Fallo("sin antivirus".into())),
        hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        }),
        hecha(Resumen {
            dudosos: uno("raro.bin"),
            ..Resumen::default()
        }),
        hecha(Resumen {
            aislados: uno("trampa.exe"),
            ..Resumen::default()
        }),
    ]
}

/// Especie por análisis, por estado y por origen: siempre hay algo que se puede hacer o un porqué, lo que
/// no está limpio no se abre, y de lo que puede ejecutar código se enseña qué es, sin ofrecer abrirlo.
#[test]
fn ninguna_combinacion_se_queda_sin_salida() {
    use EstadoDescarga::{Completada, Descargando, Error, Pausada};
    let mut cuantas = 0;
    for (nombre, especie) in NOMBRES.into_iter().filter(|(n, _)| !n.is_empty()) {
        let ruta = Path::new("/tmp/undaload-visor").join(nombre);
        let s = State::default();
        let suya = como_se_abre(&s, Cosa::Suya(&ruta));
        assert_eq!((suya.especie, &suya.no), (especie, &None), "{nombre}");
        for motor in [EngineKind::Rqbit, EngineKind::Directa, EngineKind::Amule] {
            for (estado, progreso) in [
                (Completada, 100.0),
                (Pausada, 100.0),
                (Descargando, 40.0),
                (Error, 40.0),
            ] {
                for v in analisis() {
                    let s = con_descarga(&ruta, motor, estado, progreso, v.clone());
                    let f = &s.filas()[0];
                    let como = como_se_abre(&s, Cosa::DeDescarga(f, &ruta));
                    let caso =
                        || format!("{nombre} {motor:?} {estado:?} {progreso} {v:?}: {como:?}");
                    assert_eq!(como.especie, especie, "{}", caso());
                    assert!(!como.verbo.is_empty(), "{}", caso());
                    assert_eq!(
                        como.no.is_none(),
                        match como.con {
                            Con::Reproductor(_) => descarga::se_puede_ver(&s, f),
                            _ => f.terminada() && descarga::acceso(&s, f) == Acceso::Libre,
                        },
                        "{}",
                        caso()
                    );
                    assert!(como.no.as_ref().is_none_or(|n| !n.is_empty()), "{}", caso());
                    if reproduccion::con_malware(&s, ID) {
                        assert!(como.no.is_some(), "{}", caso());
                    }
                    if especie == Especie::Programa {
                        // Una app es una carpeta: no hay archivo que leer.
                        let toca = if undaload_sistema::es_app(Path::new(&nombre)) {
                            (Con::Finder, "Mostrar en el Finder")
                        } else {
                            (Con::Visor, "Ver qué lleva")
                        };
                        assert_eq!((como.con, como.verbo), toca, "{}", caso());
                    }
                    // Su menú ofrece exactamente lo mismo.
                    let opciones = descarga::opciones(&s, f);
                    let entera = como_se_abre(&s, Cosa::Descarga(f));
                    if entera.no.is_none() && entera.con != Con::App {
                        let que = entera.con.que();
                        assert!(descarga::ofrece(&opciones, que).is_some(), "{}", caso());
                    }
                    cuantas += 1;
                }
            }
        }
    }
    assert!(cuantas > 1_600, "{cuantas}");
}

fn con_descarga(
    ruta: &Path,
    motor: EngineKind,
    estado: EstadoDescarga,
    progreso: f64,
    analisis: Option<Verificacion>,
) -> State {
    State {
        transferencias: vec![Transferencia {
            infohash: ID.into(),
            nombre: ruta.file_name().unwrap().to_string_lossy().into_owned(),
            progreso,
            estado,
            tamano: Some(10),
            motor,
            velocidad: None,
            restante: None,
            ruta: Some(ruta.to_owned()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }],
        verificaciones: analisis.map(|v| (ID.to_owned(), v)).into_iter().collect(),
        ..State::default()
    }
}

struct Banco {
    rt: Runtime<State>,
    base: PathBuf,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Banco {
    /// La pantalla de Descargas con un comprimido de verdad, terminado y limpio.
    fn nuevo(que: &str, nombre: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-visor-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("origen/fotos")).unwrap();
        for (ruta, texto) in [
            ("fotos/10 fin.jpg", "diez"),
            ("fotos/2 dos.jpg", "dos"),
            ("instalar.command", "echo"),
        ] {
            std::fs::write(base.join("origen").join(ruta), texto).unwrap();
        }
        let fin = std::process::Command::new("tar")
            .args(["-a", "-c", "-f"])
            .arg(base.join("hecho.zip"))
            .args(["fotos", "instalar.command"])
            .current_dir(base.join("origen"))
            .status()
            .unwrap();
        assert!(fin.success());
        std::fs::rename(base.join("hecho.zip"), base.join(nombre)).unwrap();
        let descarga = Descarga {
            infohash: ID.into(),
            nombre: nombre.into(),
            motor: EngineKind::Directa,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(4),
            ruta: Some(base.join(nombre).display().to_string()),
        };
        let app = crate::app_aislada();
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(move |s, _| {
            s.foco = None;
            s.pantalla = Pantalla::Descargas;
            s.registro = vec![descarga];
            let limpio = Verificacion::Hecha(Resumen::default());
            s.verificaciones.insert(ID.into(), limpio);
        });
        for _ in 0..3 {
            rt.frame(0.1);
        }
        Self { rt, base }
    }

    fn hasta<T>(&mut self, que: impl Fn(&mut Runtime<State>) -> Option<T>) -> T {
        let limite = Instant::now() + Duration::from_secs(4);
        loop {
            self.rt.update(|_, tx| tx.request_poll());
            self.rt.frame(0.02);
            if let Some(t) = que(&mut self.rt) {
                return t;
            }
            assert!(
                Instant::now() < limite,
                "no llega: {:?} {:?}",
                self.rt.state.aviso,
                self.rt.state.visor
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn tecla(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.rt.frame(0.02);
    }

    /// Lo que se lee de lo que trae, por orden.
    fn dentro(&mut self) -> Vec<String> {
        self.hasta(|rt| {
            let hay: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| e.path.contains("dentro-visor"))
                .filter_map(|e| {
                    e.label
                        .clone()
                        .filter(|l| l.starts_with("Mirar ") || l.contains("no se puede"))
                })
                .collect();
            (!hay.is_empty()).then_some(hay)
        })
    }
}

/// De punta a punta: el botón de la fila abre el visor, se mira algo de dentro sin descomprimir nada, lo que
/// puede ejecutar código no sale, y Escape vuelve a donde se estaba.
#[test]
fn un_comprimido_se_mira_por_dentro_y_escape_vuelve() {
    for nombre in ["fotos.zip", "Número 1.tar.gz"] {
        let mut b = Banco::nuevo(&format!("dentro-{}", nombre.len()), nombre);
        b.rt.update(|s, tx| crate::entregar::hacer(s, ID, Que::Ver, tx));
        let hay = b.dentro();
        assert_eq!(hay.len(), 3, "{nombre}: {hay:?}");
        assert!(hay[0].starts_with("Mirar 2 dos.jpg "), "{hay:?}");
        assert!(hay[1].starts_with("Mirar 10 fin.jpg "), "{hay:?}");
        assert!(
            hay[2].starts_with("instalar.command ")
                && hay[2].ends_with(", no se puede mirar desde aquí"),
            "{hay:?}"
        );
        b.tecla(Key::Down);
        b.tecla(Key::Enter);
        // Se abre encima con su visor, y Escape deja ver otra vez el comprimido, tal como estaba.
        let mirado = b.hasta(|rt| {
            let a = rt.state.visor.abierto.as_ref()?;
            (a.pase.especie == Especie::Imagen).then(|| a.pase.ruta().to_owned())
        });
        assert_eq!(std::fs::read_to_string(&mirado).unwrap(), "diez");
        b.tecla(Key::Escape);
        let debajo = b.rt.state.visor.abierto.as_ref().map(|a| a.pase.especie);
        assert_eq!(debajo, Some(Especie::Comprimido));
        let trabajo = mirado.parent().unwrap().parent().unwrap().to_owned();

        b.tecla(Key::Down);
        b.tecla(Key::Enter);
        assert!(b.rt.state.aviso.is_some(), "dice por qué no");
        assert!(b.rt.take_quick_look_requests().is_empty());

        b.tecla(Key::Escape);
        assert!(b.rt.state.visor.abierto.is_none());
        assert_eq!(b.rt.state.pantalla, Pantalla::Descargas);
        assert!(!trabajo.exists(), "las copias se van con el visor");
        let quedan = std::fs::read_dir(&b.base).unwrap().count();
        assert_eq!(quedan, 2, "junto al original no queda nada nuevo");
    }
}

#[test]
fn si_el_archivo_ya_no_esta_o_resulta_malo_no_se_queda_abierto() {
    let mut b = Banco::nuevo("falta", "fotos.zip");
    std::fs::remove_file(b.base.join("fotos.zip")).unwrap();
    b.rt.update(|s, tx| crate::entregar::hacer(s, ID, Que::Ver, tx));
    b.hasta(|rt| rt.state.aviso.is_some().then_some(()));
    assert!(b.rt.state.visor.abierto.is_none());

    let mut b = Banco::nuevo("malo", "fotos.zip");
    b.rt.update(|s, tx| crate::entregar::hacer(s, ID, Que::Ver, tx));
    b.dentro();
    b.rt.update(|s, _| reproduccion::soltar(s, ID));
    assert!(b.rt.state.visor.abierto.is_none());
}

/// Lo de la persona va por los mismos sitios: un vídeo, al reproductor; una foto, a lo que haya.
#[test]
fn lo_de_la_persona_se_abre_por_el_mismo_sitio() {
    let mut b = Banco::nuevo("suyo", "fotos.zip");
    let video = b.base.join("Mío.mp4");
    std::fs::write(&video, "no es un vídeo").unwrap();
    let foto = b.base.join("origen/fotos/2 dos.jpg");
    // Con un texto dentro se abriría como texto.
    std::fs::write(&foto, b"\xff\xd8\xff\xe0").unwrap();
    b.rt.update({
        let foto = foto.clone();
        move |s, tx| abrir(s, Cosa::Suya(&foto), tx)
    });
    let pase = b.hasta(|rt| rt.state.visor.abierto.as_ref().map(|a| a.pase.clone()));
    assert_eq!((pase.especie, pase.ruta()), (Especie::Imagen, &*foto));
    // Lo que no se conoce por su nombre se abre igual, y se mira qué lleva dentro.
    let raro = b.base.join("plano.step");
    std::fs::write(&raro, "solid").unwrap();
    b.rt.update({
        let raro = raro.clone();
        move |s, tx| abrir(s, Cosa::Suya(&raro), tx)
    });
    // Quién lo lee o quién lo enseña lo prueba `visores_lectura`, con el taller de verdad.
    let pase = b.hasta(|rt| {
        let a = rt.state.visor.abierto.as_ref()?;
        (a.pase.ruta() == raro).then(|| a.pase.clone())
    });
    assert_eq!(pase.especie, Especie::Otro);
    b.rt.update({
        let video = video.clone();
        move |s, tx| abrir(s, Cosa::Suya(&video), tx)
    });
    let viendo = b.hasta(|rt| {
        rt.state
            .viendo
            .as_ref()
            .map(|v| (v.id.clone(), v.ruta.clone()))
    });
    assert_eq!(
        viendo,
        (format!("{}{}", reproduccion::SUYO, video.display()), video)
    );
}

#[test]
fn se_abre_por_donde_se_iba_y_la_clave_aguanta_un_cambio_de_nombre() {
    let base = std::env::temp_dir().join(format!("undaload-hermanos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("dentro")).unwrap();
    for (n, nombre) in [
        "Serie 10.cbz",
        "Serie 2.cbz",
        "dentro/Serie 1.cbz",
        "nota.txt",
        ".oculto.cbz",
    ]
    .into_iter()
    .enumerate()
    {
        std::fs::write(base.join(nombre), "x".repeat(n + 1)).unwrap();
    }
    let raices = [base.clone()];
    let ver = |hondo, pedido: Option<&Path>, empezados: &HashMap<String, bool>| {
        let (hay, puesto, clave) = hermanos(&raices, hondo, Especie::Comic, pedido, empezados)?;
        let nombres: Vec<String> = hay
            .iter()
            .map(|r| r.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        Some((nombres, puesto, clave))
    };
    let nadie = HashMap::new();
    let (hay, puesto, _) = ver(0, None, &nadie).unwrap();
    assert_eq!(
        (hay, puesto),
        (vec!["Serie 2.cbz".into(), "Serie 10.cbz".into()], 0)
    );
    assert_eq!(ver(8, None, &nadie).unwrap().0.len(), 3);
    let diez = base.join("Serie 10.cbz");
    let (_, puesto, clave) = ver(0, Some(&diez), &nadie).unwrap();
    assert_eq!(puesto, 1);
    let otra = base.join("Otro nombre.cbz");
    std::fs::rename(&diez, &otra).unwrap();
    assert_eq!(super::clave(&otra, &otra.metadata().unwrap()), clave);
    let empezados = HashMap::from([(clave, true)]);
    let (hay, puesto, _) = ver(0, None, &empezados).unwrap();
    assert_eq!(hay[puesto], "Otro nombre.cbz", "el que se dejó a medias");
    assert!(ver(0, Some(&diez), &nadie).is_none(), "ya no está");
    std::fs::remove_dir_all(&base).unwrap();
}

/// Una descarga de fotos que se dejó a medias leyéndola como un cómic se vuelve a abrir así. Si se pide una foto
/// concreta, se ve esa.
#[test]
fn una_carpeta_a_medias_vuelve_a_ser_un_comic() {
    let mut s = State::default();
    let marca = Marca {
        parte: 2,
        de: 4,
        donde: "carpeta".into(),
    };
    s.visor.marcas.insert("jpg:1:1".into(), marca);
    for (elegido, paginas) in [(false, Some(2)), (true, None)] {
        s.visor.pedido = Some(Pedido {
            numero: 7,
            descarga: None,
            ruta: "/tmp/no-esta".into(),
        });
        let hallado = Hallado {
            numero: 7,
            descarga: None,
            especie: Especie::Imagen,
            hermanos: (0..4)
                .map(|i| format!("/tmp/no-esta/{i}.jpg").into())
                .collect(),
            puesto: 0,
            clave: "jpg:1:1".into(),
            elegido,
            esperado: None,
        };
        recibir_hallado(&mut s, 7, Some(hallado));
        let leido = abierto_como::<comic::Comic>(&mut s).map(|c| c.pagina);
        assert_eq!(leido, paginas);
    }
}

#[test]
fn las_tablas_de_teclas_estan_sanas() {
    use crate::teclas::tests::sana;
    sana(&documento::libro::TECLAS[..]);
    sana(&documento::papel::TECLAS[..]);
    sana(&comic::TECLAS[..]);
    sana(&TECLAS[..]);
    sana(&crate::musica::TECLAS[..]);
}
