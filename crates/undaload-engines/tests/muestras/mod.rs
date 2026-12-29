//! Muestras inocuas para medir el análisis: la cadena de prueba de los antivirus metida en cada clase de
//! archivo, disfraces que no hacen nada y archivos normales. Se construyen al momento; aquí no hay ninguna.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use undaload_engines::escaneo_local::{EscaneoClamscan, EscaneoLocal};

/// La cadena de prueba que reconocen todos los antivirus. Va partida para que ninguno señale este archivo.
pub fn eicar() -> Vec<u8> {
    [
        r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-",
        "ANTIVIRUS-TEST-",
        "FILE!$H+H*",
    ]
    .concat()
    .into_bytes()
}

/// Una carpeta propia que se borra al acabar.
pub struct Banco(pub PathBuf);

impl Banco {
    pub fn nuevo(nombre: &str) -> Self {
        let ruta =
            std::env::temp_dir().join(format!("undaload-muestras-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&ruta);
        fs::create_dir_all(&ruta).expect("carpeta");
        Self(ruta.canonicalize().expect("ruta"))
    }

    pub fn escribir(&self, nombre: &str, datos: &[u8]) -> PathBuf {
        let ruta = self.0.join(nombre);
        fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        fs::write(&ruta, datos).expect("escribir");
        ruta
    }

    /// El `clamscan` de verdad con una sola firma, la de la cadena de prueba: mide cómo abre cada cosa sin
    /// bajar las firmas. `que_espera`, con ellas cargadas de una vez para otra. `None` si en este Mac no hay ClamAV.
    pub fn escaneo(&self, que_espera: bool) -> Option<EscaneoLocal> {
        let clamscan = undaload_engines::firmas::buscar_binario("clamscan")?;
        let firmas = self.0.join("firmas");
        fs::create_dir_all(&firmas).expect("firmas");
        fs::write(
            firmas.join("prueba.ndb"),
            format!("Prueba.Inocua:0:*:{}\n", en_hexadecimal(&eicar())),
        )
        .expect("firma");
        let clamscan = EscaneoClamscan::nueva(clamscan.to_string_lossy()).con_base(firmas);
        let clamscan = if que_espera {
            clamscan.que_espera()
        } else {
            clamscan
        };
        Some(con_7zz(EscaneoLocal::nuevo().con_clamscan(clamscan)))
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = Command::new("/bin/chmod")
            .args(["-R", "u+w"])
            .arg(&self.0)
            .status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Con el 7-Zip que haya en este Mac para mirar dentro de las imágenes de disco.
pub fn con_7zz(escaneo: EscaneoLocal) -> EscaneoLocal {
    match siete_zip() {
        Some(ruta) => escaneo.con_7zz(ruta),
        None => escaneo,
    }
}

/// El programa de 7-Zip: el de `UNDALOAD_7ZZ`, el que instala la app o el de Homebrew, que no abre los RAR. Lo
/// que Homebrew pone en su carpeta de programas es un guion que lo lanza.
pub fn siete_zip() -> Option<PathBuf> {
    let propio = std::env::var_os("UNDALOAD_7ZZ")
        .map(PathBuf::from)
        .or_else(|| {
            let casa = PathBuf::from(std::env::var_os("HOME")?);
            Some(casa.join("Library/Application Support/Undaload/7zz/7zz"))
        });
    if let Some(propio) = propio.filter(|p| p.is_file()) {
        return Some(propio);
    }
    let puesto = undaload_engines::firmas::buscar_binario("7zz")?
        .canonicalize()
        .ok()?;
    let detras = puesto.parent()?.parent()?.join("libexec/7zz");
    Some(if detras.is_file() { detras } else { puesto })
}

fn en_hexadecimal(datos: &[u8]) -> String {
    datos.iter().map(|b| format!("{b:02x}")).collect()
}

/// Un programa de Windows que no hace nada: solo su cabecera.
pub fn pe() -> Vec<u8> {
    let mut pe = vec![0u8; 0x200];
    pe[..4].copy_from_slice(b"MZ\x90\0");
    pe[0x3C] = 0x80;
    pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    pe
}

/// Lo que ocupa la cabecera de un programa de Mac, sin nada detrás.
pub fn macho() -> Vec<u8> {
    let mut m = vec![0xCF, 0xFA, 0xED, 0xFE, 0x0C, 0, 0, 1];
    m.resize(4096, 0);
    m
}

pub const GUION: &[u8] = b"#!/bin/sh\necho hola\n";

/// Un `.terminal`: al abrirlo, Terminal ejecuta lo que diga.
pub const TERMINAL: &[u8] = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
<key>CommandString</key><string>echo hola</string><key>name</key><string>x</string></dict></plist>\n";

pub const PERFIL: &[u8] =
    b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
<key>PayloadType</key><string>Configuration</string></dict></plist>\n";

pub fn atajo(destino: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>URL</key>\
         <string>{destino}</string></dict></plist>\n"
    )
    .into_bytes()
}

fn mandar(programa: &str, argumentos: &[&str], en: &Path) {
    let salida = Command::new(programa)
        .args(argumentos)
        .current_dir(en)
        .stdin(Stdio::null())
        .output()
        .expect("programa del sistema");
    assert!(
        salida.status.success(),
        "{programa} {argumentos:?}: {}",
        String::from_utf8_lossy(&salida.stderr)
    );
}

/// Empaqueta `que` (nombres y contenidos) como `nombre`; el formato sale de la extensión.
pub fn empaquetar(b: &Banco, nombre: &str, que: &[(&str, &[u8])]) -> PathBuf {
    let dentro = format!("dentro-de-{}", nombre.replace('/', "-"));
    for (n, datos) in que {
        b.escribir(&format!("{dentro}/{n}"), datos);
    }
    let carpeta = b.0.join(&dentro);
    let destino = b.0.join(nombre);
    fs::create_dir_all(destino.parent().expect("carpeta")).expect("carpeta");
    let ruta = destino.to_str().expect("utf8").to_owned();
    let extension = nombre.rsplit('.').next().unwrap_or_default();
    match extension {
        "zip" | "epub" | "docx" | "cbz" | "jar" | "apk" => {
            mandar("/usr/bin/zip", &["-q", "-r", &ruta, "."], &carpeta);
        }
        "iso" => mandar(
            "/usr/bin/tar",
            &["--format", "iso9660", "-cf", &ruta, "."],
            &carpeta,
        ),
        "7z" => mandar(
            "/usr/bin/tar",
            &["--format", "7zip", "-cf", &ruta, "."],
            &carpeta,
        ),
        _ => mandar("/usr/bin/tar", &["-a", "-cf", &ruta, "."], &carpeta),
    }
    fs::remove_dir_all(carpeta).expect("limpiar");
    destino
}

/// Un ZIP con contraseña.
pub fn zip_con_clave(b: &Banco, nombre: &str, que: &[(&str, &[u8])]) -> PathBuf {
    for (n, datos) in que {
        b.escribir(&format!("cifrar/{n}"), datos);
    }
    let destino = b.0.join(nombre);
    mandar(
        "/usr/bin/zip",
        &[
            "-q",
            "-r",
            "-P",
            "clave",
            destino.to_str().expect("utf8"),
            ".",
        ],
        &b.0.join("cifrar"),
    );
    fs::remove_dir_all(b.0.join("cifrar")).expect("limpiar");
    destino
}

/// Una imagen de disco de macOS, sin montarla.
pub fn dmg(b: &Banco, nombre: &str, discos: &str, formato: &str, que: &[(&str, &[u8])]) -> PathBuf {
    for (n, datos) in que {
        b.escribir(&format!("para-dmg/{n}"), datos);
    }
    // Lo que trae casi cualquier instalador: el atajo a Aplicaciones y los enlaces de un framework.
    let marco = "Programa.app/Contents/Frameworks/Marco.framework";
    b.escribir(&format!("para-dmg/{marco}/Versions/A/Marco"), &macho());
    for (enlace, a) in [
        ("Applications".to_owned(), "/Applications"),
        (format!("{marco}/Versions/Current"), "A"),
        (format!("{marco}/Marco"), "Versions/Current/Marco"),
    ] {
        std::os::unix::fs::symlink(a, b.0.join("para-dmg").join(enlace)).expect("enlace");
    }
    let destino = b.0.join(nombre);
    let ruta = destino.to_str().expect("utf8");
    mandar(
        "/usr/bin/hdiutil",
        &[
            "create",
            "-quiet",
            "-fs",
            discos,
            "-srcfolder",
            "para-dmg",
            "-format",
            formato,
            "-volname",
            "Muestra",
            ruta,
        ],
        &b.0,
    );
    fs::remove_dir_all(b.0.join("para-dmg")).expect("limpiar");
    destino
}

/// `que`, metido en un ZIP dentro de otro tantas veces como `capas`.
pub fn anidado(b: &Banco, nombre: &str, capas: usize, que: &[u8]) -> PathBuf {
    let mut dentro = que.to_vec();
    let mut suyo = "eicar.com".to_owned();
    for capa in 1..=capas {
        let ruta = empaquetar(b, "capa.zip", &[(&suyo, &dentro)]);
        dentro = fs::read(&ruta).expect("capa");
        fs::remove_file(ruta).expect("capa");
        suyo = format!("capa{capa}.zip");
    }
    b.escribir(nombre, &dentro)
}

/// Un RAR sin comprimir: macOS no trae con qué hacerlos.
pub fn rar(b: &Banco, nombre: &str, dentro: &str, datos: &[u8]) -> PathBuf {
    let bloque = |tipo: u8, marcas: u16, resto: &[u8]| {
        let mut cabecera = vec![tipo];
        cabecera.extend(marcas.to_le_bytes());
        cabecera.extend(u16::try_from(7 + resto.len()).expect("corto").to_le_bytes());
        cabecera.extend(resto);
        let mut suma = flate2::Crc::new();
        suma.update(&cabecera);
        let mut bloque = (suma.sum() as u16).to_le_bytes().to_vec();
        bloque.extend(cabecera);
        bloque
    };
    let mut suma = flate2::Crc::new();
    suma.update(datos);
    let largo = u32::try_from(datos.len()).expect("corto").to_le_bytes();
    let mut ficha = Vec::new();
    ficha.extend(largo);
    ficha.extend(largo);
    ficha.push(3);
    ficha.extend(suma.sum().to_le_bytes());
    ficha.extend(0x5A00_0000u32.to_le_bytes());
    ficha.extend([20, 0x30]);
    ficha.extend(u16::try_from(dentro.len()).expect("corto").to_le_bytes());
    ficha.extend(0o100_644u32.to_le_bytes());
    ficha.extend(dentro.as_bytes());
    let mut rar = b"Rar!\x1a\x07\0".to_vec();
    rar.extend(bloque(0x73, 0, &[0; 6]));
    rar.extend(bloque(0x74, 0x8000, &ficha));
    rar.extend(datos);
    rar.extend(bloque(0x7B, 0x4000, &[]));
    b.escribir(nombre, &rar)
}

/// Un PDF con `adjunto` metido como archivo adjunto comprimido.
pub fn pdf(adjunto: Option<&[u8]>) -> Vec<u8> {
    let mut objetos: Vec<Vec<u8>> = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>".to_vec(),
    ];
    if let Some(adjunto) = adjunto {
        objetos[0] =
            b"<</Type/Catalog/Pages 2 0 R/Names<</EmbeddedFiles<</Names[(a.com)4 0 R]>>>>>>"
                .to_vec();
        objetos.push(b"<</Type/Filespec/F(a.com)/EF<</F 5 0 R>>>>".to_vec());
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(adjunto).expect("comprimir");
        let z = z.finish().expect("comprimir");
        let mut flujo = format!(
            "<</Type/EmbeddedFile/Filter/FlateDecode/Length {}>>stream\n",
            z.len()
        )
        .into_bytes();
        flujo.extend(z);
        flujo.extend(b"\nendstream");
        objetos.push(flujo);
    }
    let mut pdf = b"%PDF-1.5\n".to_vec();
    let mut sitios = Vec::new();
    for (i, objeto) in objetos.iter().enumerate() {
        sitios.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).bytes());
        pdf.extend(objeto);
        pdf.extend(b"\nendobj\n");
    }
    let tabla = pdf.len();
    let cuantos = objetos.len() + 1;
    pdf.extend(format!("xref\n0 {cuantos}\n0000000000 65535 f \n").bytes());
    for sitio in sitios {
        pdf.extend(format!("{sitio:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!("trailer<</Size {cuantos}/Root 1 0 R>>\nstartxref\n{tabla}\n%%EOF\n").bytes(),
    );
    pdf
}
