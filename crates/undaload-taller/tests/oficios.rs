//! Los oficios de libros y documentos, con el proceso de verdad. Como `taller.rs`, este programa hace de
//! taller cuando lo arrancan con su argumento.

use undaload_encierro as _;

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use undaload_taller::lectura::{Bloque, Destino, Lectura};
use undaload_taller::{
    Clase, ComoMarca, Envase, Envoltura, Fallo, Lamina, Lanzador, Limites, MarcaPdf, Mirada3d,
    Muestra, Pintar, Renglon, Taller, Urgencia, vista_previa,
};

#[path = "hostiles/mod.rs"]
#[expect(dead_code, reason = "aquí solo se usa una de sus piezas")]
mod hostiles;

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let pruebas: &[(&str, fn())] = &[
        ("un_libro_con_su_lamina", un_libro_con_su_lamina),
        ("un_libro_pasa_a_otro_formato", un_libro_pasa_a_otro_formato),
        (
            "una_enciclopedia_se_lee_por_articulos",
            una_enciclopedia_se_lee_por_articulos,
        ),
        ("las_de_openzim_se_leen", las_de_openzim_se_leen),
        ("un_pdf_se_lee_letra_a_letra", un_pdf_se_lee_letra_a_letra),
        ("un_pdf_con_clave", un_pdf_con_clave),
        ("un_pdf_de_noche", un_pdf_de_noche),
        (
            "un_postscript_se_lee_como_un_pdf",
            un_postscript_se_lee_como_un_pdf,
        ),
        ("un_xps_se_lee_como_un_pdf", un_xps_se_lee_como_un_pdf),
        (
            "los_dibujos_y_diagramas_salen_con_su_texto",
            los_dibujos_y_diagramas_salen_con_su_texto,
        ),
        ("anotar_no_toca_el_original", anotar_no_toca_el_original),
        ("una_letra_se_ensena", una_letra_se_ensena),
        ("lo_roto_falla_y_no_cuelga", lo_roto_falla_y_no_cuelga),
        (
            "lo_de_lectura_se_pinta_encerrado",
            lo_de_lectura_se_pinta_encerrado,
        ),
        (
            "un_word_de_los_de_antes_se_lee",
            un_word_de_los_de_antes_se_lee,
        ),
        (
            "de_lo_que_no_se_lee_se_cuenta_algo",
            de_lo_que_no_se_lee_se_cuenta_algo,
        ),
        ("lo_largo_va_por_partes", lo_largo_va_por_partes),
        ("la_musica_escrita_se_toca", la_musica_escrita_se_toca),
        (
            "macos_prepara_la_escena_y_en_pruebas_nada_mas",
            macos_prepara_la_escena_y_en_pruebas_nada_mas,
        ),
        (
            "la_pagina_pasa_a_pdf_sin_salir_a_la_red",
            la_pagina_pasa_a_pdf_sin_salir_a_la_red,
        ),
        (
            "una_capa_se_quita_con_su_tope",
            una_capa_se_quita_con_su_tope,
        ),
        (
            "una_imagen_se_mira_igual_en_otro_proceso",
            una_imagen_se_mira_igual_en_otro_proceso,
        ),
    ];
    let pedidas: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let mut van = 0;
    for (nombre, prueba) in pruebas {
        if pedidas.is_empty() || pedidas.iter().any(|p| nombre.contains(p.as_str())) {
            let empieza = Instant::now();
            prueba();
            println!("test {nombre} ... ok ({:.2?})", empieza.elapsed());
            van += 1;
        }
    }
    println!("\ntest result: ok. {van} passed; 0 failed");
}

fn taller() -> Taller {
    Taller::nuevo(Lanzador::este().expect("este programa"), Limites::default())
}

fn ruta(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/muestras")
        .join(nombre)
}

fn muestra(nombre: &str) -> File {
    File::open(ruta(nombre)).unwrap_or_else(|e| panic!("{nombre}: {e}"))
}

/// Una de las que comparten las pruebas de la app.
fn de_la_app(nombre: &str) -> File {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../undaload/tests/muestras")
        .join(nombre);
    File::open(&ruta).unwrap_or_else(|e| panic!("{nombre}: {e}"))
}

/// Un archivo sin nombre con esos bytes: se va solo.
fn suelto(bytes: &[u8]) -> File {
    static VAN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = VAN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let ruta = std::env::temp_dir().join(format!("undaload-oficios-{}-{n}", std::process::id()));
    let mut f = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&ruta)
        .expect("se crea");
    std::fs::remove_file(&ruta).expect("se borra");
    f.write_all(bytes).expect("se escribe");
    f
}

fn base64(b: &[u8]) -> String {
    const LETRAS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = u32::from(c[0]) << 16
                | u32::from(*c.get(1).unwrap_or(&0)) << 8
                | u32::from(*c.get(2).unwrap_or(&0));
            (0..4).map(move |i| {
                if i <= c.len() {
                    LETRAS[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                }
            })
        })
        .collect()
}

/// Un libro con una frase y una lámina.
fn faro() -> String {
    let png = std::fs::read(ruta("foto.png")).expect("foto");
    format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><book-title>El faro</book-title>\
         </title-info></description><body><section><p>La mar.</p><image l:href=\"#p\"/></section></body>\
         <binary id=\"p\">{}</binary></FictionBook>",
        base64(&png)
    )
}

fn un_libro_pasa_a_otro_formato() {
    let taller = taller();
    let pasa = |de: File, nombre: &str, en: Envase| {
        let sale = suelto(b"");
        let otra = sale.try_clone().expect("se duplica");
        let bytes = taller
            .abrir_como(de, nombre)
            .pasar_libro(nombre, en, sale)
            .esperar()?;
        assert_eq!(otra.metadata().expect("mide").len(), bytes);
        let como = format!("hecho.{}", en.extension());
        match taller.abrir(otra).lectura(&como).esperar()? {
            Lectura::Libro(l) => Ok(*l),
            otro => panic!("no es un libro: {otro:?}"),
        }
    };
    for en in [Envase::Epub, Envase::Kepub, Envase::Mobi] {
        let l = pasa(suelto(faro().as_bytes()), "faro.fb2", en).expect("se pasa");
        assert_eq!(l.titulo.as_deref(), Some("El faro"), "{en:?}");
        let bloques = &l.capitulos[0].bloques;
        assert_eq!(bloques[0].texto(), Some("La mar."), "{en:?}");
        // A un Kindle un PNG le llega en JPEG, y mide lo mismo.
        assert_eq!(l.recursos.len(), 1, "{en:?}");
        assert!(l.recursos[0].medida.is_some(), "{en:?}");
    }
    let l = pasa(muestra("papel.pdf"), "papel.pdf", Envase::Epub).expect("se pasa");
    let dice: String = l
        .capitulos
        .iter()
        .flat_map(|c| &c.bloques)
        .filter_map(|b| b.texto())
        .collect();
    assert!(!dice.trim().is_empty(), "lo que pone el PDF");
    assert!(l.portada.is_some(), "su primera página, de portada");
    // Una foto no es un libro, y lo roto lo dice.
    assert!(pasa(muestra("foto.png"), "foto.png", Envase::Epub).is_err());
    assert_eq!(
        pasa(suelto(b"PK\x03\x04roto"), "a.epub", Envase::Mobi).err(),
        Some(Fallo::Danado)
    );
}

fn un_libro_con_su_lamina() {
    let fb2 = faro();
    let taller = taller();
    let doc = taller.abrir(suelto(fb2.as_bytes()));
    let Lectura::Libro(l) = doc.lectura("faro.fb2").esperar().expect("se lee") else {
        panic!("no es un libro");
    };
    assert_eq!(l.titulo.as_deref(), Some("El faro"));
    let (ancho, alto) = l.recursos[0].medida.expect("mide");
    let lamina = doc
        .lamina_de_libro("faro.fb2", 0, Pintar::entera(0, ancho, alto), Urgencia::Ya)
        .esperar()
        .expect("se pinta");
    assert_eq!(lamina.mide(), (ancho, alto));
    let falta = doc
        .lamina_de_libro("faro.fb2", 7, Pintar::entera(0, 10, 10), Urgencia::Ya)
        .esperar();
    assert!(falta.is_err());
    // Aunque el proceso se caiga entre medias, la lámina sale: se vuelve a leer.
    let pid = taller.proceso().expect("en marcha") as libc::pid_t;
    // SAFETY: es un proceso nuestro.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    let otra = doc
        .lamina_de_libro("faro.fb2", 0, Pintar::entera(0, 20, 20), Urgencia::Ya)
        .esperar();
    assert!(otra.is_ok(), "{otra:?}");
}

/// `faros.zim` lo ha escrito la biblioteca de openZIM, no este programa: comprimido con zstd y con sus listas nuevas.
fn una_enciclopedia_se_lee_por_articulos() {
    let taller = taller();
    let doc = taller.abrir(muestra("faros.zim"));
    let Lectura::Enciclopedia(e) = doc.lectura("faros.zim").esperar().expect("se abre") else {
        panic!("no es una enciclopedia");
    };
    assert_eq!(
        (e.de.titulo.as_str(), e.de.articulos),
        ("Faros de Galicia", 402)
    );
    assert_eq!(e.articulo.titulo, "Portada");
    let Bloque::Parrafo(p) = &e.articulo.libro.capitulos[0].bloques[1] else {
        panic!("sin párrafo");
    };
    let Destino::Articulo { ruta, ancla } = &p.enlaces[0].destino else {
        panic!("{:?}", p.enlaces);
    };
    let torre = doc
        .articulo(ruta, ancla.as_deref())
        .esperar()
        .expect("se va");
    assert_eq!(torre.titulo, "Torre de Hércules");
    let imagen = &torre.libro.recursos[0];
    assert_eq!(imagen.medida, Some((64, 96)));
    let lamina = doc
        .lamina_de_articulo(&imagen.nombre, Pintar::entera(0, 64, 96), Urgencia::Ya)
        .esperar()
        .expect("se pinta");
    assert_eq!(lamina.mide(), (64, 96));
    let titulos = |que: &str| -> Vec<String> {
        let hay = doc.titulos(que, 5).esperar().expect("busca");
        hay.into_iter().map(|t| t.titulo).collect()
    };
    assert_eq!(titulos("torre de her"), ["Torre de Hércules"]);
    assert_eq!(
        titulos("faro romano"),
        ["Faro romano"],
        "por su otro nombre"
    );
    assert_eq!(titulos("faro numero 39").len(), 5);
    assert_eq!(
        doc.articulo("C/No_esta", None).esperar(),
        Err(Fallo::NoEsta)
    );
    // Si se cae entre medias, se vuelve a abrir.
    let pid = taller.proceso().expect("en marcha") as libc::pid_t;
    // SAFETY: es un proceso nuestro.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    assert!(doc.articulo(ruta, None).esperar().is_ok());

    // A medio bajar no se abre, y se dice.
    let mut b = Vec::new();
    muestra("faros.zim").read_to_end(&mut b).expect("leer");
    b.truncate(b.len() / 2);
    let doc = taller.abrir(suelto(&b));
    assert_eq!(doc.lectura("faros.zim").esperar(), Err(Fallo::Danado));
}

/// Con `UNDALOAD_ZIM`, una carpeta con archivos de fuera: los que se llaman «invalid» no tumban nada, y de los demás
/// se lee la portada y lo que enlaza.
fn las_de_openzim_se_leen() {
    let Some(raiz) = std::env::var_os("UNDALOAD_ZIM").map(PathBuf::from) else {
        return;
    };
    let mut hay = Vec::new();
    let mut faltan = vec![raiz];
    while let Some(c) = faltan.pop() {
        for e in std::fs::read_dir(c).expect("carpeta").flatten() {
            if e.path().is_dir() {
                faltan.push(e.path());
            } else if e.path().extension().is_some_and(|x| x == "zim") {
                hay.push(e.path());
            }
        }
    }
    hay.sort();
    let taller = taller();
    for ruta in hay {
        let nombre = ruta
            .file_name()
            .expect("nombre")
            .to_string_lossy()
            .into_owned();
        let doc = taller.abrir(File::open(&ruta).expect("abrir"));
        let suya = doc.lectura(&nombre).esperar();
        if nombre.starts_with("invalid") {
            println!("  {}: {:?}", ruta.display(), suya.err());
            continue;
        }
        let Ok(Lectura::Enciclopedia(e)) = suya else {
            panic!("{}: {suya:?}", ruta.display());
        };
        println!(
            "{} «{}», {} artículos, por {}",
            ruta.display(),
            e.de.titulo,
            e.de.articulos,
            e.articulo.ruta
        );
        let mut destinos = Vec::new();
        for b in &e.articulo.libro.capitulos[0].bloques {
            let enlaces: Vec<_> = match b {
                Bloque::Parrafo(p) => p.enlaces.iter().collect(),
                Bloque::Tabla(f) => f.iter().flatten().flat_map(|c| &c.enlaces).collect(),
                _ => Vec::new(),
            };
            destinos.extend(enlaces.into_iter().filter_map(|e| match &e.destino {
                Destino::Articulo { ruta, .. } => Some(ruta.clone()),
                _ => None,
            }));
        }
        let (mut bien, mut laminas) = (0, 0);
        for d in destinos.iter().take(60) {
            let Ok(a) = doc.articulo(d, None).esperar() else {
                println!("  no se lee {d}");
                continue;
            };
            bien += 1;
            for r in a.libro.recursos.iter().take(2) {
                let que = Pintar::entera(0, 40, 40);
                let suya = doc
                    .lamina_de_articulo(&r.nombre, que, Urgencia::Ya)
                    .esperar();
                laminas += usize::from(suya.is_ok());
            }
        }
        println!(
            "  {} enlaces, {bien} leídos y {laminas} láminas",
            destinos.len()
        );
    }
}

fn un_pdf_se_lee_letra_a_letra() {
    let taller = taller();
    let doc = taller.abrir(muestra("papel.pdf"));
    let datos = doc.datos_pdf().esperar().expect("datos");
    assert_eq!(
        (datos.titulo.as_deref(), datos.autor.as_deref()),
        (Some("Papel"), Some("Ana"))
    );
    assert!(datos.se_copia);
    let indice: Vec<_> = datos
        .indice
        .iter()
        .map(|p| (p.titulo.as_str(), p.nivel, p.ir.map(|i| i.pagina)))
        .collect();
    assert_eq!(indice, [("Uno", 0, Some(0)), ("Dos", 1, Some(1))]);
    let p = doc.pagina_pdf(0, Urgencia::Ya).esperar().expect("texto");
    assert!(p.texto.starts_with("El faro de la mar"), "{:?}", p.texto);
    assert!(p.texto.contains("Segunda línea"));
    let caja = |letra: usize| p.letras[letra];
    // La primera letra está a 30 puntos de 300, y va de izquierda a derecha y arriba.
    assert!((caja(0)[0] - 0.1).abs() < 0.02, "{:?}", caja(0));
    assert!(caja(0)[1] > 0.05 && caja(0)[1] < 0.2);
    assert!(caja(3)[0] > caja(0)[0]);
    let segunda = p.texto.chars().position(|c| c == 'S').expect("está");
    assert!(caja(segunda)[1] > caja(0)[1] && (caja(segunda)[0] - 0.1).abs() < 0.02);
    // El de «file:» no sale.
    assert_eq!(p.enlaces.len(), 2);
    assert!(
        p.enlaces
            .iter()
            .any(|e| e.ir.is_some_and(|i| i.pagina == 1))
    );
    assert!(
        p.enlaces
            .iter()
            .any(|e| e.fuera.as_deref() == Some("https://ejemplo.org/"))
    );
    // En la girada, las letras bajan por la derecha.
    let g = doc.pagina_pdf(1, Urgencia::Ya).esperar().expect("girada");
    assert!(
        g.letras[0][0] > 0.8 && g.letras[2][1] > g.letras[0][1],
        "{:?}",
        g.letras
    );
    assert_eq!(
        doc.pagina_pdf(2, Urgencia::Ya).esperar(),
        Err(Fallo::NoEsta)
    );
}

fn un_pdf_con_clave() {
    let taller = taller();
    let doc = taller.abrir(muestra("papel-clave.pdf"));
    assert_eq!(doc.indice().esperar(), Err(Fallo::ConClave));
    assert_eq!(doc.clave("no").esperar(), Err(Fallo::ConClave));
    assert_eq!(doc.indice().esperar(), Err(Fallo::ConClave));
    doc.clave("ola").esperar().expect("es esa");
    assert_eq!(doc.indice().esperar().expect("abierto").paginas, 2);
    let p = doc.pagina_pdf(0, Urgencia::Ya).esperar().expect("texto");
    assert!(p.texto.starts_with("El faro"));
}

fn un_pdf_de_noche() {
    let taller = taller();
    let doc = taller.abrir(muestra("papel.pdf"));
    let l = doc
        .pintar_de_noche(Pintar::entera(0, 300, 400), Urgencia::Ya)
        .esperar()
        .expect("se pinta");
    let puntos = l.rgba().expect("se lee");
    assert_eq!(puntos[..4], [14, 20, 23, 255], "el papel");
    assert!(
        puntos
            .chunks(4)
            .any(|p| p[0] > 190 && p[1] > 190 && p[2] > 190),
        "la tinta"
    );
}

/// Sale con sus letras, que se buscan y se copian, y con sus imágenes.
fn un_xps_se_lee_como_un_pdf() {
    let mut foto = Vec::new();
    muestra("foto.png").read_to_end(&mut foto).expect("foto");
    let letra = std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf").expect("Georgia");
    let pagina = r##"<FixedPage Width="400" Height="400"><Path Data="M 0,200 L 400,200 400,400 0,400 Z"><Path.Fill>
        <ImageBrush ImageSource="/Resources/foto.png" Viewbox="0,0,10,10" Viewport="0,200,400,200" ViewboxUnits="Absolute" ViewportUnits="Absolute"/>
        </Path.Fill></Path><Glyphs Fill="#FF000000" FontUri="/Resources/letra.ttf" FontRenderingEmSize="40" OriginX="40" OriginY="80" UnicodeString="Bajamar"/></FixedPage>"##;
    let cosas: Vec<(&str, Vec<u8>, u32, u16)> = [
        (
            "_rels/.rels",
            br#"<Relationships><Relationship Type="http://schemas.openxps.org/oxps/v1.0/fixedrepresentation" Target="F.fdseq"/></Relationships>"#.to_vec(),
        ),
        ("F.fdseq", br#"<FixedDocumentSequence><DocumentReference Source="F.fdoc"/></FixedDocumentSequence>"#.to_vec()),
        ("F.fdoc", br#"<FixedDocument><PageContent Source="1.fpage"/><PageContent Source="1.fpage"/></FixedDocument>"#.to_vec()),
        ("1.fpage", pagina.as_bytes().to_vec()),
        ("Resources/foto.png", foto),
        ("Resources/letra.ttf", letra),
    ]
    .into_iter()
    .map(|(n, b)| {
        let mide = b.len() as u32;
        (n, b, mide, 0)
    })
    .collect();
    let bytes = hostiles::zip(&cosas);
    let taller = taller();
    let doc = taller.abrir_como(suelto(&bytes), "acta.oxps");
    let indice = doc.indice().esperar().expect("se abre");
    assert_eq!((indice.clase, indice.paginas), (Clase::Pdf, 2));
    let suya = doc
        .pagina_pdf(1, Urgencia::Ya)
        .esperar()
        .expect("la segunda");
    assert!(suya.texto.contains("Bajamar"), "{:?}", suya.texto);
    let hoja = doc
        .pintar(Pintar::entera(0, 300, 300), Urgencia::Ya)
        .esperar();
    let puntos = hoja.expect("se pinta").rgba().expect("se lee");
    let pintados = |filas: std::ops::Range<usize>| {
        puntos[filas.start * 1200..filas.end * 1200]
            .chunks(4)
            .filter(|p| p[0].min(p[1]).min(p[2]) < 245)
            .count()
    };
    assert!(pintados(0..100) > 200, "las letras");
    assert!(pintados(160..290) > 20_000, "la foto");
}

/// El programa se ejecuta en el proceso encerrado, y lo que sale tiene páginas y letras.
fn un_postscript_se_lee_como_un_pdf() {
    let taller = taller();
    for (nombre, paginas, dice) in [
        ("faro.eps", 1, "Faro de Vilan"),
        ("mareas.ps", 2, "Bajamar"),
    ] {
        let doc = taller.abrir(de_la_app(nombre));
        let indice = doc.indice().esperar().expect(nombre);
        assert_eq!(
            (indice.clase, indice.paginas),
            (Clase::Pdf, paginas),
            "{nombre}"
        );
        let suya = doc.pagina_pdf(paginas - 1, Urgencia::Ya).esperar();
        let suya = suya.expect(nombre);
        assert!(suya.texto.contains(dice), "{nombre}: {:?}", suya.texto);
    }
    let mandado = b"\x1b%-12345X@PJL ENTER LANGUAGE=POSTSCRIPT\n%!PS\n9 9 9 9 rectfill showpage\n\x1b%-12345X";
    for (b, clase) in [
        (&mandado[..], Clase::Pdf),
        (b"%!OPS-1.0\n9 9 9 9 rectfill showpage\n", Clase::Pdf),
        (b"%!TEX root = libro.tex\n\\section{La mar}\n", Clase::Otro),
    ] {
        let suyo = taller.abrir(suelto(b)).indice().esperar();
        assert_eq!(suyo.expect("se abre").clase, clase);
    }
    let sin_fin = taller.abrir(suelto(b"%!PS\n9 9 9 9 rectfill { } loop"));
    assert_eq!(sin_fin.indice().esperar().err(), Some(Fallo::Tarda));
    // El que se lo come todo sin pasar por la memoria del intérprete lo para la app. Con un tope menor que el suyo: con el Mac
    // muy cargado se le acabaría antes el tiempo, y aquí se mira la memoria.
    let limites = Limites {
        memoria: 800 << 20,
        ..Limites::default()
    };
    let justo = Taller::nuevo(Lanzador::este().expect("este programa"), limites);
    let gloton = justo.abrir(suelto(b"%!PS\n{ 0 0 1 1 rectfill } loop"));
    assert_eq!(gloton.indice().esperar().err(), Some(Fallo::Demasiado));
    let roto = taller.abrir(suelto(b"%!PS\nesto no es un programa"));
    assert_eq!(roto.indice().esperar().err(), Some(Fallo::Danado));
    // Si no se puede pero lleva su vista previa, se ve esa.
    let filas = format!("%{}\n", "F0".repeat(16)).repeat(128);
    let eps = format!(
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BeginPreview: 128 128 1 128\n{filas}%%EndPreview\nesto no es nada\n"
    );
    let con_previa = taller.abrir(suelto(eps.as_bytes()));
    assert_eq!(
        con_previa.indice().esperar().expect("se abre").clase,
        Clase::Otro
    );
    assert!(con_previa.previa(400).esperar().is_ok());
}

fn anotar_no_toca_el_original() {
    let antes = std::fs::read(ruta("papel.pdf")).expect("se lee");
    let taller = taller();
    let doc = taller.abrir(muestra("papel.pdf"));
    let p = doc.pagina_pdf(0, Urgencia::Ya).esperar().expect("texto");
    let marcas = [
        ComoMarca::Resaltar,
        ComoMarca::Subrayar,
        ComoMarca::Tachar,
        ComoMarca::Nota,
    ]
    .map(|como| MarcaPdf {
        pagina: 0,
        cajas: vec![p.letras[0], p.letras[1]],
        como,
        color: [1.0, 0.0, 0.0],
        nota: "Está bien".to_owned(),
    });
    let destino = suelto(b"");
    let copia = destino.try_clone().expect("se clona");
    doc.anotar_pdf(marcas.to_vec(), Default::default(), destino)
        .esperar()
        .expect("se guarda");
    assert_eq!(std::fs::read(ruta("papel.pdf")).expect("se lee"), antes);
    let mut hecho = Vec::new();
    let mut lee = &copia;
    std::io::Seek::rewind(&mut lee).expect("al principio");
    lee.read_to_end(&mut hecho).expect("se lee");
    assert!(hecho.starts_with(b"%PDF-"));
    for tipo in ["/Highlight", "/Underline", "/StrikeOut", "/Text"] {
        assert!(
            hecho.windows(tipo.len()).any(|v| v == tipo.as_bytes()),
            "{tipo}"
        );
    }
    let otro = taller.abrir(suelto(&hecho));
    let l = otro
        .pintar(Pintar::entera(0, 300, 400), Urgencia::Ya)
        .esperar()
        .expect("se ve");
    let puntos = l.rgba().expect("se lee");
    // El rojo del rotulador se ve; en el original no hay más que blanco y negro.
    assert!(
        puntos
            .chunks(4)
            .any(|p| p[0] > 180 && p[1] < 140 && p[2] < 140)
    );
    let p = otro.pagina_pdf(0, Urgencia::Ya).esperar().expect("texto");
    assert!(p.texto.starts_with("El faro"));
}

fn una_letra_se_ensena() {
    let taller = taller();
    let pide = |ancho, alto| Muestra {
        cual: 0,
        lineas: vec![
            Renglon {
                texto: "El pingüino Wenceslao".to_owned(),
                cuerpo: 40.0,
            },
            Renglon {
                texto: "0123456789 áéíóú ".repeat(20),
                cuerpo: 20.0,
            },
        ],
        tinta: [0.0, 0.0, 0.0],
        ancho,
        alto,
    };
    for nombre in ["Georgia.ttf", "Charter.ttc"] {
        let archivo = File::open(Path::new("/System/Library/Fonts/Supplemental").join(nombre));
        let doc = taller.abrir(archivo.expect("la trae macOS"));
        assert!(matches!(doc.lectura(nombre).esperar(), Ok(Lectura::Ficha(f)) if f.letra));
        let l = doc.muestra(pide(600, 300)).esperar().expect("se pinta");
        assert!(l.transparente());
        let puntos = l.rgba().expect("se lee");
        let tinta = |filas: std::ops::Range<usize>| {
            puntos[filas.start * 600 * 4..filas.end * 600 * 4]
                .chunks(4)
                .filter(|p| p[3] > 128)
                .count()
        };
        // Hay letra arriba, y el segundo renglón se parte y sigue debajo.
        assert!(
            tinta(0..60) > 500 && tinta(60..90) > 100 && tinta(90..150) > 100,
            "{nombre}"
        );
    }
    let doc = taller.abrir(suelto(b"\0\x01\0\0\0\x04 esto no es una letra"));
    assert!(doc.muestra(pide(100, 100)).esperar().is_err());
    let doc = taller.abrir(muestra("papel.pdf"));
    assert!(doc.muestra(pide(100, 100)).esperar().is_err());
}

fn lo_roto_falla_y_no_cuelga() {
    let taller = taller();
    let papel = std::fs::read(ruta("papel.pdf")).expect("se lee");
    let georgia = std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf").expect("está");
    let mut n = 0x9e37_79b9_u32;
    let mut azar = |hasta: usize| {
        n ^= n << 13;
        n ^= n >> 17;
        n ^= n << 5;
        n as usize % hasta
    };
    for vuelta in 0..60 {
        let mut b = if vuelta % 2 == 0 {
            papel.clone()
        } else {
            georgia.clone()
        };
        if vuelta % 5 == 0 {
            b.truncate(azar(b.len()));
        }
        for _ in 0..20 {
            if !b.is_empty() {
                let i = azar(b.len().min(4000));
                b[i] = azar(256) as u8;
            }
        }
        let doc = taller.abrir(suelto(&b));
        // Salga bien o mal, acaba y no se lleva a nadie por delante.
        let _ = doc.lectura("x.txt").esperar();
        let _ = doc.datos_pdf().esperar();
        let _ = doc.pagina_pdf(0, Urgencia::Ya).esperar();
        let _ = doc
            .muestra(Muestra {
                cual: 0,
                lineas: vec![Renglon {
                    texto: "Hola".into(),
                    cuerpo: 20.0,
                }],
                tinta: [0.0; 3],
                ancho: 100,
                alto: 40,
            })
            .esperar();
    }
    let doc = taller.abrir(muestra("papel.pdf"));
    assert!(doc.pagina_pdf(0, Urgencia::Ya).esperar().is_ok());
    // Un libro que se contiene a sí mismo mil veces.
    let hondo = "<div>".repeat(200_000);
    assert!(
        taller
            .abrir(suelto(hondo.as_bytes()))
            .lectura("x.html")
            .esperar()
            .is_err()
    );
}

fn una_capa_se_quita_con_su_tope() {
    let taller = taller();
    let quitar = |archivo: File, cual, maximo| {
        let hecho = suelto(b"");
        let bytes = taller
            .abrir(archivo)
            .desenvolver(cual, maximo, hecho.try_clone().expect("otro"))
            .esperar()?;
        let mut dentro = Vec::new();
        std::io::Seek::rewind(&mut &hecho).expect("volver");
        (&hecho).read_to_end(&mut dentro).expect("leer");
        assert_eq!(dentro.len() as u64, bytes);
        Ok::<_, Fallo>(dentro)
    };
    let texto = "Hola, ñandú.\n".repeat(5000).into_bytes();
    let brotli = quitar(muestra("hola.txt.br"), Envoltura::Brotli, 1 << 20);
    assert_eq!(brotli.expect("brotli"), texto);
    // Dos seguidos son uno.
    let lz4 = quitar(muestra("hola-dos-veces.lz4"), Envoltura::Lz4, 1 << 20);
    assert_eq!(lz4.expect("lz4"), [&texto[..], &texto].concat());
    let lzip = quitar(muestra("hola.tar.lz"), Envoltura::Lzip, 1 << 20).expect("lzip");
    assert_eq!(lzip.get(257..262), Some(&b"ustar"[..]));
    for (nombre, cual) in [
        ("hola.txt.br", Envoltura::Brotli),
        ("hola-dos-veces.lz4", Envoltura::Lz4),
        ("hola.tar.lz", Envoltura::Lzip),
    ] {
        assert_eq!(
            quitar(muestra(nombre), cual, 1000),
            Err(Fallo::Demasiado),
            "{nombre}"
        );
        // Cortado, o con otra cosa dentro.
        let mut entero = Vec::new();
        muestra(nombre).read_to_end(&mut entero).expect("leer");
        let medio = suelto(&entero[..entero.len() / 2 - 9]);
        assert!(quitar(medio, cual, 1 << 20).is_err(), "{nombre} cortado");
        assert!(
            quitar(suelto(&[0xA5; 4000]), cual, 1 << 20).is_err(),
            "{nombre} de mentira"
        );
    }
}

/// ¿Hay algo pintado, y no solo un color?
fn con_dibujo(l: &Lamina) -> bool {
    let puntos = l.rgba().expect("se copia");
    let primero = puntos[..4].to_vec();
    puntos
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[..] != primero[..])
}

fn lo_de_lectura_se_pinta_encerrado() {
    let taller = taller();
    for (nombre, clase) in [
        ("ria.kml", Clase::Svg),
        ("mapa-ruta.gpx", Clase::Svg),
        ("planta.dxf", Clase::Svg),
        ("testSVG.svgz", Clase::Svg),
        ("capas.xcf", Clase::Imagen),
        ("degradado.qoi", Clase::Imagen),
    ] {
        let doc = taller.abrir_como(de_la_app(nombre), nombre);
        assert_eq!(
            doc.indice().esperar().expect(nombre).clase,
            clase,
            "{nombre}"
        );
        let l = doc
            .pintar(Pintar::entera(0, 200, 140), Urgencia::Ya)
            .esperar()
            .expect(nombre);
        assert!(con_dibujo(&l), "{nombre}");
    }
    let vista = Mirada3d {
        giro: 0.6,
        alza: 0.4,
        cerca: 1.0,
        corre: [0.0; 2],
        ancho: 200,
        alto: 140,
        alambre: false,
        fina: false,
    };
    for nombre in [
        "caja.stl", "caja.obj", "caja.off", "caja.ply", "caja.3mf", "caja.glb", "caja.3ds",
    ] {
        let doc = taller.abrir_como(de_la_app(nombre), nombre);
        assert_eq!(
            doc.indice().esperar().expect(nombre).clase,
            Clase::Malla,
            "{nombre}"
        );
        let datos = doc.datos_malla().esperar().expect(nombre);
        assert_eq!(
            (datos.triangulos, datos.mide),
            (12, [30.0, 20.0, 10.0]),
            "{nombre}"
        );
        assert!(
            con_dibujo(&doc.pintar_malla(vista).esperar().expect(nombre)),
            "{nombre}"
        );
    }
    // Una postura que no es un número, o una lámina enorme, no llega a pintarse.
    let doc = taller.abrir_como(de_la_app("caja.stl"), "caja.stl");
    for mala in [
        Mirada3d {
            cerca: f32::NAN,
            ..vista
        },
        Mirada3d {
            ancho: 60_000,
            alto: 60_000,
            ..vista
        },
    ] {
        assert_eq!(
            doc.pintar_malla(mala).esperar().err(),
            Some(Fallo::Demasiado)
        );
    }
}

fn un_word_de_los_de_antes_se_lee() {
    let doc = taller().abrir_como(de_la_app("testWORD6.doc"), "testWORD6.doc");
    let Lectura::Libro(l) = doc.lectura("testWORD6.doc").esperar().expect("se lee") else {
        panic!("no es un documento");
    };
    let bloques = l.capitulos.iter().flat_map(|c| &c.bloques);
    let texto: String = bloques.filter_map(|b| b.texto()).collect();
    assert!(
        texto.contains("The quick brown fox jumps over the lazy dog"),
        "{texto}"
    );
}

fn de_lo_que_no_se_lee_se_cuenta_algo() {
    let taller = taller();
    let doc = taller.abrir_como(de_la_app("testDWG2010.dwg"), "testDWG2010.dwg");
    assert_eq!(
        doc.lectura("a.dwg").esperar().err(),
        Some(Fallo::Desconocido)
    );
    let Lectura::Ficha(f) = doc.que_lleva().esperar().expect("siempre sale") else {
        panic!("no es una ficha");
    };
    assert_eq!(f.tipo, "Plano de AutoCAD");
    let l = doc.previa(300).esperar().expect("la lleva dentro");
    assert!(l.mide().0 <= 300 && con_dibujo(&l));
    let vacio = taller.abrir_como(suelto(b""), "nada.dwg");
    let Lectura::Ficha(f) = vacio.que_lleva().esperar().expect("también") else {
        panic!("no es una ficha");
    };
    assert_eq!(f.tipo, "Archivo vacío");
}

fn lo_largo_va_por_partes() {
    let todo: String = (0..600_000).map(|n| format!("renglón {n}\n")).collect();
    let doc = taller().abrir_como(suelto(todo.as_bytes()), "largo.log");
    let una = doc
        .tramo("largo.log", 1, None)
        .esperar()
        .expect("la segunda");
    let Lectura::Texto(t) = &una.lectura else {
        panic!("no es texto");
    };
    assert!(una.partes > 1 && t.contenido.starts_with(&format!("renglón {}\n", una.antes)));
    let con = |que: &str| doc.tramo("largo.log", 0, Some(que.to_owned())).esperar();
    assert_eq!(con("RENGLÓN 599999").expect("está").cual + 1, una.partes);
    assert_eq!(con("marea").err(), Some(Fallo::NoEsta));
}

/// La toca el proceso encerrado, también un MIDI, que necesita los instrumentos del Mac.
fn la_musica_escrita_se_toca() {
    let taller = taller();
    let suya = |nombre: &str| {
        let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../undaload-melodia/tests/muestras");
        File::open(ruta.join(nombre)).expect(nombre)
    };
    for (archivo, nombre, pistas, dura) in [
        (de_la_app("faro.mod"), "faro.mod", 1, 5.0..10.0),
        (suya("faro.nsfe"), "faro.nsfe", 2, 2.0..3.0),
        (suya("faro.kar"), "faro.kar", 1, 6.5..11.6),
        (suya("faro.med"), "faro.med", 2, 7.0..8.5),
        (suya("faro.sndh"), "faro.sndh", 2, 1.9..2.1),
        (suya("faro.2sf"), "faro.2sf", 1, 2.4..2.6),
    ] {
        let doc = taller.abrir_como(archivo, nombre);
        let cartel = doc.cartel(nombre).esperar().expect(nombre);
        assert_eq!(cartel.pistas.len(), pistas, "{nombre}");
        let sale = suelto(b"");
        let otra = sale.try_clone().expect("otra vez");
        let segundos = doc.tocar(nombre, 0, otra, Urgencia::Ya).esperar();
        let segundos = segundos.unwrap_or_else(|e| panic!("{nombre}: {e}"));
        assert!(dura.contains(&segundos), "{nombre}: {segundos}");
        // Lo que sale es una canción como otra cualquiera, con sus etiquetas.
        let e = taller
            .abrir_como(sale, "a.flac")
            .cancion(Urgencia::Ya)
            .esperar()
            .expect("flac");
        assert!((e.duracion - segundos).abs() < 0.1, "{nombre}: {e:?}");
        if nombre == "faro.kar" {
            assert_eq!(e.titulo.as_deref(), Some("Marea"));
            assert!(e.letra.is_some_and(|l| l.contains("[00:02.00]Vilán")));
        }
    }
    // Los sonidos de esta van en otro archivo: sin él, se dice cuál le falta.
    let nombre = "marea.minipsf";
    let sola = taller.abrir_como(suya(nombre), nombre);
    let hecho = sola.tocar(nombre, 0, suelto(b""), Urgencia::Ya).esperar();
    assert_eq!(hecho, Err(Fallo::FaltaOtro));
    let Lectura::Ficha(f) = sola.que_lleva().esperar().expect("ficha") else {
        panic!("no es una ficha");
    };
    assert!(
        f.datos
            .iter()
            .any(|d| d.nombre == "Necesita" && d.valor == "faro.psflib"),
        "{f:?}"
    );
    let sonidos = (suya("faro.psflib"), "faro.psflib".to_owned());
    let doc = taller.abrir_con(suya(nombre), nombre, vec![sonidos]);
    let hecho = doc.tocar(nombre, 0, suelto(b""), Urgencia::Ya).esperar();
    assert_eq!(hecho, Ok(2.0));
    // Con varios al lado, coge el que pide.
    let nombre = "marea.minigsf";
    let al_lado = ["faro.psflib", "faro.ncsflib", "faro.gsflib"].map(|n| (suya(n), n.to_owned()));
    let doc = taller.abrir_con(suya(nombre), nombre, al_lado.into());
    let hecho = doc.tocar(nombre, 0, suelto(b""), Urgencia::Ya).esperar();
    assert_eq!(hecho, Ok(2.5));
    // Un texto que empieza como un BMP es un texto.
    let doc = taller.abrir_como(suelto(b"BMW to Make Hybrid Sports Cars"), "a.txt");
    assert_eq!(doc.indice().esperar().expect("se abre").clase, Clase::Otro);
    // Lo que no lo es no se toca.
    let doc = taller.abrir_como(suelto(b"nada que ver"), "a.nsf");
    assert_eq!(doc.cartel("a.nsf").esperar(), Err(Fallo::Desconocido));
}

fn macos_prepara_la_escena_y_en_pruebas_nada_mas() {
    let lanzador = Lanzador::este().expect("este programa");
    let taller = taller();
    let hecha = vista_previa(&lanzador, &de_la_app("caja.usda"), "caja.usda").expect("escena");
    let doc = taller.abrir_como(hecha, "previa.obj");
    assert_eq!(doc.indice().esperar().expect("OBJ").clase, Clase::Malla);
    // Con `qlmanage` no se prueba nada solo: ni con lo que no conoce ni con lo que sí.
    for nombre in ["raro.bathy", "testPPT.ppt"] {
        let no = vista_previa(&lanzador, &suelto(b"nada de nada"), nombre);
        assert_eq!(no.err(), Some(Fallo::Desconocido), "{nombre}");
    }
    // No queda nada de lo que se copió.
    let suyas = format!("undaload-previa-{}-", std::process::id());
    let quedan = std::fs::read_dir(std::env::temp_dir())
        .expect("temporal")
        .flatten();
    assert_eq!(
        quedan
            .filter(|e| e.file_name().to_string_lossy().starts_with(&suyas))
            .count(),
        0
    );
}

/// Una página que llama fuera de todas las maneras, a un oyente de este Mac: no le llega nada. Se prueba el paso a PDF
/// a solas y sin la regla que va escrita en la página, para que la de WebKit tenga que bastar.
fn la_pagina_pasa_a_pdf_sin_salir_a_la_red() {
    let oyente = std::net::TcpListener::bind("127.0.0.1:0").expect("oyente");
    let puerto = oyente.local_addr().expect("puerto").port();
    let oido = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let apunta = std::sync::Arc::clone(&oido);
    std::thread::spawn(move || {
        for toma in oyente.incoming().flatten() {
            let mut b = [0; 200];
            let n = (&toma).read(&mut b).unwrap_or(0);
            apunta
                .lock()
                .expect("cerrojo")
                .push(String::from_utf8_lossy(&b[..n]).into_owned());
        }
    });
    // Se le oye: si no, que no llegue nada no diría nada.
    let mut control = std::net::TcpStream::connect(("127.0.0.1", puerto)).expect("control");
    control.write_all(b"control").expect("control");
    drop(control);
    let base = std::env::temp_dir().join(format!("undaload-canario-{}", std::process::id()));
    let (hecho, reglas) = (base.join("hecho"), base.join("reglas"));
    std::fs::create_dir_all(&hecho).expect("carpeta");
    std::fs::create_dir_all(&reglas).expect("carpeta");
    let u = format!("http://127.0.0.1:{puerto}");
    let pagina = format!(
        "<html><head><meta http-equiv=refresh content=\"0;url={u}/salto\"><link rel=stylesheet href=\"{u}/hoja.css\">\
         <style>@import url({u}/dentro.css); body {{ background: url({u}/fondo.png) }}</style></head>\
         <body><p>Hola</p><img src=\"{u}/foto.png\"><iframe src=\"{u}/marco\"></iframe><object data=\"{u}/cosa\"></object>\
         <video src=\"{u}/video.mp4\" autoplay></video><script>fetch(\"{u}/guion\"); document.body.innerHTML = '';</script></body></html>"
    );
    std::fs::write(hecho.join("Preview.html"), pagina).expect("página");
    let fin = std::process::Command::new(std::env::current_exe().expect("este"))
        .args(["--previa", "pdf"])
        .args([&hecho, &reglas])
        .status()
        .expect("arranca");
    std::thread::sleep(std::time::Duration::from_millis(400));
    let oido = oido.lock().expect("cerrojo").clone();
    let _ = std::fs::remove_dir_all(base);
    // Y no es que no llegara a imprimirla.
    assert!(fin.success(), "{fin}");
    assert_eq!(oido, ["control"]);
}

/// Lo que ve macOS en una imagen es lo mismo dentro y fuera de la caja, y al acabar no se queda nada abierto.
fn una_imagen_se_mira_igual_en_otro_proceso() {
    const LADO: usize = 256;
    let dibujo = |dentro: [u8; 3]| -> Vec<u8> {
        (0..LADO * LADO)
            .flat_map(|i| {
                let (x, y) = ((i % LADO) as f32 - 128.0, (i / LADO) as f32 - 128.0);
                let [r, g, b] = if x.hypot(y) < 70.0 {
                    dentro
                } else {
                    [205, 222, 238]
                };
                [r, g, b, 255]
            })
            .collect()
    };
    let una = dibujo([196, 60, 40]);
    let aqui = undaload_taller::mirar(LADO, LADO, &una);
    let cosas = undaload_taller::que_se_ve(LADO, LADO, &una);
    assert!(!undaload_taller::hay_otro_proceso(), "nadie lo ha pedido");
    undaload_taller::en_otro_proceso();
    let alli = undaload_taller::mirar(LADO, LADO, &una);
    assert!(undaload_taller::hay_otro_proceso(), "se ha mirado aquí");
    assert_eq!(
        (&aqui.caras, &aqui.letras, &aqui.llama, &aqui.figura),
        (&alli.caras, &alli.letras, &alli.llama, &alli.figura)
    );
    assert!(!alli.llama.is_empty(), "no ha visto nada");
    // Otra, por el mismo proceso.
    let _ = undaload_taller::mirar(LADO, LADO, &dibujo([30, 90, 60]));
    assert_eq!(undaload_taller::que_se_ve(LADO, LADO, &una), cosas);
    let empieza = Instant::now();
    while undaload_taller::hay_otro_proceso() {
        assert!(empieza.elapsed().as_secs() < 30, "no se cierra");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Los de LibreOffice y los de Visio, cada página con su medida, su color y su texto, que se busca y se copia.
fn los_dibujos_y_diagramas_salen_con_su_texto() {
    let caja = |texto: &str| {
        format!(
            r#"<draw:page draw:master-page-name="m"><draw:rect draw:style-name="r" svg:x="2cm" svg:y="2cm" svg:width="6cm" svg:height="4cm"><text:p>{texto}</text:p></draw:rect></draw:page>"#
        )
    };
    let odg = format!(
        r##"<office:document office:mimetype="application/vnd.oasis.opendocument.graphics"><office:automatic-styles><style:page-layout style:name="p"><style:page-layout-properties fo:page-width="10cm" fo:page-height="10cm"/></style:page-layout><style:style style:name="r" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#2060c0" draw:stroke="none"/></style:style></office:automatic-styles><office:master-styles><style:master-page style:name="m" style:page-layout-name="p"/></office:master-styles><office:body><office:drawing>{}{}</office:drawing></office:body></office:document>"##,
        caja("Pleamar"),
        caja("Bajamar")
    );
    let celda = |n: &str, v: &str| format!("<Cell N='{n}' V='{v}'/>");
    let figura = [
        ("PinX", "2"),
        ("PinY", "2"),
        ("Width", "2.4"),
        ("Height", "1.6"),
        ("FillForegnd", "#2060c0"),
    ]
    .map(|(n, v)| celda(n, v))
    .concat();
    let puntos = [
        ("MoveTo", "0", "0"),
        ("LineTo", "2.4", "0"),
        ("LineTo", "2.4", "1.6"),
        ("LineTo", "0", "1.6"),
        ("LineTo", "0", "0"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (t, x, y))| {
        format!(
            "<Row T='{t}' IX='{}'>{}{}</Row>",
            i + 1,
            celda("X", x),
            celda("Y", y)
        )
    })
    .collect::<String>();
    let pagina = |texto: &str| {
        format!(
            "<PageContents><Shapes><Shape ID='1'>{figura}<Section N='Geometry' IX='0'>{puntos}</Section><Text>{texto}</Text></Shape></Shapes></PageContents>"
        )
    };
    let hoja = |i: u8| {
        format!(
            "<Page ID='{i}'><PageSheet>{}{}</PageSheet><Rel r:id='r{i}'/></Page>",
            celda("PageWidth", "4"),
            celda("PageHeight", "4")
        )
    };
    let visio: Vec<(&str, Vec<u8>, u32, u16)> = [
        ("visio/pages/pages.xml", format!("<Pages>{}{}</Pages>", hoja(1), hoja(2))),
        ("visio/pages/_rels/pages.xml.rels", "<Relationships><Relationship Id='r1' Target='page1.xml'/><Relationship Id='r2' Target='page2.xml'/></Relationships>".to_owned()),
        ("visio/pages/page1.xml", pagina("Pleamar")),
        ("visio/pages/page2.xml", pagina("Bajamar")),
    ]
    .into_iter()
    .map(|(n, t)| (n, t.clone().into_bytes(), t.len() as u32, 0))
    .collect();
    let taller = taller();
    for (nombre, bytes) in [
        ("plano.fodg", odg.into_bytes()),
        ("red.vsdx", hostiles::zip(&visio)),
    ] {
        let doc = taller.abrir_como(suelto(&bytes), nombre);
        let indice = doc.indice().esperar().expect(nombre);
        assert_eq!((indice.clase, indice.paginas), (Clase::Pdf, 2), "{nombre}");
        let suya = doc.pagina_pdf(1, Urgencia::Ya).esperar().expect(nombre);
        assert!(suya.texto.contains("Bajamar"), "{nombre}: {:?}", suya.texto);
        let hoja = doc
            .pintar(Pintar::entera(0, 100, 100), Urgencia::Ya)
            .esperar();
        let puntos = hoja.expect(nombre).rgba().expect("se lee");
        let azules = puntos.chunks(4).filter(|p| p[2] > 150 && p[0] < 90).count();
        assert!((1_500..3_200).contains(&azules), "{nombre}: {azules}");
        // A medias, o con otra cosa dentro, no se cuelga ni se da por bueno.
        let roto = taller.abrir_como(suelto(&bytes[..bytes.len() / 2]), nombre);
        assert!(roto.indice().esperar().is_err(), "{nombre}, a medias");
    }
}
