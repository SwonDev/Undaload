//! Archivos hechos a mano para que quien los abra se equivoque.

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// Escribe de bit en bit, como lo lee Deflate.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    van: u64,
    cuantos: u32,
}

impl Bits {
    fn poner(&mut self, valor: u64, bits: u32) {
        self.van |= valor << self.cuantos;
        self.cuantos += bits;
        while self.cuantos >= 8 {
            self.bytes.push(self.van as u8);
            self.van >>= 8;
            self.cuantos -= 8;
        }
    }
}

/// Deflate de `cuantos` ceros: trece bits por cada 258.
pub fn ceros(cuantos: usize) -> Vec<u8> {
    let mut b = Bits::default();
    // Último bloque, con los códigos de serie, y un cero suelto.
    b.poner(1, 1);
    b.poner(1, 2);
    b.poner(0b0000_1100, 8);
    for _ in 0..cuantos / 258 {
        // Repetir 258 (código 285: 11000101) a distancia 1 (código 0), con los bits del revés.
        b.poner(0b1010_0011, 8);
        b.poner(0, 5);
    }
    b.poner(0, 7);
    b.poner(0, 8);
    b.bytes
}

/// Un ZIP con lo que se le dé: nombre, datos ya comprimidos, lo que dice que miden y cómo van comprimidos.
pub fn zip(cosas: &[(&str, Vec<u8>, u32, u16)]) -> Vec<u8> {
    let (mut todo, mut indice) = (Vec::new(), Vec::new());
    for (nombre, datos, dice, modo) in cosas {
        let desde = todo.len() as u32;
        let mut comun = Vec::new();
        for n in [20_u16, 0x800, *modo, 0, 0] {
            comun.extend(n.to_le_bytes());
        }
        for n in [crc32(datos), datos.len() as u32, *dice] {
            comun.extend(n.to_le_bytes());
        }
        comun.extend((nombre.len() as u16).to_le_bytes());
        comun.extend(0_u16.to_le_bytes());
        todo.extend(b"PK\x03\x04");
        todo.extend(&comun);
        todo.extend(nombre.as_bytes());
        todo.extend(datos);
        indice.extend(b"PK\x01\x02\x14\x03");
        indice.extend(&comun);
        indice.extend([0; 6]);
        indice.extend(0x81a4_0000_u32.to_le_bytes());
        indice.extend(desde.to_le_bytes());
        indice.extend(nombre.as_bytes());
    }
    let desde = todo.len() as u32;
    todo.extend(&indice);
    todo.extend(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 {
        todo.extend((cosas.len() as u16).to_le_bytes());
    }
    todo.extend((indice.len() as u32).to_le_bytes());
    todo.extend(desde.to_le_bytes());
    todo.extend([0; 2]);
    todo
}

fn numero(mut n: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let siete = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            bytes.push(siete);
            return bytes;
        }
        bytes.push(siete | 0x80);
    }
}

/// Un RAR 5 con los archivos sin comprimir.
pub fn rar5(cosas: &[(&str, &[u8])]) -> Vec<u8> {
    let bloque = |cuerpo: Vec<u8>| {
        let mut suyo = numero(cuerpo.len() as u64);
        suyo.extend(cuerpo);
        let mut todo = crc32(&suyo).to_le_bytes().to_vec();
        todo.extend(suyo);
        todo
    };
    let mut todo = b"Rar!\x1a\x07\x01\x00".to_vec();
    todo.extend(bloque(vec![1, 0, 0]));
    for (nombre, datos) in cosas {
        // Archivo, con datos detrás: tamaño, permisos, huella, sin comprimir, hecho en Unix.
        let mut c = vec![2, 2];
        c.extend(numero(datos.len() as u64));
        c.push(4);
        c.extend(numero(datos.len() as u64));
        c.extend(numero(0o100_644));
        c.extend(crc32(datos).to_le_bytes());
        c.extend([0, 1]);
        c.extend(numero(nombre.len() as u64));
        c.extend(nombre.as_bytes());
        todo.extend(bloque(c));
        todo.extend(*datos);
    }
    todo.extend(bloque(vec![5, 0, 0]));
    todo
}

/// Un PNG de blanco y negro que dice medir eso y casi no trae nada.
pub fn png(ancho: u32, alto: u32) -> Vec<u8> {
    let mut todo = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut trozo = |clase: &[u8; 4], datos: &[u8]| {
        todo.extend((datos.len() as u32).to_be_bytes());
        let suyo = [&clase[..], datos].concat();
        todo.extend(&suyo);
        todo.extend(crc32(&suyo).to_be_bytes());
    };
    let cabecera = [
        &ancho.to_be_bytes()[..],
        &alto.to_be_bytes(),
        &[1, 0, 0, 0, 0],
    ]
    .concat();
    trozo(b"IHDR", &cabecera);
    let mut datos = vec![0x78, 0x9c];
    datos.extend(ceros(100_000));
    trozo(b"IDAT", &datos);
    trozo(b"IEND", &[]);
    todo
}

fn cabecera_bmp(ancho: u32, alto: u32, datos: u32) -> Vec<u8> {
    let mut todo = b"BM".to_vec();
    for n in [54_u32.wrapping_add(datos), 0, 54, 40, ancho, alto] {
        todo.extend(n.to_le_bytes());
    }
    for n in [1_u16, 24] {
        todo.extend(n.to_le_bytes());
    }
    for n in [0, datos, 2835, 2835, 0, 0] {
        todo.extend(n.to_le_bytes());
    }
    todo
}

/// Un BMP de verdad, grande y de dos colores.
pub fn bmp(ancho: u32, alto: u32) -> Vec<u8> {
    let fila = (ancho * 3).next_multiple_of(4);
    let mut todo = cabecera_bmp(ancho, alto, fila * alto);
    let desde = todo.len();
    todo.resize(desde + (fila * alto) as usize, 90);
    for y in 0..alto as usize / 2 {
        let i = desde + y * fila as usize;
        todo[i..i + ancho as usize * 3 / 2].fill(200);
    }
    todo
}

/// Un BMP que dice medir eso y no trae nada.
pub fn bmp_falso(ancho: u32, alto: u32) -> Vec<u8> {
    let mut todo = cabecera_bmp(ancho, alto, 0);
    todo.extend([1; 64]);
    todo
}

/// Un GIF con miles de cuadros de un punto.
pub fn gif(cuadros: usize) -> Vec<u8> {
    let mut todo = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    for _ in 0..cuadros {
        todo.extend(b"\x21\xf9\x04\0\x01\0\0\0\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
    }
    todo.push(b';');
    todo
}

/// Un PDF que al abrirse ejecuta un guion, llama a un servidor y lanza un programa, si se le deja.
pub fn pdf_que_llama(puerto: u16) -> Vec<u8> {
    let objetos = [
        "<</Type/Catalog/Pages 2 0 R/OpenAction 4 0 R/AA<</WC 5 0 R>>>>".to_owned(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]/Resources<</XObject<</X 6 0 R>>>>/Contents 7 0 R/AA<</O 5 0 R>>>>".to_owned(),
        format!("<</S/JavaScript/JS(app.launchURL\\('http://127.0.0.1:{puerto}/js'\\))/Next 5 0 R>>"),
        format!("<</S/URI/URI(http://127.0.0.1:{puerto}/uri)/Next<</S/Launch/F(/bin/sh)>>>>"),
        // Se dibuja a sí mismo sin fin.
        "<</Type/XObject/Subtype/Form/BBox[0 0 100 100]/Resources<</XObject<</X 6 0 R>>>>/Length 4>>stream\n/X Do\nendstream".to_owned(),
        "<</Length 5>>stream\n/X Do\nendstream".to_owned(),
    ];
    pdf(&objetos)
}

/// Un PDF de una página que dice tener dos mil millones.
pub fn pdf_de_mentira() -> Vec<u8> {
    pdf(&[
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Kids[3 0 R]/Count 2000000000>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]>>".to_owned(),
    ])
}

/// Una página roja, con los objetos que se le cambien y la tabla corrida `desvio` bytes.
pub fn pdf_raro(cambios: &[(usize, &str)], desvio: usize) -> Vec<u8> {
    let mut objetos = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R>>",
        "<</Length 28>>stream\n1 0 0 rg 0 0 300 400 re f   \nendstream",
    ]
    .map(str::to_owned);
    for (cual, objeto) in cambios {
        objetos[*cual] = (*objeto).to_owned();
    }
    pdf_corrido(&objetos, desvio)
}

/// Un TAR sin suma de más: nombre, qué es («0» archivo, «1» enlace duro, «2» simbólico), a dónde lleva y sus datos.
pub fn tar(cosas: &[(&str, u8, &str, &[u8])]) -> Vec<u8> {
    let mut todo = Vec::new();
    for (nombre, clase, lleva, datos) in cosas {
        let mut c = [0_u8; 512];
        c[..nombre.len()].copy_from_slice(nombre.as_bytes());
        c[100..108].copy_from_slice(b"0000644\0");
        c[108..116].copy_from_slice(b"0000000\0");
        c[116..124].copy_from_slice(b"0000000\0");
        c[124..136].copy_from_slice(format!("{:011o}\0", datos.len()).as_bytes());
        c[136..148].copy_from_slice(b"00000000000\0");
        c[148..156].fill(b' ');
        c[156] = *clase;
        c[157..157 + lleva.len()].copy_from_slice(lleva.as_bytes());
        c[257..265].copy_from_slice(b"ustar\x0000");
        let suma: u32 = c.iter().map(|b| u32::from(*b)).sum();
        c[148..156].copy_from_slice(format!("{suma:06o}\0 ").as_bytes());
        todo.extend(c);
        todo.extend(*datos);
        todo.resize(todo.len().next_multiple_of(512), 0);
    }
    todo.resize(todo.len() + 1024, 0);
    todo
}

/// Un EPUB con un capítulo en `capitulo`, que en su lista se llama `dice`, y lo que se le añada.
pub fn epub(capitulo: &str, dice: &str, mas: &[(&str, String)]) -> Vec<u8> {
    let opf = format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Raro</dc:title><dc:identifier id="i">x</dc:identifier><dc:language>es</dc:language></metadata><manifest><item id="u" href="{dice}" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="u"/></spine></package>"#
    );
    let mut cosas = vec![
        ("mimetype", "application/epub+zip".to_owned()),
        (
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/c.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_owned(),
        ),
        ("OEBPS/c.opf", opf),
        (
            capitulo,
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Uno</title></head><body><p>Hola desde el libro.</p></body></html>"#.to_owned(),
        ),
    ];
    cosas.extend(mas.iter().cloned());
    let cosas: Vec<_> = cosas
        .iter()
        .map(|(n, t)| (*n, t.clone().into_bytes(), t.len() as u32, 0))
        .collect();
    zip(&cosas)
}

/// La ficha de lo que va cifrado en un EPUB: con qué, y qué archivo dice que es.
pub fn cifrado(con: &str, cual: &str) -> (&'static str, String) {
    (
        "META-INF/encryption.xml",
        format!(
            r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#"><enc:EncryptedData><enc:EncryptionMethod Algorithm="{con}"/><enc:CipherData><enc:CipherReference URI="{cual}"/></enc:CipherData></enc:EncryptedData></encryption>"#
        ),
    )
}

/// Un átomo de MP4 que dice medir `dice`.
pub fn atomo(clase: &[u8; 4], dentro: &[u8], dice: u32) -> Vec<u8> {
    [&dice.to_be_bytes()[..], clase, dentro].concat()
}

fn pdf(objetos: &[String]) -> Vec<u8> {
    pdf_corrido(objetos, 0)
}

pub fn pdf_corrido(objetos: &[String], desvio: usize) -> Vec<u8> {
    let mut todo = "%PDF-1.7\n".to_owned();
    let mut sitios = Vec::new();
    for (i, objeto) in objetos.iter().enumerate() {
        sitios.push(todo.len());
        todo += &format!("{} 0 obj{objeto}endobj\n", i + 1);
    }
    let desde = todo.len();
    todo += &format!("xref\n0 {}\n0000000000 65535 f \n", sitios.len() + 1);
    for sitio in &sitios {
        todo += &format!("{:010} 00000 n \n", sitio + desvio);
    }
    todo += &format!(
        "trailer<</Size {}/Root 1 0 R>>\nstartxref\n{}\n%%EOF",
        sitios.len() + 1,
        desde + desvio
    );
    todo.into_bytes()
}
