//! Los visores de lo que se lee, de punta a punta: cada archivo se abre como lo abriría la persona, lo lee el
//! proceso encerrado de verdad y se comprueba lo que se ve. Los hostiles y los rotos dicen por qué no.
//!
//! Va sin el armazón de pruebas, porque el proceso que lee es este mismo programa. Con
//! `UNDALOAD_CAPTURAS=carpeta` guarda además lo que se ve, y con `UNDALOAD_ARCHIVOS` (rutas separadas por «:»)
//! abre también esos; con `UNDALOAD_DEDOS`, además los deja con una hoja a medio pasar y luego la pasa,
//! con `UNDALOAD_MODOS` recorre los de un cómic,
//! y con `UNDALOAD_OIR` dice lo que leería VoiceOver.

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::rune_a11y::Role;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{GesturePhase, Key, KeyEvent, Mods, WheelEvent};
use undaload_engines::libros;
use undaload_engines::taller::{Envase, Lanzador};
use undaload_engines::tinta::{self, Dado};
use undaload_ui::runtime::Entorno;
use undaload_ui::state::State;
use undaload_ui::visor::{self, Cosa};

type Ventana = HeadlessStepper<State>;

struct Sitio(PathBuf);

impl Drop for Sitio {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let base = Sitio(std::env::temp_dir().join(format!("undaload-visores-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&base.0);
    std::fs::create_dir_all(base.0.join("cosas")).expect("carpeta");
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let _dentro = asincrono.enter();
    // Con «archivos» al final, solo los que diga `UNDALOAD_ARCHIVOS`; con «muestras», solo las muestras.
    if std::env::args().any(|a| a == "archivos") {
        los_de_la_persona(&base.0);
        return;
    }
    if std::env::args().any(|a| a == "muestras") {
        todas_las_muestras_se_abren(&base.0);
        la_musica_escrita_suena(&base.0);
        ninguna_rota_deja_la_pantalla_vacia(&base.0);
        println!("test las muestras ... ok");
        return;
    }
    cada_cosa_con_su_visor(&base.0);
    println!("test cada_cosa_con_su_visor ... ok");
    lo_roto_y_lo_protegido_dicen_por_que(&base.0);
    println!("test lo_roto_y_lo_protegido_dicen_por_que ... ok");
    se_sigue_por_donde_se_iba(&base.0);
    println!("test se_sigue_por_donde_se_iba ... ok");
    una_enciclopedia_se_recorre(&base.0);
    println!("test una_enciclopedia_se_recorre ... ok");
    lo_apuntado_pasa_con_el_libro_a_otro_formato(&base.0, &asincrono);
    println!("test lo_apuntado_pasa_con_el_libro_a_otro_formato ... ok");
    un_libro_llega_al_lector_de_tinta(&base.0, &asincrono);
    println!("test un_libro_llega_al_lector_de_tinta ... ok");
    un_pdf_pasa_a_epub_si_trae_texto(&base.0, &asincrono);
    println!("test un_pdf_pasa_a_epub_si_trae_texto ... ok");
    un_texto_no_se_mueve_al_reabrirlo(&base.0);
    println!("test un_texto_no_se_mueve_al_reabrirlo ... ok");
    lo_leido_dentro_de_un_comprimido_se_recuerda(&base.0);
    println!("test lo_leido_dentro_de_un_comprimido_se_recuerda ... ok");
    lo_de_dentro_se_abre_encima(&base.0);
    println!("test lo_de_dentro_se_abre_encima ... ok");
    todas_las_muestras_se_abren(&base.0);
    println!("test todas_las_muestras_se_abren ... ok");
    la_musica_escrita_suena(&base.0);
    println!("test la_musica_escrita_suena ... ok");
    ninguna_rota_deja_la_pantalla_vacia(&base.0);
    println!("test ninguna_rota_deja_la_pantalla_vacia ... ok");
    manda_lo_de_dentro_y_de_lo_demas_se_dice_como_seguir(&base.0);
    println!("test manda_lo_de_dentro_y_de_lo_demas_se_dice_como_seguir ... ok");
    los_de_la_persona(&base.0);
}

fn arrancar(base: &Path) -> Ventana {
    let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let leer = |clave: &str| std::env::var(clave).ok();
    let ancho = leer("UNDALOAD_ANCHO")
        .and_then(|n| n.parse().ok())
        .unwrap_or(1120.0);
    let mut app = undaload_ui::app_aislada()
        .headless_stepper(HeadlessStepperConfig {
            size: Some((ancho, 740.0)),
            scale: 2.0,
            dark: leer("UNDALOAD_CLARO").is_none(),
            ..HeadlessStepperConfig::default()
        })
        .expect("app");
    app.update(move |s, _| {
        s.visor.marcas = entorno.motores().store().lecturas().expect("marcas");
        s.entorno = entorno;
        s.foco = None;
    });
    app
}

fn vuelta(app: &mut Ventana) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(8));
}

/// Todo lo que se lee en la ventana, como lo oiría VoiceOver.
fn dicho(app: &Ventana) -> String {
    app.runtime()
        .elements()
        .iter()
        .flat_map(|e| [e.label.clone(), e.text.clone()])
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
        // Los guiones que solo sirven para partir no se oyen.
        .replace('\u{ad}', "")
}

fn hasta(app: &mut Ventana, que: &str) {
    let limite = Instant::now() + Duration::from_secs(20);
    loop {
        vuelta(app);
        let hay = dicho(app);
        if hay.contains(que) {
            return;
        }
        assert!(
            Instant::now() < limite,
            "no llega «{que}»: {:?}\n{}",
            app.state().visor.abierto,
            hay.chars().take(3000).collect::<String>()
        );
    }
}

fn abrir(app: &mut Ventana, ruta: &Path) {
    let suya = ruta.to_owned();
    app.update(move |s, tx| visor::abrir(s, Cosa::Suya(&suya), tx));
}

fn cerrar(app: &mut Ventana) {
    app.update(|s, _| visor::cerrar(s));
    vuelta(app);
}

fn tecla(app: &mut Ventana, key: Key, cmd: bool) {
    app.runtime_mut().key(KeyEvent {
        key,
        mods: Mods {
            cmd,
            ..Mods::default()
        },
    });
    vuelta(app);
}

fn capturar(app: &mut Ventana, nombre: &str) {
    let Some(carpeta) = std::env::var_os("UNDALOAD_CAPTURAS").map(PathBuf::from) else {
        return;
    };
    // Que acaben de llegar las láminas y de asentarse los muelles.
    for _ in 0..45 {
        vuelta(app);
    }
    let foto = app.read_rgba_buffer().expect("foto");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join(format!("{nombre}.{}x{}.rgba", foto.width, foto.height));
    std::fs::write(ruta, &foto.bytes).expect("captura");
}

fn empaquetar(base: &Path, nombre: &str, que: &[(&str, &[u8])]) -> PathBuf {
    let origen = base.join("origen");
    let _ = std::fs::remove_dir_all(&origen);
    for (ruta, bytes) in que {
        let suya = origen.join(ruta);
        std::fs::create_dir_all(suya.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(suya, bytes).expect("archivo");
    }
    let hecho = base.join("hecho.zip");
    let fin = std::process::Command::new("tar")
        .args(["-a", "-c", "-f"])
        .arg(&hecho)
        .args(que.iter().map(|q| q.0))
        .current_dir(&origen)
        .status()
        .expect("tar");
    assert!(fin.success());
    let destino = base.join("cosas").join(nombre);
    std::fs::rename(hecho, &destino).expect("sitio");
    destino
}

const CONTENEDOR: &[u8] = br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="libro.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const PAQUETE: &str = r##"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>El faro</dc:title><dc:creator>Nadie</dc:creator><dc:language>es</dc:language></metadata><manifest><item id="n" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="a" href="uno.xhtml" media-type="application/xhtml+xml"/><item id="b" href="dos.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"##;
const INDICE: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="uno.xhtml">La subida</a></li><li><a href="dos.xhtml">La bajada</a></li></ol></nav></body></html>"#;

fn libro(base: &Path, nombre: &str, extra: &[(&str, &[u8])]) -> PathBuf {
    let parrafo = "<p>El farero subía cada tarde los ciento cuarenta y tres escalones, encendía la lámpara y se quedaba mirando cómo la marea iba borrando las huellas de la playa.</p>";
    let uno = format!(
        "<html><body><h1>La subida</h1>{}<script>malo()</script></body></html>",
        parrafo.repeat(60)
    );
    let dos = format!(
        "<html><body><h1>La bajada</h1>{}</body></html>",
        parrafo.repeat(30)
    );
    let mut que: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTENEDOR),
        ("libro.opf", PAQUETE.as_bytes()),
        ("nav.xhtml", INDICE.as_bytes()),
        ("uno.xhtml", uno.as_bytes()),
        ("dos.xhtml", dos.as_bytes()),
    ];
    que.extend(extra);
    empaquetar(base, nombre, &que)
}

fn gguf() -> Vec<u8> {
    let texto = |t: &str| [&(t.len() as u64).to_le_bytes()[..], t.as_bytes()].concat();
    let mut b = b"GGUF".to_vec();
    b.extend(3_u32.to_le_bytes());
    b.extend(0_u64.to_le_bytes());
    b.extend(2_u64.to_le_bytes());
    for (clave, valor) in [
        ("general.architecture", "llama"),
        ("general.name", "Farero 7B"),
    ] {
        b.extend(texto(clave));
        b.extend(8_u32.to_le_bytes());
        b.extend(texto(valor));
    }
    b
}

fn cada_cosa_con_su_visor(base: &Path) {
    let cosas = base.join("cosas");
    let poner = |nombre: &str, bytes: &[u8]| {
        let ruta = cosas.join(nombre);
        std::fs::write(&ruta, bytes).expect("archivo");
        ruta
    };
    let papel =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras/papel.pdf");
    std::fs::copy(papel, cosas.join("papel.pdf")).expect("papel");
    let casos: Vec<(PathBuf, &str)> = vec![
        (libro(base, "El faro.epub", &[]), "El farero subía"),
        (cosas.join("papel.pdf"), "Página 1"),
        (
            poner("nota.md", "# Mareas\n\nHoy hay **marea viva** en la ría.\n\n- Muros\n- Noia\n".as_bytes()),
            "Hoy hay marea viva en la ría.",
        ),
        // Windows-1252, sin decirlo.
        (
            poner("antiguo.txt", b"El a\xf1o de la gran marea. \xbfQui\xe9n se acuerda?\r\n".repeat(20).as_slice()),
            "El año de la gran marea. ¿Quién se acuerda?",
        ),
        (
            poner("marea.rs", "// La ría\nfn main() {\n    let ola = \"azul\";\n}\n".as_bytes()),
            "let ola = \"azul\";",
        ),
        (
            poner("puertos.csv", "Puerto;Metros\nMuros;10\nNoia;9,5\nCamariñas;-2\n".as_bytes()),
            "Camariñas",
        ),
        (
            poner("faros.json", r#"{"faros":[{"nombre":"Vilán","altura":125}]}"#.as_bytes()),
            "nombre: \"Vilán\"",
        ),
        (
            poner("faro.srt", "1\n00:00:01,200 --> 00:00:03,900\nEl faro lleva cien años.\n\n2\n00:00:05,000 --> 00:00:06,000\nSe cuida solo.\n".as_bytes()),
            "Se cuida solo.",
        ),
        (
            poner("faro.torrent", b"d8:announce27:udp://tracker.ejemplo.org:14:infod5:filesld6:lengthi10e4:pathl5:Fotos8:faro.tifeed6:lengthi20e4:pathl9:leeme.txteee4:name5:Faros12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee"),
            "Fotos/faro.tif",
        ),
        (poner("farero.gguf", &gguf()), "Farero 7B"),
        (
            PathBuf::from("/System/Library/Fonts/Supplemental/Georgia.ttf"),
            "Muestra de la letra",
        ),
    ];
    let mut app = arrancar(base);
    for (ruta, que) in casos {
        abrir(&mut app, &ruta);
        hasta(&mut app, que);
        let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
        capturar(&mut app, &nombre);
        // Las teclas de todos: ninguna lo cierra ni lo rompe.
        for t in [
            Key::Down,
            Key::PageDown,
            Key::End,
            Key::Home,
            Key::Right,
            Key::Left,
            Key::Up,
        ] {
            tecla(&mut app, t, false);
        }
        assert!(app.state().visor.abierto.is_some(), "{nombre}");
        tecla(&mut app, Key::Escape, false);
        if app.state().visor.abierto.is_some() {
            cerrar(&mut app);
        }
    }
    // Se busca sin mirar las mayúsculas, y Escape cierra antes la búsqueda que el visor.
    abrir(&mut app, &cosas.join("puertos.csv"));
    hasta(&mut app, "Camariñas");
    tecla(&mut app, Key::Command('f'), true);
    for c in "CAMARIÑAS".chars() {
        tecla(&mut app, Key::Text(c.to_string()), false);
    }
    hasta(&mut app, "1 de 3 filas");
    assert!(!dicho(&app).contains("Muros"));
    app.update(visor::escapar);
    hasta(&mut app, "Muros");
    cerrar(&mut app);
}

fn lo_roto_y_lo_protegido_dicen_por_que(base: &Path) {
    let cifrado = br#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/><enc:CipherData><enc:CipherReference URI="uno.xhtml"/></enc:CipherData></enc:EncryptedData></encryption>"#;
    let con_drm = libro(
        base,
        "comprado.epub",
        &[("META-INF/encryption.xml", cifrado)],
    );
    let entero = std::fs::read(libro(base, "entero.epub", &[])).expect("libro");
    let cosas = base.join("cosas");
    std::fs::write(cosas.join("cortado.epub"), &entero[..entero.len() / 2]).expect("cortado");
    let mut ruido = 7_u32;
    let basura: Vec<u8> = std::iter::repeat_with(|| {
        ruido = ruido.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (ruido >> 24) as u8
    })
    .take(60_000)
    .collect();
    std::fs::write(cosas.join("raro.bathy"), &basura).expect("raro");
    std::fs::write(
        cosas.join("falso.pdf"),
        [b"%PDF-1.7\n", basura.as_slice()].concat(),
    )
    .expect("falso");
    let mut app = arrancar(base);
    for (ruta, que) in [
        (con_drm, "protección de copia (DRM)"),
        (cosas.join("cortado.epub"), "le falta el final"),
        (cosas.join("raro.bathy"), "Un archivo que no se reconoce"),
        (cosas.join("falso.pdf"), "dañado"),
    ] {
        abrir(&mut app, &ruta);
        hasta(&mut app, que);
        // Siempre hay a dónde ir.
        hasta(&mut app, "Mostrar en el Finder");
        capturar(
            &mut app,
            &format!(
                "no-{}",
                ruta.file_stem().unwrap_or_default().to_string_lossy()
            ),
        );
        cerrar(&mut app);
    }
    // Una pieza que no lo es: se dice, y la ventana de Vista rápida no se abre sola.
    let plano = cosas.join("plano.stl");
    std::fs::write(&plano, &basura).expect("plano");
    abrir(&mut app, &plano);
    hasta(&mut app, "Pieza en tres dimensiones");
    hasta(&mut app, "Por dentro no es lo que dice su nombre");
    for _ in 0..10 {
        vuelta(&mut app);
    }
    assert!(app.runtime_mut().take_quick_look_requests().is_empty());
}

fn se_sigue_por_donde_se_iba(base: &Path) {
    let ruta = libro(base, "Seguido.epub", &[]);
    let mut app = arrancar(base);
    abrir(&mut app, &ruta);
    hasta(&mut app, "El farero subía");
    for _ in 0..3 {
        tecla(&mut app, Key::Right, false);
    }
    cerrar(&mut app);
    let marca = |app: &Ventana| {
        let datos = ruta.metadata().expect("datos");
        app.state()
            .visor
            .marcas
            .get(&visor::clave(&ruta, &datos))
            .cloned()
    };
    let antes = marca(&app).expect("se apunta");
    // Lo que se escribe va en fila a la base: se le da tiempo, y se cierra la app.
    std::thread::sleep(Duration::from_millis(400));
    drop(app);
    let mut app = arrancar(base);
    assert_eq!(marca(&app), Some(antes.clone()), "también tras cerrar");
    abrir(&mut app, &ruta);
    hasta(&mut app, "El farero subía");
    cerrar(&mut app);
    assert_eq!(marca(&app), Some(antes));
}

/// Pulsa en un párrafo, de lado a lado, hasta dar con un enlace que cambie lo que se lee.
fn pulsar_el_enlace(app: &mut Ventana, parrafo: &str, hasta_leer: &str) {
    let [x, y, ancho, _] = app
        .runtime()
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains(parrafo)))
        .unwrap_or_else(|| panic!("no está «{parrafo}»: {}", dicho(app)))
        .rect;
    let limite = Instant::now() + Duration::from_secs(20);
    let mut va = 6.0;
    while !dicho(app).contains(hasta_leer) {
        assert!(
            Instant::now() < limite,
            "ningún enlace lleva a «{hasta_leer}»"
        );
        let (x, y) = (x + va % ancho, y + 12.0);
        va += 24.0;
        let rt = app.runtime_mut();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..6 {
            vuelta(app);
        }
    }
}

/// `faros.zim` tiene cuatrocientos artículos: se abre por la portada, se sigue un enlace, se busca otro y se vuelve.
fn una_enciclopedia_se_recorre(base: &Path) {
    let muestra = "../undaload-taller/tests/muestras/faros.zim";
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(muestra)).expect("zim");
    let ruta = aparte(base, "faros.zim", &bytes);
    let mut app = arrancar(base);
    abrir(&mut app, &ruta);
    hasta(&mut app, "Bienvenida a la");
    capturar(&mut app, "zim-portada");
    pulsar_el_enlace(
        &mut app,
        "Bienvenida a la",
        "Un faro romano que sigue encendido",
    );
    capturar(&mut app, "zim-articulo");
    let hay = dicho(&app);
    assert!(
        hay.contains("La torre") && hay.contains("A Coruña"),
        "{hay}"
    );
    // Una señal en este artículo no sale en los demás.
    tecla(&mut app, Key::Text("b".to_owned()), false);
    hasta(&mut app, "Quitar la señal");

    // De una casilla de su ficha se va a la ciudad, y a su apartado.
    pulsar_el_enlace(&mut app, "A Coruña", "Una ciudad.");
    assert!(
        dicho(&app).contains("Dejar una señal aquí"),
        "aquí no la hay"
    );
    tecla(&mut app, Key::Command('['), true);
    hasta(&mut app, "Un faro romano que sigue encendido");
    assert!(
        dicho(&app).contains("Quitar la señal"),
        "sigue donde se dejó"
    );

    tecla(&mut app, Key::Command('f'), true);
    for c in "faro numero 39".chars() {
        tecla(&mut app, Key::Text(c.to_string()), false);
    }
    hasta(&mut app, "Faro número 399");
    capturar(&mut app, "zim-buscar");
    tecla(&mut app, Key::Enter, false);
    hasta(&mut app, "Faro número 39 alumbra la costa");
    cerrar(&mut app);
    std::thread::sleep(Duration::from_millis(400));
    drop(app);

    // Se abre por donde se dejó, y desde ahí se vuelve a la portada.
    let mut app = arrancar(base);
    abrir(&mut app, &ruta);
    hasta(&mut app, "Faro número 39 alumbra la costa");
    tecla(&mut app, Key::Text("t".to_owned()), false);
    hasta(&mut app, "Ir a la portada");
    app.runtime_mut().click("ir-a-la-portada");
    hasta(&mut app, "Bienvenida a la");
    cerrar(&mut app);

    // A medio bajar no se abre, y se dice.
    let media = aparte(base, "media.zim", &bytes[..bytes.len() / 2]);
    abrir(&mut app, &media);
    hasta(&mut app, "dañado o incompleto");
    cerrar(&mut app);
}

/// Un libro en el que ningún párrafo se repite.
fn libro_con_numeros(base: &Path, nombre: &str) -> PathBuf {
    let parrafos: String = (1..=80)
        .map(|n| {
            format!("<p>La noche {n} el farero contó {n} barcos y los apuntó en su cuaderno.</p>")
        })
        .collect();
    let uno = format!("<html><body><h1>La subida</h1>{parrafos}</body></html>");
    libro(base, nombre, &[("uno.xhtml", uno.as_bytes())])
}

fn lanzador() -> Lanzador {
    Lanzador::este().expect("este programa")
}

/// Se deja una señal en un EPUB, se pasa a MOBI y de ahí otra vez a EPUB: al abrir el último, la señal está en su sitio.
fn lo_apuntado_pasa_con_el_libro_a_otro_formato(base: &Path, hilos: &tokio::runtime::Runtime) {
    let ruta = libro_con_numeros(base, "Apuntado.epub");
    let mut app = arrancar(base);
    let apuntes = |app: &Ventana, ruta: &Path| {
        let clave = visor::clave(ruta, &ruta.metadata().expect("datos"));
        let motores = app.state().entorno.motores();
        let dicho = motores.store().apuntes(&clave).expect("base");
        dicho.unwrap_or_default()
    };
    abrir(&mut app, &ruta);
    hasta(&mut app, "La noche 1 el farero");
    for _ in 0..2 {
        tecla(&mut app, Key::Right, false);
    }
    // La página que se ve empieza por una noche que no es la primera.
    for _ in 0..40 {
        vuelta(&mut app);
    }
    tecla(&mut app, Key::Text("b".to_owned()), false);
    cerrar(&mut app);
    std::thread::sleep(Duration::from_millis(400));
    let de = apuntes(&app, &ruta);
    let dice = |json: &str| -> String {
        let suyos: serde_json::Value = serde_json::from_str(json).expect("apuntes");
        let senal = &suyos["senales"][0]["dice"];
        senal
            .as_str()
            .unwrap_or_else(|| panic!("sin señal: {json}"))
            .to_owned()
    };
    assert!(dice(&de).contains("noche"), "{de}");

    let mobi = hilos
        .block_on(libros::pasar(
            &ruta,
            ruta.parent().expect("carpeta"),
            Envase::Mobi,
            lanzador(),
        ))
        .expect("a MOBI");
    assert_eq!(mobi.file_name().expect("nombre"), "Apuntado.mobi");
    let otra = hilos
        .block_on(libros::pasar(
            &mobi,
            mobi.parent().expect("carpeta"),
            Envase::Epub,
            lanzador(),
        ))
        .expect("a EPUB");
    // El que ya estaba no se pisa.
    assert_eq!(otra.file_name().expect("nombre"), "Apuntado 2.epub");
    for hecho in [&mobi, &otra] {
        abrir(&mut app, hecho);
        hasta(&mut app, "el farero contó");
        capturar(
            &mut app,
            &format!("pasado-{}", hecho.extension().expect("la suya").display()),
        );
        cerrar(&mut app);
        assert_eq!(
            dice(&apuntes(&app, hecho)),
            dice(&de),
            "{}",
            hecho.display()
        );
    }
}

/// Con un Kobo y un Kindle de mentira: cada uno recibe el libro en lo que abre, y dentro dice lo mismo.
fn un_libro_llega_al_lector_de_tinta(base: &Path, hilos: &tokio::runtime::Runtime) {
    let ruta = libro_con_numeros(base, "Llevado.epub");
    let discos = base.join("discos");
    for carpeta in ["Kindle/documents", "Kindle/system", "KOBOeReader/.kobo"] {
        std::fs::create_dir_all(discos.join(carpeta)).expect("carpeta");
    }
    let mut app = arrancar(base);
    for (disco, donde) in [
        ("Kindle", "documents/El faro.mobi"),
        ("KOBOeReader", "El faro.kepub.epub"),
    ] {
        let raiz = discos.join(disco);
        let aparato = tinta::reconocer(&raiz).expect("se reconoce");
        let dar = || hilos.block_on(tinta::dar(&aparato, &ruta, "El faro", lanzador()));
        let suyo = raiz.join(donde);
        assert_eq!(dar().expect("llega"), Dado::Copiado(suyo.clone()));
        assert_eq!(dar().expect("ya está"), Dado::YaEstaba);
        abrir(&mut app, &suyo);
        hasta(&mut app, "La noche 1 el farero");
        cerrar(&mut app);
    }
    drop(app);
}

/// Un PDF pasa por lo que pone. Un escaneo no tiene letras: se dice, y no queda un libro vacío.
fn un_pdf_pasa_a_epub_si_trae_texto(base: &Path, hilos: &tokio::runtime::Runtime) {
    let bytes = std::fs::read(muestras().join("documento-muestra.pdf")).expect("muestra");
    let pasar = |nombre: &str, bytes: &[u8]| {
        let ruta = aparte(base, nombre, bytes);
        hilos.block_on(libros::pasar(
            &ruta,
            ruta.parent().expect("carpeta"),
            Envase::Epub,
            lanzador(),
        ))
    };
    let pasado = pasar("Informe.pdf", &bytes).expect("trae texto");
    let mut app = arrancar(base);
    abrir(&mut app, &pasado);
    hasta(&mut app, "Muestra libre de documento");
    cerrar(&mut app);
    let texto = b"(Muestra libre de documento) Tj";
    let donde = bytes
        .windows(texto.len())
        .position(|v| v == texto)
        .expect("lo que pone");
    let mut mudo = bytes.clone();
    mudo[donde..donde + texto.len()].fill(b' ');
    let e = pasar("Escaneado.pdf", &mudo).expect_err("sin letras");
    assert!(e.to_string().contains("son fotos"), "{e}");
}

fn un_texto_no_se_mueve_al_reabrirlo(base: &Path) {
    let ruta = base.join("cosas/largo.log");
    let lineas: String = (0..900).map(|n| format!("línea número {n}\n")).collect();
    std::fs::write(&ruta, lineas).expect("largo");
    let mut app = arrancar(base);
    let mut sitios = Vec::new();
    for vez in 0..4 {
        abrir(&mut app, &ruta);
        hasta(&mut app, "900 líneas");
        for _ in 0..30 {
            vuelta(&mut app);
        }
        if vez == 0 {
            for _ in 0..6 {
                tecla(&mut app, Key::PageDown, false);
                for _ in 0..40 {
                    vuelta(&mut app);
                }
            }
        }
        cerrar(&mut app);
        let datos = ruta.metadata().expect("datos");
        let marca = app.state().visor.marcas.get(&visor::clave(&ruta, &datos));
        sitios.push(
            marca
                .expect("se apunta")
                .donde
                .parse::<i64>()
                .expect("fila"),
        );
    }
    assert!(sitios[0] > 60, "{sitios:?}");
    assert!(
        sitios.iter().all(|s| (s - sitios[0]).abs() <= 2),
        "{sitios:?}"
    );
}

fn lo_leido_dentro_de_un_comprimido_se_recuerda(base: &Path) {
    let suelto = std::fs::read(libro(base, "suelto.epub", &[])).expect("libro");
    let ruta = empaquetar(base, "biblioteca.zip", &[("libros/El faro.epub", &suelto)]);
    let mut app = arrancar(base);
    let dentro = |app: &Ventana| -> Vec<_> {
        let marcas = app.state().visor.marcas.iter();
        marcas
            .filter(|(clave, _)| clave.starts_with("zip:") && clave.ends_with("El faro.epub"))
            .map(|(_, m)| m.clone())
            .collect()
    };
    let mut antes = Vec::new();
    for vez in 0..2 {
        abrir(&mut app, &ruta);
        hasta(&mut app, "Mirar El faro.epub");
        tecla(&mut app, Key::Enter, false);
        hasta(&mut app, "El farero subía");
        if vez == 0 {
            tecla(&mut app, Key::Right, false);
            tecla(&mut app, Key::Right, false);
        }
        cerrar(&mut app);
        let hay = dentro(&app);
        assert_eq!(hay.len(), 1, "una sola, aunque la copia sea otra");
        if vez == 0 {
            antes = hay;
        } else {
            assert_eq!(hay, antes, "se vuelve a donde se dejó");
        }
    }
}

fn lo_de_dentro_se_abre_encima(base: &Path) {
    let ruta = empaquetar(
        base,
        "varios.zip",
        &[
            (
                "textos/nota.md",
                "# Dentro\n\nEsto estaba dentro.\n".as_bytes(),
            ),
            ("textos/datos.csv", b"a,b\n1,2\n"),
            ("instalar.command", b"echo"),
        ],
    );
    let mut app = arrancar(base);
    abrir(&mut app, &ruta);
    hasta(&mut app, "Mirar nota.md");
    // Por orden: los datos, la nota y, al final, el programa, que no va en ninguna carpeta.
    tecla(&mut app, Key::Down, false);
    tecla(&mut app, Key::Text("e".into()), false);
    hasta(&mut app, "1 elegido");
    capturar(&mut app, "comprimido");
    tecla(&mut app, Key::Enter, false);
    hasta(&mut app, "Esto estaba dentro.");
    app.update(visor::escapar);
    hasta(&mut app, "1 elegido");
    app.update(visor::escapar);
    app.update(visor::escapar);
    assert!(app.state().visor.abierto.is_none());
}

/// Sin extensión, o con la de otra cosa, se abre como lo que es. Y lo que no se enseña dice con qué se abre.
fn manda_lo_de_dentro_y_de_lo_demas_se_dice_como_seguir(base: &Path) {
    let mut app = arrancar(base);
    let muestras = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-taller/tests/muestras");
    let poner = |de: &str, nombre: &str| {
        let ruta = base.join("cosas").join(nombre);
        std::fs::copy(muestras.join(de), &ruta).expect("copiar");
        ruta
    };
    for (ruta, especie) in [
        (poner("papel.pdf", "sin nada"), visor::Especie::Documento),
        (
            poner("foto.png", "en realidad foto.txt"),
            visor::Especie::Imagen,
        ),
        (
            poner("comic.cbz", "cosas dentro"),
            visor::Especie::Comprimido,
        ),
    ] {
        abrir(&mut app, &ruta);
        let limite = Instant::now() + Duration::from_secs(20);
        loop {
            vuelta(&mut app);
            let puesta = app.state().visor.especie();
            if puesta == Some(especie) {
                break;
            }
            assert!(Instant::now() < limite, "{}: {puesta:?}", ruta.display());
        }
        cerrar(&mut app);
    }
    let plano = base.join("cosas/Casa.qxd");
    std::fs::write(&plano, [7, 1, 0, 250, 3, 9]).expect("escribir");
    abrir(&mut app, &plano);
    hasta(&mut app, "Maquetación de una revista o un libro");
    hasta(&mut app, "Scribus");
    capturar(&mut app, "que-es-visor");
    cerrar(&mut app);
}

/// Los que se pidan por el entorno: solo se abren y se capturan.
fn los_de_la_persona(base: &Path) {
    let Some(rutas) = std::env::var_os("UNDALOAD_ARCHIVOS") else {
        return;
    };
    let mut app = arrancar(base);
    for ruta in std::env::split_paths(&rutas) {
        let desde = Instant::now();
        abrir(&mut app, &ruta);
        vuelta(&mut app);
        // La música pasa al reproductor.
        while app.state().viendo.is_none()
            && (app.state().visor.abierto.is_none() || dicho(&app).contains("Abriendo"))
        {
            assert!(desde.elapsed() < Duration::from_secs(30), "{ruta:?}");
            vuelta(&mut app);
        }
        println!(
            "{:?} en {:?}",
            ruta.file_name().unwrap_or_default(),
            desde.elapsed()
        );
        for _ in 0..40 {
            vuelta(&mut app);
        }
        if app.state().viendo.is_some() {
            let cola = app.state().musica.cola.temas();
            println!("    suena: {:?}, de {}", cola[0].titulo, cola.len());
            app.update(|s, _| undaload_ui::musica::cerrar(s));
            continue;
        }
        let mal = ["no es un formato", "dañado", "No se puede", "no se puede"];
        for linea in dicho(&app)
            .lines()
            .filter(|l| mal.iter().any(|m| l.contains(m)))
        {
            println!("    {linea}");
        }
        let nombre = ruta
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        capturar(&mut app, &nombre);
        if std::env::var_os("UNDALOAD_DEDOS").is_some() {
            a_medio_pasar(&mut app, &nombre);
        }
        if std::env::var_os("UNDALOAD_MODOS").is_some() {
            por_sus_modos(&mut app, &nombre);
        }
        if std::env::var_os("UNDALOAD_OIR").is_some() {
            lo_que_se_oye(&mut app);
        }
        cerrar(&mut app);
    }
}

/// Un cómic por todos sus modos: viñeta a viñeta desde la segunda página, doble, manga y tira.
fn por_sus_modos(app: &mut Ventana, nombre: &str) {
    let espera = |app: &mut Ventana| (0..60).for_each(|_| vuelta(app));
    let letra = |app: &mut Ventana, que: &str| tecla(app, Key::Text(que.into()), false);
    letra(app, "g");
    espera(app);
    for paso in 1..=6 {
        tecla(app, Key::Right, false);
        espera(app);
        capturar(app, &format!("{nombre}-vineta-{paso}"));
    }
    letra(app, "d");
    espera(app);
    capturar(app, &format!("{nombre}-doble"));
    // Los mandos se esconden solos: antes hay que mover el puntero.
    app.runtime_mut().pointer_move(500.0, 300.0);
    app.runtime_mut().pointer_move(560.0, 370.0);
    (0..20).for_each(|_| vuelta(app));
    app.runtime_mut().click("sentido-de-lectura");
    espera(app);
    capturar(app, &format!("{nombre}-manga"));
    letra(app, "t");
    espera(app);
    capturar(app, &format!("{nombre}-tira"));
}

/// Los textos y los títulos que recorre VoiceOver, en su orden.
fn lo_que_se_oye(app: &mut Ventana) {
    app.runtime_mut().set_system_screen_reader(true);
    // La primera vez macOS prepara el modelo que reconoce el texto.
    let limite = Instant::now() + Duration::from_secs(90);
    let mut antes = Vec::new();
    let mut igual = 0;
    while (igual < 400 || antes.is_empty()) && Instant::now() < limite {
        vuelta(app);
        let arbol = app.runtime().accessibility_tree();
        let ahora: Vec<String> = arbol
            .nodes
            .iter()
            .filter(|(_, n)| matches!(n.role(), Role::Label | Role::Heading))
            .filter_map(|(_, n)| Some((n.role(), n.value().or_else(|| n.label())?)))
            .map(|(papel, dice)| {
                format!("{papel:?}: {}", dice.chars().take(110).collect::<String>())
            })
            .collect();
        igual = if ahora == antes { igual + 1 } else { 0 };
        antes = ahora;
    }
    for linea in antes {
        println!("    {linea}");
    }
    app.runtime_mut().set_system_screen_reader(false);
}

/// Lleva la hoja con los dedos hasta media ventana, la deja ahí y después la suelta.
fn a_medio_pasar(app: &mut Ventana, nombre: &str) {
    let dedos = |app: &mut Ventana, dx: f32, fase| {
        let mut ev = WheelEvent::new(dx, 0.0).at(560.0, 370.0).phase(fase);
        ev.precise = true;
        app.runtime_mut().wheel_event(ev);
        vuelta(app);
    };
    dedos(app, 0.0, GesturePhase::Began);
    for _ in 0..12 {
        dedos(app, -36.0, GesturePhase::Moved);
    }
    capturar(app, &format!("{nombre}-a-medias"));
    for _ in 0..4 {
        dedos(app, -36.0, GesturePhase::Moved);
    }
    dedos(app, 0.0, GesturePhase::Ended);
    let (mut fotogramas, mut peor) = (0, Duration::ZERO);
    for _ in 0..60 {
        let desde = Instant::now();
        app.update(|_, tx| tx.request_poll());
        app.step_frame().expect("fotograma");
        peor = peor.max(desde.elapsed());
        fotogramas += 1;
    }
    println!("    {fotogramas} fotogramas al soltar; el peor, {peor:?}");
    capturar(app, &format!("{nombre}-pasada"));
}

/// Un archivo pequeño de cada clase y algo que solo se ve si se ha abierto de verdad. De dónde sale cada uno, en
/// `tests/muestras/LEEME.md`. De lo que en la app prepara `qlmanage`, aquí solo se ve su ficha: las pruebas no lo lanzan.
const MUESTRAS: [(&str, &str); 60] = [
    // Hojas y bases.
    ("testEXCEL.xls", "Numbers and their Squares"),
    ("test-columnar.xlsb", "Square of the Record Number"),
    ("hoja-muestra.csv", "2 filas · 2 columnas"),
    ("faros.sqlite", "Faro número 0"),
    ("testSQLITE3.db", "Hello World!"),
    ("testDBF.dbf", "Whan that aprill"),
    // Documentos.
    ("testWORD6.doc", "The quick brown fox"),
    ("testPPT.ppt", "Mostrar en el Finder"),
    ("presentacion-muestra.pptx", "Muestra de presentacion"),
    ("testPagesLayout.pages", "Mostrar en el Finder"),
    // La cápsula dice por qué página se va; arriba ya no se repite.
    ("documento-muestra.pdf", "Ir a una página… (⇧P)\n1 de 1"),
    ("faro.eps", "Ir a una página… (⇧P)\n1 de 1"),
    ("mareas.ps", "Ir a una página… (⇧P)\n1 de 2"),
    ("libro-muestra.epub", "Una página pequeña"),
    ("comic-muestra.cbz", "Página 1 de 2"),
    ("subtitulos-muestra.srt", "Muestra libre"),
    ("datos-muestra.json", "generado localmente"),
    // Correo, citas y gente.
    ("correo-muestra.eml", "Mensaje original de prueba"),
    ("testMSG_nativeBodyRtf.msg", "MSG body selection"),
    ("buzon.mbox", "Hoy hay marea viva."),
    ("pagina.mhtml", "Sube dos veces al día."),
    ("calendario-muestra.ics", "Cita de muestra"),
    ("testICalendar.ics", "1 jul 2001, 21:30"),
    ("gente.vcf", "Zoé Pérez: 600 000 000"),
    // Piezas.
    ("caja.stl", "12 triángulos · 30 × 20 × 10 mm"),
    ("caja.obj", "12 triángulos · 30 × 20 × 10"),
    ("caja.off", "12 triángulos"),
    ("caja.ply", "12 triángulos"),
    ("caja.3mf", "30 × 20 × 10 mm"),
    ("caja.glb", "30 × 20 × 10 m"),
    ("caja.usda", "12 triángulos"),
    ("modelo-3d.obj", "1 triángulo ·"),
    ("caja.fbx", "12 triángulos · 30 × 20 × 10 mm"),
    ("caja.blend", "30 × 20 × 10 m"),
    ("caja.wrl", "12 triángulos"),
    ("caja.x3d", "12 triángulos"),
    ("caja.lwo", "12 triángulos"),
    ("caja.pmx", "12 triángulos"),
    ("cubos.vox", "44 triángulos · 3 × 2 × 1"),
    // Mapas y planos.
    ("mapa-ruta.gpx", "1600 × 1100"),
    ("ria.kml", "1600 × 1100"),
    ("ria.geojson", "1600 × 1100"),
    ("planta.dxf", "1600 × 1100"),
    ("testDWG2010.dwg", "1600 × 1100"),
    // Imágenes.
    ("capas.xcf", "70 × 40"),
    ("degradado.qoi", "64 × 64"),
    ("foto.ppm", "2 × 2"),
    ("testSVG.svgz", "28 × 28"),
    ("vector-muestra.svg", "120 × 80"),
    ("imagen-geometrica.png", "160 × 100"),
    ("faro.kra", "120 × 80"),
    ("sprite.aseprite", "48 × 32"),
    ("puntero.cur", "32 × 32"),
    ("faro.pct", "60 × 40"),
    ("faro.wmf", "1200 × 600"),
    // De lo que no se lee, lo que lleva.
    ("modelo-fixture.safetensors", "Modelo de IA (safetensors)"),
    ("partida-sram.sav", "Solo ceros"),
    ("programa-no-ejecutar.command", "no ejecutar"),
    ("caja.3ds", "12 triángulos"),
    ("archivo-muestra.zip", "LEEME.txt"),
];

/// Música, que no la enseña ningún visor: suena. Cómo se llama lo que suena y cuántas pistas acaban en la cola. Las
/// muestras son las de `undaload-melodia`.
const MELODIAS: [(&str, &str, usize); 19] = [
    ("faro.mod", "faro", 1),
    ("faro.nsfe", "marea", 2),
    ("faro.spc", "marea", 1),
    ("faro.vgz", "marea", 1),
    ("faro.ay", "marea", 2),
    ("faro.sid", "pista 1", 2),
    // La primera no suena.
    ("callada.kss", "pista 2", 1),
    ("faro.okt", "faro", 1),
    ("en-lha.ym", "marea", 1),
    ("faro.kar", "marea", 1),
    ("marea.minipsf", "marea", 1),
    ("marea.minigsf", "marea", 1),
    ("marea.minincsf", "marea", 1),
    ("faro.2sf", "marea", 1),
    ("faro.ssf", "marea", 1),
    ("en-ice.sndh", "marea", 2),
    ("faro.ahx", "pista 1", 2),
    ("faro.med", "marea", 2),
    ("faro.dbm", "marea", 1),
];
/// Una pieza con sus puntos en otro archivo.
const EN_DOS: [&str; 2] = ["caja-suelta.gltf", "caja-suelta.bin"];

fn muestras() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/muestras")
}

/// Pone las muestras en una carpeta cada una: las de al lado no cuentan.
fn aparte(base: &Path, nombre: &str, bytes: &[u8]) -> PathBuf {
    let sitio = base.join("muestras").join(nombre.replace('.', "-"));
    std::fs::create_dir_all(&sitio).expect("sitio");
    let ruta = sitio.join(nombre);
    std::fs::write(&ruta, bytes).expect("muestra");
    ruta
}

fn todas_las_muestras_se_abren(base: &Path) {
    let hay: Vec<String> = std::fs::read_dir(muestras())
        .expect("muestras")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".md") && n != "faro.mod" && !EN_DOS.contains(&n.as_str()))
        .collect();
    for n in &hay {
        assert!(MUESTRAS.iter().any(|m| m.0 == n), "{n} no se prueba");
    }
    let mut app = arrancar(base);
    let mut mal = Vec::new();
    for (nombre, dice) in MUESTRAS {
        let bytes = std::fs::read(muestras().join(nombre)).expect(nombre);
        // Si ya se ve sin abrirlo, o es su propio nombre, no probaría nada.
        vuelta(&mut app);
        let sin_extension = nombre.split('.').next().unwrap_or(nombre);
        assert!(
            !dicho(&app).contains(dice) && !dice.contains(sin_extension),
            "«{dice}» no dice nada de {nombre}"
        );
        abrir(&mut app, &aparte(base, nombre, &bytes));
        let limite = Instant::now() + Duration::from_secs(25);
        loop {
            vuelta(&mut app);
            let hay = dicho(&app);
            if app.state().visor.abierto.is_some() && hay.contains(dice) {
                break;
            }
            if Instant::now() > limite {
                let suyo = hay.split("Visor: ").nth(1).unwrap_or(&hay);
                let suyo: String = suyo.chars().take(500).collect();
                mal.push(format!("{nombre}: no se ve «{dice}», sino {suyo:?}"));
                break;
            }
        }
        capturar(&mut app, &format!("muestra-{nombre}"));
        cerrar(&mut app);
    }
    assert!(mal.is_empty(), "{mal:#?}");
    // Con el otro al lado se ve; sin él, se dice que falta.
    for (los_dos, dice) in [(true, "30 × 20 × 10 m"), (false, "otro archivo")] {
        let sitio = base.join(format!("en-dos-{los_dos}"));
        std::fs::create_dir_all(&sitio).expect("sitio");
        for n in EN_DOS.iter().take(1 + usize::from(los_dos)) {
            std::fs::copy(muestras().join(n), sitio.join(n)).expect(n);
        }
        abrir(&mut app, &sitio.join(EN_DOS[0]));
        hasta(&mut app, dice);
        cerrar(&mut app);
    }
}

/// La música escrita no se lee, se oye: pasa al reproductor, con su nombre y con todas sus pistas en la cola.
fn la_musica_escrita_suena(base: &Path) {
    let suyas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-melodia/tests/muestras");
    let mut app = arrancar(base);
    for (nombre, titulo, pistas) in MELODIAS {
        let donde = if nombre == "faro.mod" {
            muestras()
        } else {
            suyas.clone()
        };
        let bytes = std::fs::read(donde.join(nombre)).expect(nombre);
        let ruta = aparte(base, nombre, &bytes);
        if let Some(consola) = nombre.strip_prefix("marea.mini") {
            // Sus sonidos van en otro archivo, a su lado.
            let sonidos = format!("faro.{consola}lib");
            std::fs::copy(suyas.join(&sonidos), ruta.with_file_name(&sonidos)).expect("sonidos");
        }
        abrir(&mut app, &ruta);
        let limite = Instant::now() + Duration::from_secs(60);
        loop {
            vuelta(&mut app);
            let s = app.state();
            let cola = s.musica.cola.temas();
            let suya = |t: &undaload_ui::musica::cola::Tema| {
                t.pieza.ruta.extension().is_some_and(|e| e == "flac")
            };
            let primera = cola
                .first()
                .filter(|t| suya(t) && t.titulo.to_lowercase().contains(titulo));
            if s.viendo.is_some() && primera.is_some() && cola.len() == pistas {
                break;
            }
            assert!(
                Instant::now() < limite,
                "{nombre}: suena {}, y en la cola hay {:?}",
                s.viendo.is_some(),
                cola.iter().map(|t| &t.titulo).collect::<Vec<_>>()
            );
        }
        capturar(&mut app, &format!("melodia-{nombre}"));
        app.update(|s, _| undaload_ui::musica::cerrar(s));
        vuelta(&mut app);
    }
    // Lo tocado estaba de paso: al sonar otra cosa, se va.
    let quedan = app
        .state()
        .musica
        .cola
        .temas()
        .iter()
        .filter(|t| t.pieza.ruta.exists())
        .count();
    assert!(quedan <= 1, "{quedan}");
}

/// Las mismas, cortadas por la mitad y vacías: se ve lo que haya o se dice por qué no, y nunca se queda esperando.
fn ninguna_rota_deja_la_pantalla_vacia(base: &Path) {
    let mut app = arrancar(base);
    let mut mal = Vec::new();
    for (nombre, _) in MUESTRAS {
        let bytes = std::fs::read(muestras().join(nombre)).expect(nombre);
        for (como, suyos) in [("cortada", &bytes[..bytes.len() / 2]), ("vacía", &[][..])] {
            let limite = Instant::now() + Duration::from_secs(30);
            abrir(&mut app, &aparte(base, &format!("{como}-{nombre}"), suyos));
            // Abrirlo es mirar el disco, leerlo y, a veces, preguntarle a macOS.
            loop {
                vuelta(&mut app);
                let abierto = app.state().visor.abierto.is_some() && app.state().visor.listo();
                let hay = dicho(&app);
                if abierto && !hay.contains("Abriendo") && !hay.contains("Preparando") {
                    break;
                }
                if Instant::now() > limite {
                    mal.push(format!("{como} {nombre} no acaba"));
                    break;
                }
            }
            if como == "vacía" {
                let hay = dicho(&app);
                let se_dice = [
                    "vací",
                    "nada que leer",
                    "dañad",
                    "cero bytes",
                    "ninguna página",
                ]
                .iter()
                .any(|d| hay.contains(d));
                if !se_dice {
                    let suyo = hay.split("Visor: ").nth(1).unwrap_or(&hay);
                    let suyo: String = suyo.chars().take(300).collect();
                    mal.push(format!("{nombre} vacío no lo dice: {suyo:?}"));
                }
            }
            cerrar(&mut app);
        }
    }
    assert!(mal.is_empty(), "{mal:#?}");
}
