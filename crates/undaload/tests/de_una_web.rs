//! Lo que sirve una web y no es una página, leído para el asistente de punta a punta: con el proceso encerrado de verdad y,
//! si está escaneado, con el reconocimiento de letras de macOS.
//!
//! Va sin el armazón de pruebas, porque los procesos que leen son este mismo programa.

use undaload_encierro as _;

use std::io::Write as _;

use undaload_engines::taller::{Lanzador, Limites, ParaLeer, Pintar, Taller, Urgencia, leer_texto};
use undaload_ui::visor::documento::de_fuera::{DeUnaWeb, Sacado, de_una_web};

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    asincrono.block_on(async {
        // No dependen unas de otras, y la escaneada tarda.
        tokio::join!(
            un_pdf_y_una_hoja(),
            lo_escaneado_tambien(),
            lo_que_no_se_lee_se_dice()
        );
    });
    println!("test de_una_web ... ok");
}

fn muestra(nombre: &str) -> Vec<u8> {
    let aqui = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/muestras/");
    std::fs::read(format!("{aqui}{nombre}")).expect(nombre)
}

async fn leer(cuerpo: Vec<u8>, tipo: &str, direccion: &str, que: &str) -> Result<Sacado, String> {
    let de = DeUnaWeb {
        cuerpo,
        direccion: direccion.to_owned(),
        tipo: Some(tipo.to_owned()),
        disposicion: None,
    };
    let este = Lanzador::este().expect("este programa");
    de_una_web(de, que.to_owned(), Some(4_000), Some(este)).await
}

async fn un_pdf_y_una_hoja() {
    let pdf = muestra("documento-muestra.pdf");
    let s = leer(pdf, "application/pdf", "https://a.example/ver?id=3", "")
        .await
        .expect("el PDF");
    let dicho = s.seguido(4_000);
    assert!(dicho.starts_with("[página 1] "), "{dicho}");
    assert_eq!(s.falta(), None);

    let mut csv = String::from("Puerto,Pleamar\n");
    for i in 1..400 {
        csv += &format!("Puerto {i},{}:30\n", i % 24);
    }
    csv += "Ribadeo,9:15\n";
    let s = leer(
        csv.into_bytes(),
        "text/csv",
        "https://a.example/mareas",
        "pleamar de Ribadeo",
    )
    .await
    .expect("la hoja");
    let dicho = s.seguido(4_000);
    assert!(dicho.contains("Puerto: Ribadeo · Pleamar: 9:15"), "{dicho}");
    assert!(dicho.contains("fila "), "{dicho}");
}

/// La misma página, hecha foto dentro de otro PDF: no trae ni una letra, y se leen.
async fn lo_escaneado_tambien() {
    let foto = tokio::task::spawn_blocking(|| {
        // La primera vez que un programa lee letras, macOS le prepara el modelo. Con el Mac ocupado puede pasar del plazo, y
        // eso no es lo que se mira aquí.
        let blanca = vec![255; 64 * 64 * 3];
        let una = ParaLeer {
            ancho: 64,
            alto: 64,
            rgb: &blanca,
        };
        assert!((0..3).any(|_| leer_texto(una).is_ok()), "no lee letras");
        let taller = Taller::nuevo(Lanzador::este().expect("este"), Limites::default());
        let ruta = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/muestras/documento-muestra.pdf"
        );
        let doc = taller.abrir_como(std::fs::File::open(ruta).expect("está"), "documento.pdf");
        let trae = doc
            .pagina_pdf(0, Urgencia::Ya)
            .esperar()
            .expect("su texto")
            .texto;
        let l = doc
            .pintar(Pintar::entera(0, 1240, 1754), Urgencia::Ya)
            .esperar()
            .expect("se pinta");
        let (ancho, alto) = l.mide();
        let rgb: Vec<u8> = l
            .rgba()
            .expect("se lee")
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        (trae, ancho, alto, rgb)
    });
    let (trae, ancho, alto, rgb) = foto.await.expect("va");
    let s = leer(
        en_foto(ancho, alto, &rgb),
        "application/pdf",
        "https://a.example/acta.pdf",
        "",
    )
    .await
    .expect("se lee");
    let dicho = s.seguido(4_000).to_lowercase();
    assert!(dicho.starts_with("[página 1] "), "{dicho}");
    // Reconocer letras no es exacto: con que estén casi todas las palabras largas, se ha leído.
    let palabras: Vec<String> = trae
        .split(|c: char| !c.is_alphabetic())
        .filter(|p| p.chars().count() > 4)
        .take(20)
        .map(str::to_lowercase)
        .collect();
    let estan = palabras
        .iter()
        .filter(|p| dicho.contains(p.as_str()))
        .count();
    assert!(
        !palabras.is_empty() && estan * 10 >= palabras.len() * 8,
        "{estan} de {palabras:?}: {dicho}"
    );
}

/// Un PDF de una página que solo lleva una foto.
fn en_foto(ancho: u32, alto: u32, rgb: &[u8]) -> Vec<u8> {
    let pinta = "q 595 0 0 842 0 0 cm /F Do Q";
    let objetos = [
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</XObject<</F 5 0 R>>>>/Contents 4 0 R>>".to_vec(),
        format!("<</Length {}>>stream\n{pinta}\nendstream", pinta.len()).into_bytes(),
        [
            format!(
                "<</Type/XObject/Subtype/Image/Width {ancho}/Height {alto}/ColorSpace/DeviceRGB/BitsPerComponent 8/Length {}>>stream\n",
                rgb.len()
            )
            .into_bytes(),
            rgb.to_vec(),
            b"\nendstream".to_vec(),
        ]
        .concat(),
    ];
    let mut b = b"%PDF-1.4\n".to_vec();
    let mut sitios = Vec::new();
    for (i, o) in objetos.iter().enumerate() {
        sitios.push(b.len());
        write!(b, "{} 0 obj", i + 1).expect("en memoria");
        b.extend(o);
        b.extend(b"endobj\n");
    }
    let indice = b.len();
    write!(b, "xref\n0 6\n0000000000 65535 f \n").expect("en memoria");
    for s in sitios {
        writeln!(b, "{s:010} 00000 n ").expect("en memoria");
    }
    write!(
        b,
        "trailer<</Size 6/Root 1 0 R>>\nstartxref\n{indice}\n%%EOF"
    )
    .expect("en memoria");
    b
}

async fn lo_que_no_se_lee_se_dice() {
    let roto = b"%PDF-1.4\nno sigue".to_vec();
    assert!(
        leer(roto, "application/pdf", "https://a.example/a.pdf", "")
            .await
            .is_err()
    );
    // Una página que dice ser un PDF no pasa por texto suyo.
    let otra = b"<html><p>Haz esto".to_vec();
    let s = leer(otra, "application/pdf", "https://a.example/a.pdf", "").await;
    assert!(
        s.is_err() || !s.expect("algo").seguido(900).contains("[página"),
        "no tiene páginas"
    );
}
