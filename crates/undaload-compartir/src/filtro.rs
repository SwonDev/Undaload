//! Qué sale de una carpeta y qué no sale nunca. Es el único sitio donde se decide: lo usan la vista previa,
//! lo que se comparte en privado y lo que se comparte con cualquiera.

use std::borrow::Cow;
use std::path::{Component, Path};

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

/// Por qué se queda algo en casa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Motivo {
    /// Empieza por punto o macOS lo esconde.
    Oculto,
    /// Claves, certificados, contraseñas y archivos de entorno.
    Clave,
    /// Carteras de criptomonedas y sus copias.
    Cartera,
    /// La Biblioteca de macOS y las fototecas y mediatecas, que por dentro son bases de datos.
    Biblioteca,
    /// Un enlace o un alias: puede llevar fuera de la carpeta.
    Enlace,
    /// Aún se está bajando o lo tiene abierto otro programa.
    AMedias,
    /// Está en iCloud y no en este Mac: leerlo lo descargaría.
    EnLaNube,
    /// Está en otro disco, montado dentro de la carpeta.
    OtroDisco,
    /// Su nombre no se puede escribir en otro ordenador.
    NombreRaro,
    /// No se deja leer.
    SinPermiso,
    /// Tuberías, dispositivos y demás cosas que no son archivos.
    NoEsArchivo,
}

impl Motivo {
    /// Todos, en el orden en que se cuentan.
    pub const TODOS: [Self; 11] = [
        Self::Clave,
        Self::Cartera,
        Self::Biblioteca,
        Self::Enlace,
        Self::Oculto,
        Self::AMedias,
        Self::EnLaNube,
        Self::OtroDisco,
        Self::NombreRaro,
        Self::SinPermiso,
        Self::NoEsArchivo,
    ];

    /// Dicho a la persona.
    #[must_use]
    pub fn frase(self) -> &'static str {
        match self {
            Self::Oculto => "Archivos ocultos",
            Self::Clave => "Claves y contraseñas",
            Self::Cartera => "Carteras de criptomonedas",
            Self::Biblioteca => "Bibliotecas de macOS",
            Self::Enlace => "Enlaces y alias",
            Self::AMedias => "Archivos a medias",
            Self::EnLaNube => "Solo en iCloud",
            Self::OtroDisco => "En otro disco",
            Self::NombreRaro => "Con un nombre que no vale en otros sitios",
            Self::SinPermiso => "Sin permiso para leerlos",
            Self::NoEsArchivo => "No son archivos",
        }
    }
}

/// Lo que hay que saber de una carpeta antes de compartirla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cuidado {
    /// Una carpeta cualquiera.
    Ninguno,
    /// Suele tener de todo: se pregunta aparte.
    DeTodo(&'static str),
    /// No se comparte.
    Nunca(&'static str),
}

/// Mira la propia carpeta. `ruta` y `casa`, sin enlaces.
#[must_use]
pub fn cuidado(ruta: &Path, casa: &Path) -> Cuidado {
    if ruta.parent().is_none() {
        return Cuidado::Nunca("Es el disco entero");
    }
    if casa.starts_with(ruta) && ruta != casa {
        return Cuidado::Nunca("Dentro están las carpetas personales de este Mac");
    }
    if ruta.starts_with(casa.join("Library")) {
        return Cuidado::Nunca("Es la Biblioteca de macOS: guarda claves, correo y mensajes");
    }
    for sistema in [
        "/System",
        "/Library",
        "/private/etc",
        "/private/var/db",
        "/etc",
        "/usr",
        "/bin",
        "/sbin",
        "/Applications",
        "/dev",
    ] {
        if ruta.starts_with(sistema) {
            return Cuidado::Nunca("Es una carpeta del sistema");
        }
    }
    let dentro = ruta.strip_prefix(casa).unwrap_or(ruta);
    for parte in dentro.components() {
        let Component::Normal(parte) = parte else {
            continue;
        };
        let Some(parte) = parte.to_str() else {
            return Cuidado::Nunca("Su nombre no vale en otros sitios");
        };
        match carpeta_que_se_queda(parte) {
            Some(Motivo::Oculto) => return Cuidado::Nunca("Es una carpeta oculta"),
            Some(_) => return Cuidado::Nunca("Suele guardar claves o datos de otros programas"),
            None => {}
        }
    }
    if ruta == casa {
        return Cuidado::DeTodo("Es tu carpeta personal entera");
    }
    for (nombre, frase) in [
        ("Documents", "Es tu carpeta Documentos entera"),
        ("Desktop", "Es tu Escritorio entero"),
        ("Downloads", "Es tu carpeta Descargas entera"),
        ("Pictures", "Es tu carpeta Imágenes entera"),
    ] {
        if ruta == casa.join(nombre) {
            return Cuidado::DeTodo(frase);
        }
    }
    let partes = ruta.components().count();
    if ruta.starts_with("/Volumes") && partes <= 3 {
        return Cuidado::DeTodo("Es un disco entero");
    }
    Cuidado::Ninguno
}

/// Finales de lo que aún se está bajando o tiene abierto otro programa.
const A_MEDIAS: &[&str] = &[
    "part",
    "partial",
    "crdownload",
    "download",
    "opdownload",
    "!qb",
    "!ut",
    "aria2",
    "tmp",
];

/// Finales que solo llevan claves, certificados con clave o llaveros.
const CLAVES: &[&str] = &[
    "pem",
    "p12",
    "pfx",
    "p8",
    "ppk",
    "jks",
    "keystore",
    "bks",
    "kdb",
    "kdbx",
    "keychain",
    "keychain-db",
    "agilekeychain",
    "opvault",
    "1pif",
    "1pux",
    "psafe3",
    "ovpn",
    "mobileconfig",
    "mobileprovision",
    "provisionprofile",
    "tfstate",
    "tfvars",
    "pgpass",
    "netrc",
    "env",
    "secret",
    "secrets",
    "gpg-key",
    "asc-key",
    "age-key",
];

/// Nombres enteros que llevan claves, sin mirar mayúsculas.
const NOMBRES_DE_CLAVE: &[&str] = &[
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ecdsa_sk",
    "id_ed25519",
    "id_ed25519_sk",
    "identity",
    "authorized_keys",
    "known_hosts",
    "credentials",
    "credentials.json",
    "credentials.csv",
    "client_secret.json",
    "service-account.json",
    "service_account.json",
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "secrets.toml",
    "secring.gpg",
    "private-keys-v1.d",
    "htpasswd",
    "shadow",
    "master.key",
    "production.key",
    "logins.json",
    "key4.db",
    "login data",
    "cookies.sqlite",
    "cookies.txt",
    "wg0.conf",
];

/// Carpetas que son de un gestor de claves o de una cartera, tengan lo que tengan.
const CARPETAS_DE_CARTERA: &[&str] = &[
    "electrum",
    "exodus",
    "exodus.wallet",
    "ledger live",
    "atomic",
    "wasabi",
    "walletwasabi",
    "keystore",
    "wallets",
    "bitcoin",
    "monero-project",
];

/// Una carpeta de la que no sale nada de lo que cuelga.
#[must_use]
pub fn carpeta_que_se_queda(nombre: &str) -> Option<Motivo> {
    if nombre.starts_with('.') {
        return Some(Motivo::Oculto);
    }
    let bajo = comparable(nombre);
    if CARPETAS_DE_CARTERA.contains(&bajo.as_str()) {
        return Some(Motivo::Cartera);
    }
    match extension(&bajo) {
        Some(
            "photoslibrary"
            | "photolibrary"
            | "aplibrary"
            | "migratedphotolibrary"
            | "musiclibrary"
            | "tvlibrary"
            | "imovielibrary"
            | "fcpbundle"
            | "sparsebundle"
            | "backupbundle"
            | "backupdb"
            | "mbox",
        ) => Some(Motivo::Biblioteca),
        Some(final_de) if CLAVES.contains(&final_de) => Some(Motivo::Clave),
        Some("download" | "crdownload" | "part") => Some(Motivo::AMedias),
        _ if NOMBRES_DE_CLAVE.contains(&bajo.as_str()) => Some(Motivo::Clave),
        _ => None,
    }
}

/// Un archivo que se queda por cómo se llama.
#[must_use]
pub fn archivo_que_se_queda(nombre: &str) -> Option<Motivo> {
    // «Icon\r» es el icono de la carpeta; «~$», lo que deja Office mientras tiene algo abierto.
    if nombre.starts_with('.') || nombre == "Icon\r" {
        return Some(Motivo::Oculto);
    }
    if nombre.starts_with("~$") {
        return Some(Motivo::AMedias);
    }
    if nombre.chars().any(char::is_control) {
        return Some(Motivo::NombreRaro);
    }
    let bajo = comparable(nombre);
    if es_cartera(&bajo) {
        return Some(Motivo::Cartera);
    }
    if NOMBRES_DE_CLAVE.contains(&bajo.as_str())
        || bajo.starts_with("env.")
        || bajo.contains(".env.")
        // La copia de una clave de SSH: «id_rsa copia», «id_ed25519.bak».
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|c| {
            bajo.strip_prefix(c).is_some_and(|resto| !resto.starts_with(".pub"))
        })
    {
        return Some(Motivo::Clave);
    }
    let extension = extension(&bajo)?;
    if CLAVES.contains(&extension) {
        return Some(Motivo::Clave);
    }
    A_MEDIAS.contains(&extension).then_some(Motivo::AMedias)
}

fn es_cartera(bajo: &str) -> bool {
    let (tronco, extension) = bajo.rsplit_once('.').unwrap_or((bajo, ""));
    let habla_de_cartera = ["wallet", "cartera", "monedero"]
        .iter()
        .any(|p| tronco.contains(p));
    bajo.starts_with("utc--")
        || extension == "wallet"
        || extension == "keys"
        || habla_de_cartera
            && matches!(
                extension,
                "" | "dat" | "json" | "db" | "aes" | "bak" | "sqlite" | "key" | "txt" | "vault"
            )
        || [
            "seed phrase",
            "seed-phrase",
            "seed_phrase",
            "seedphrase",
            "recovery phrase",
            "recovery-phrase",
            "recovery_phrase",
            "mnemonic",
            "frase semilla",
            "frase de recuperación",
            "frase de recuperacion",
            "palabras semilla",
        ]
        .iter()
        .any(|p| tronco.contains(p))
}

/// ¿Es un documento? Por dentro suele llevar el nombre de quien lo escribió, y sale como está.
#[must_use]
pub fn es_documento(nombre: &str) -> bool {
    matches!(
        extension(&nombre.to_lowercase()),
        Some(
            "pdf"
                | "doc"
                | "docx"
                | "docm"
                | "dot"
                | "dotx"
                | "xls"
                | "xlsx"
                | "xlsm"
                | "ppt"
                | "pptx"
                | "pps"
                | "ppsx"
                | "odt"
                | "ods"
                | "odp"
                | "odg"
                | "rtf"
                | "pages"
                | "numbers"
                | "key"
                | "epub"
                | "vsdx"
                | "pub"
                | "indd"
                | "psd"
                | "ai"
        )
    )
}

fn extension(nombre: &str) -> Option<&str> {
    nombre
        .rsplit_once('.')
        .filter(|(tronco, _)| !tronco.is_empty())
        .map(|(_, e)| e)
}

/// ¿Hay que mirar por dentro para saber si es una clave? Solo textos pequeños, y los `.key`, que también son
/// las presentaciones de Keynote.
#[must_use]
pub fn hay_que_mirar_dentro(nombre: &str, tamano: u64) -> bool {
    let bajo = nombre.to_lowercase();
    match extension(&bajo) {
        Some("key") => true,
        None
        | Some(
            "txt" | "cer" | "crt" | "cert" | "conf" | "cfg" | "ini" | "json" | "yml" | "yaml"
            | "toml" | "asc" | "gpg" | "bak" | "old" | "md" | "rtf" | "pub" | "b64" | "csv" | "sh"
            | "plist",
        ) => tamano <= TEXTO,
        Some(_) => false,
    }
}

/// Un texto se lee entero hasta este tamaño: la clave puede estar al final. Uno mayor es una lista o un registro.
pub const TEXTO: u64 = 1 << 20;

/// Una clave o un alias por lo que lleva dentro.
#[must_use]
pub fn por_dentro(nombre: &str, dentro: &[u8]) -> Option<Motivo> {
    if dentro.starts_with(b"book\0\0\0\0mark\0\0\0\0") {
        return Some(Motivo::Enlace);
    }
    // En UTF-16 cada letra lleva un cero al lado.
    let de_dos_en_dos = dentro.starts_with(&[0xff, 0xfe]) || dentro.starts_with(&[0xfe, 0xff]);
    let texto: Cow<'_, [u8]> = if de_dos_en_dos {
        dentro.iter().copied().filter(|b| *b != 0).collect()
    } else {
        dentro.into()
    };
    let hay = |que: &str| memchr::memmem::find(&texto, que.as_bytes()).is_some();
    if hay("PRIVATE KEY-----")
        || hay("PRIVATE KEY BLOCK-----")
        || hay("OpenSSH PRIVATE KEY")
        || hay("AGE-SECRET-KEY-1")
        || hay("PuTTY-User-Key-File")
        || hay("aws_secret_access_key")
        || hay("\"private_key\"")
        || hay("PrivateKey = ")
    {
        return Some(Motivo::Clave);
    }
    // Un Keynote es un ZIP. Cualquier otro `.key` es una clave, aunque no lo diga.
    let es_key = nombre.to_lowercase().ends_with(".key");
    (es_key && !dentro.starts_with(b"PK")).then_some(Motivo::Clave)
}

/// Cómo se llama la persona en este Mac: no sale en ningún nombre.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Persona {
    /// En minúsculas y sin tildes; de más largo a más corto.
    nombres: Vec<Vec<char>>,
}

impl std::fmt::Debug for Persona {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Persona(…)")
    }
}

impl Persona {
    /// Con el nombre completo y el de la cuenta. Los de menos de cuatro letras no se buscan: «Ana» está
    /// dentro de demasiadas palabras, aunque se quita si va suelto en el nombre completo.
    #[must_use]
    pub fn nueva(completo: &str, cuenta: &str) -> Self {
        let completo = plano(completo.trim());
        let mut nombres = vec![completo.clone(), plano(cuenta.trim())];
        let palabras: Vec<&[char]> = completo
            .split(|c| !c.is_alphanumeric())
            .filter(|p| p.len() >= 3)
            .collect();
        // «Nombre Apellido» y «Apellido, Nombre» aunque la cuenta lleve los dos apellidos.
        for par in palabras.windows(2) {
            nombres.push([par[0], &[' '], par[1]].concat());
            nombres.push([par[1], &[' '], par[0]].concat());
            nombres.push([par[1], &[',', ' '], par[0]].concat());
        }
        nombres.retain(|n| n.len() >= 4);
        nombres.sort_by_key(|n| std::cmp::Reverse(n.len()));
        nombres.dedup();
        Self { nombres }
    }

    /// El de este Mac.
    #[must_use]
    pub fn de_este_mac() -> Self {
        // SAFETY: `getpwuid` devuelve nulo o un registro válido hasta la siguiente llamada, y aquí se copia
        // antes de volver. `MIRANDO` evita que otra llamada de este módulo lo pise.
        static MIRANDO: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turno = MIRANDO
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (completo, cuenta) = unsafe {
            let ficha = libc::getpwuid(libc::getuid());
            if ficha.is_null() {
                return Self::default();
            }
            let texto = |p: *const libc::c_char| {
                if p.is_null() {
                    String::new()
                } else {
                    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
                }
            };
            (texto((*ficha).pw_gecos), texto((*ficha).pw_name))
        };
        Self::nueva(completo.split(',').next().unwrap_or_default(), &cuenta)
    }

    /// El mismo nombre sin el de la persona; `None` si no lo llevaba.
    #[must_use]
    pub fn sin_ella(&self, nombre: &str) -> Option<String> {
        let original: Vec<char> = compuesto(nombre).chars().collect();
        let mut quitar = vec![false; original.len()];
        // Una tilde suelta va con su letra: ni cuenta ni se queda sola.
        let letras: Vec<usize> = (0..original.len())
            .filter(|i| !tilde_suelta(original[*i]))
            .collect();
        let bajo: Vec<char> = letras.iter().map(|i| plana(original[*i])).collect();
        let sitio = |n: usize| letras.get(n).copied().unwrap_or(original.len());
        for suyo in &self.nombres {
            let mut desde = 0;
            while desde + suyo.len() <= bajo.len() {
                let hasta = desde + suyo.len();
                let coincide = suyo.iter().zip(&bajo[desde..hasta]).all(|(a, b)| {
                    a == b || *a == ' ' && matches!(b, '_' | '-' | '.' | '+' | '\u{a0}')
                });
                let suelto = |i: Option<&char>| i.is_none_or(|c| !c.is_alphabetic());
                if coincide
                    && suelto(desde.checked_sub(1).and_then(|i| bajo.get(i)))
                    && suelto(bajo.get(hasta))
                {
                    quitar[sitio(desde)..sitio(hasta)].fill(true);
                    desde = hasta;
                } else {
                    desde += 1;
                }
            }
        }
        if !quitar.contains(&true) {
            return None;
        }
        let queda: String = original
            .iter()
            .zip(&quitar)
            .filter_map(|(c, fuera)| (!fuera).then_some(*c))
            .collect();
        Some(recoger(&queda))
    }
}

/// Quita los separadores que quedan sueltos: «Contrato - .pdf» → «Contrato.pdf».
fn recoger(nombre: &str) -> String {
    let (tronco, extension) = match nombre.rsplit_once('.') {
        Some((t, e)) if e.chars().count() <= 8 && !e.contains(' ') => (t, Some(e)),
        _ => (nombre, None),
    };
    let suelto =
        |c: char| c.is_whitespace() || matches!(c, '-' | '_' | ',' | '.' | '+' | '·' | '–');
    let mut limpio = String::new();
    let mut hueco = false;
    for c in tronco.trim_matches(suelto).chars() {
        let es_hueco = c.is_whitespace();
        if !(es_hueco && hueco) {
            limpio.push(c);
        }
        hueco = es_hueco;
    }
    let limpio = limpio
        .replace("()", "")
        .replace("[]", "")
        .replace("- -", "-")
        .replace("__", "_");
    let mut limpio = limpio.trim_matches(suelto);
    // «Fotos de Ana» se queda en «Fotos».
    while let Some((queda, "de" | "del" | "para" | "por" | "y" | "of" | "by")) =
        limpio.rsplit_once(suelto)
    {
        limpio = queda.trim_matches(suelto);
    }
    let limpio = if limpio.is_empty() { "archivo" } else { limpio };
    match extension {
        Some(ext) if !ext.is_empty() => format!("{limpio}.{ext}"),
        _ => limpio.to_owned(),
    }
}

/// Con cada tilde dentro de su letra. Los discos la guardan como se la den, y los de antes, aparte.
pub(crate) fn compuesto(texto: &str) -> Cow<'_, str> {
    if texto.is_ascii() {
        return texto.into();
    }
    ComposingNormalizerBorrowed::new_nfc().normalize(texto)
}

/// Cómo se compara un nombre con otro: para casi todos los discos, «É» y «é» son lo mismo se escriban como se
/// escriban.
pub(crate) fn comparable(ruta: &str) -> String {
    compuesto(&compuesto(ruta).to_lowercase()).into_owned()
}

fn plano(texto: &str) -> Vec<char> {
    let letras = compuesto(texto);
    letras
        .chars()
        .filter(|c| !tilde_suelta(*c))
        .map(plana)
        .collect()
}

fn tilde_suelta(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}')
}

/// Una letra en minúscula y sin tilde.
fn plana(c: char) -> char {
    let baja = c.to_lowercase().next().unwrap_or(c);
    if baja.is_ascii() {
        return baja;
    }
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(baja.encode_utf8(&mut [0; 4]))
        .chars()
        .next()
        .unwrap_or(baja)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_no_sale_nunca() {
        use Motivo::*;
        for (nombre, motivo) in [
            (".env", Oculto),
            (".DS_Store", Oculto),
            ("produccion.env", Clave),
            ("app.env.local", Clave),
            ("env.production", Clave),
            ("ID_RSA", Clave),
            ("id_ed25519 copia", Clave),
            ("servidor.PEM", Clave),
            ("claves.kdbx", Clave),
            ("login.keychain-db", Clave),
            ("casa.ovpn", Clave),
            ("wallet.dat", Cartera),
            ("Mi cartera.json", Cartera),
            ("UTC--2026-01-02T03-04-05Z--abc", Cartera),
            ("Mnemonic Phrase.txt", Cartera),
            ("peli.mkv.part", AMedias),
            ("~$informe.docx", AMedias),
            ("salto\nde línea.txt", NombreRaro),
        ] {
            assert_eq!(archivo_que_se_queda(nombre), Some(motivo), "{nombre}");
        }
        for nombre in [
            "vacaciones.jpg",
            "Presentación.key",
            "id_rsa.pub",
            "Peli (2010).mkv",
            "La cartera perdida.mp4",
            "keyboard.txt",
            "medio.ambiente.pdf",
        ] {
            assert_eq!(archivo_que_se_queda(nombre), None, "{nombre}");
        }
        for (nombre, motivo) in [
            (".git", Oculto),
            ("Fototeca.photoslibrary", Biblioteca),
            ("Electrum", Cartera),
            ("viejo.keychain", Clave),
        ] {
            assert_eq!(carpeta_que_se_queda(nombre), Some(motivo), "{nombre}");
        }
        assert_eq!(carpeta_que_se_queda("Fotos"), None);
    }

    #[test]
    fn una_clave_se_reconoce_por_dentro_y_un_keynote_no_lo_es() {
        let pem = b"cosas\n-----BEGIN RSA PRIVATE KEY-----\nMII";
        assert_eq!(por_dentro("notas.txt", pem), Some(Motivo::Clave));
        let en_utf16: Vec<u8> = "\u{feff}-----BEGIN PRIVATE KEY-----"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(por_dentro("notas.txt", &en_utf16), Some(Motivo::Clave));
        assert_eq!(por_dentro("Charla.key", b"PK\x03\x04"), None);
        assert_eq!(por_dentro("tls.key", b"\x30\x82"), Some(Motivo::Clave));
        assert_eq!(por_dentro("lista.txt", b"pan, leche"), None);
        assert_eq!(
            por_dentro("Alias de Fotos", b"book\0\0\0\0mark\0\0\0\0..."),
            Some(Motivo::Enlace)
        );
    }

    #[test]
    fn una_tilde_suelta_no_esconde_nada() {
        // «José García Núñez», con las tildes aparte, como las guardan los discos de antes.
        let (junto, aparte) = (
            "José García Núñez",
            "Jose\u{301} Garci\u{301}a Nu\u{301}n\u{303}ez",
        );
        assert_ne!(junto, aparte);
        for (cuenta, nombre) in [(junto, aparte), (aparte, junto), (aparte, aparte)] {
            let p = Persona::nueva(cuenta, "jgarcia");
            assert_eq!(
                p.sin_ella(&format!("Contrato - {nombre}.pdf")).as_deref(),
                Some("Contrato.pdf")
            );
            assert_eq!(p.sin_ella("Viaje a Mála\u{301}ga.jpg"), None);
        }
        // Una tilde que no tiene letra propia tampoco lo tapa.
        let raro = Persona::nueva(junto, "").sin_ella("x\u{301} Jose\u{301} Garci\u{301}a.txt");
        assert_eq!(raro.as_deref(), Some("x\u{301}.txt"));
        assert_eq!(
            archivo_que_se_queda("Frase de recuperacio\u{301}n.txt"),
            Some(Motivo::Cartera)
        );
    }

    #[test]
    fn carpetas_con_las_que_hay_que_andar_con_cuidado() {
        let casa = Path::new("/Users/ana");
        let mira = |r: &str| cuidado(Path::new(r), casa);
        for nunca in [
            "/",
            "/Users",
            "/Users/ana/Library",
            "/Users/ana/Library/Mobile Documents/x",
            "/System/Volumes",
            "/Users/ana/.ssh",
            "/Users/ana/Fotos/Fototeca.photoslibrary",
        ] {
            assert!(matches!(mira(nunca), Cuidado::Nunca(_)), "{nunca}");
        }
        for aparte in [
            "/Users/ana",
            "/Users/ana/Documents",
            "/Users/ana/Desktop",
            "/Volumes/Copia",
        ] {
            assert!(matches!(mira(aparte), Cuidado::DeTodo(_)), "{aparte}");
        }
        for vale in ["/Users/ana/Documents/Receta", "/Volumes/Copia/Pelis"] {
            assert_eq!(mira(vale), Cuidado::Ninguno, "{vale}");
        }
    }

    #[test]
    fn el_nombre_de_la_persona_no_sale() {
        let p = Persona::nueva("Ana María Núñez Gil", "anunez");
        for (antes, despues) in [
            ("Contrato - Ana María Núñez Gil.pdf", "Contrato.pdf"),
            ("CV_ana_maria_nunez_gil_2026.pdf", "CV_2026.pdf"),
            ("Copia de anunez.zip", "Copia.zip"),
            ("Núñez, María.txt", "archivo.txt"),
            ("Fotos de ANUNEZ", "Fotos"),
        ] {
            assert_eq!(p.sin_ella(antes).as_deref(), Some(despues), "{antes}");
        }
        for igual in ["Banana.pdf", "anunezco.txt", "Vacaciones.jpg", "Ana.txt"] {
            assert_eq!(p.sin_ella(igual), None, "{igual}");
        }
        assert_eq!(Persona::nueva("", "").sin_ella("nada.txt"), None);
        assert_eq!(format!("{p:?}"), "Persona(…)");
    }
}
