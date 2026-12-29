//! Lo que dice de un programa o de un juego el nombre con el que se reparte: cómo se llama, qué versión es y para qué
//! ordenador. De aquí lo toman el orden de una lista, la copia que se recomienda, el nombre que se enseña y la ficha:
//! así ninguno dice una cosa y los demás otra. Lo que el nombre no dice se queda sin saber.

use std::cmp::Ordering;

use crate::category::Category;
use crate::entera::maquina;
use crate::piezas;
use crate::rank::plegar;

/// Para qué es.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sistema {
    /// macOS.
    Mac,
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// Android.
    Android,
    /// iPhone y iPad.
    Ios,
    /// Una consola o un ordenador de antes, que aquí van con un emulador: «Game Boy».
    Maquina(&'static str),
}

impl Sistema {
    /// Cómo se llama.
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Mac => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::Android => "Android",
            Self::Ios => "iPhone",
            Self::Maquina(cual) => cual,
        }
    }

    /// Las palabras con las que se pide.
    fn palabras(self) -> &'static [&'static str] {
        match self {
            Self::Mac => &["mac", "macos", "osx", "macosx", "darwin"],
            Self::Windows => &["windows", "win"],
            Self::Linux => &["linux"],
            Self::Android => &["android"],
            Self::Ios => &["ios", "iphone", "ipad"],
            Self::Maquina(_) => &[],
        }
    }

    fn de_palabra(p: &str) -> Option<Self> {
        Some(match p {
            "mac" | "macos" | "osx" | "macosx" | "darwin" => Self::Mac,
            "windows" | "win" | "win32" | "win64" | "winx64" | "winarm64" => Self::Windows,
            "linux" | "linux64" | "appimage" | "flatpak" => Self::Linux,
            "android" => Self::Android,
            "ios" | "iphone" | "ipad" => Self::Ios,
            _ => return None,
        })
    }

    fn de_extension(e: &str) -> Option<Self> {
        Some(match e {
            "dmg" | "pkg" => Self::Mac,
            "exe" | "msi" | "msix" | "appx" => Self::Windows,
            "deb" | "rpm" | "appimage" | "flatpak" | "snap" => Self::Linux,
            "apk" | "xapk" | "apks" => Self::Android,
            "ipa" => Self::Ios,
            "nsp" | "xci" | "nsz" => Self::Maquina("Switch"),
            "gb" | "gbc" => Self::Maquina("Game Boy"),
            "gba" => Self::Maquina("Game Boy Advance"),
            "nes" => Self::Maquina("NES"),
            "sfc" | "smc" => Self::Maquina("Super Nintendo"),
            "z64" | "n64" => Self::Maquina("Nintendo 64"),
            "nds" => Self::Maquina("DS"),
            "3ds" | "cia" => Self::Maquina("3DS"),
            _ => return None,
        })
    }
}

/// Para qué procesador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chip {
    /// Para los dos de los Mac.
    Universal,
    /// ARM de 64 bits: Apple Silicon.
    Arm,
    /// Intel y AMD de 64 bits.
    Intel,
    /// De 32 bits o `PowerPC`: en un Mac de ahora no se abre.
    DeAntes,
}

impl Chip {
    fn de_palabra(p: &str) -> Option<Self> {
        Some(match p {
            "universal" | "universal2" => Self::Universal,
            "arm64" | "aarch64" | "silicon" | "sillicon" | "winarm64" => Self::Arm,
            "amd64" | "x64" | "win64" | "winx64" | "linux64" | "intel" | "x86_64" | "64bit"
            | "64bits" => Self::Intel,
            "win32" | "x86" | "i386" | "i486" | "i586" | "i686" | "32bit" | "32bits" | "ppc"
            | "powerpc" | "armhf" | "armv7" | "armeabi" => Self::DeAntes,
            _ => return None,
        })
    }

    /// Cómo se llama en ese sistema.
    #[must_use]
    pub fn nombre(self, sistema: Option<Sistema>) -> &'static str {
        match (self, sistema) {
            (Self::Universal, _) => "universal",
            (Self::Arm, Some(Sistema::Mac)) => "Apple Silicon",
            (Self::Arm, _) => "ARM",
            (Self::Intel, Some(Sistema::Mac)) => "Intel",
            (Self::Intel, _) => "64 bits",
            (Self::DeAntes, _) => "32 bits",
        }
    }
}

/// Una versión: se compara número a número, y una de prueba va antes que la suya definitiva.
#[derive(Clone, Debug, Default)]
pub struct Version {
    numeros: Vec<u32>,
    /// Sus cifras como vienen escritas: «1.03» no es «1.3».
    cifras: String,
    /// «beta 3», «rc1»: qué prueba es y cuál.
    previa: Option<(Previa, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Previa {
    Alfa,
    Beta,
    Candidata,
}

impl Previa {
    fn palabra(self) -> &'static str {
        match self {
            Self::Alfa => "alfa",
            Self::Beta => "beta",
            Self::Candidata => "RC",
        }
    }
}

impl Version {
    /// ¿Es de prueba?
    #[must_use]
    pub fn de_prueba(&self) -> bool {
        self.previa.is_some()
    }

    /// Los números sin los ceros del final: 15.3 y 15.3.0 son la misma.
    fn justos(&self) -> &[u32] {
        let fin = self.numeros.iter().rposition(|n| *n != 0);
        &self.numeros[..fin.map_or(0, |i| i + 1)]
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.cifras)?;
        match self.previa {
            Some((cual, 0)) => write!(f, " {}", cual.palabra()),
            Some((cual, n)) => write!(f, " {} {n}", cual.palabra()),
            None => Ok(()),
        }
    }
}

impl Ord for Version {
    fn cmp(&self, otra: &Self) -> Ordering {
        // `None` es la definitiva, que va por delante de sus pruebas.
        let previa = |v: &Self| (v.previa.is_none(), v.previa);
        self.justos()
            .cmp(otra.justos())
            .then_with(|| previa(self).cmp(&previa(otra)))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, otra: &Self) -> Option<Ordering> {
        Some(self.cmp(otra))
    }
}

impl PartialEq for Version {
    fn eq(&self, otra: &Self) -> bool {
        self.cmp(otra) == Ordering::Equal
    }
}

impl Eq for Version {}

/// Lo leído de un nombre.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Programa {
    /// Cómo se llama, como lo escribe quien lo reparte y sin lo demás: «OpenTTD».
    pub nombre: String,
    /// Con qué se le reconoce, se escriba como se escriba: «linuxmint».
    pub familia: String,
    /// Qué versión.
    pub version: Option<Version>,
    /// Lo que lo distingue de otro con su nombre y su versión: «Cinnamon».
    pub detalle: Vec<String>,
    /// Para qué sistemas dice ser; vacío si no lo dice.
    pub sistemas: Vec<Sistema>,
    /// No dice para qué sistema, pero sí que es para PC: es de Windows.
    pub para_pc: bool,
    /// Para qué procesador; nada si no lo dice.
    pub chip: Option<Chip>,
    /// No es el programa, sino su código fuente o su manual.
    pub aparte: bool,
    /// Es un sistema entero, para otro ordenador o una máquina virtual: «Ubuntu».
    pub sistema_entero: bool,
}

impl Programa {
    /// Para qué sistemas es, también si lo dice con otras palabras.
    #[must_use]
    pub fn para_que(&self) -> &[Sistema] {
        if self.para_pc {
            &[Sistema::Windows]
        } else {
            &self.sistemas
        }
    }

    /// ¿Dice ser para ese sistema?
    #[must_use]
    pub fn es_para(&self, sistema: Sistema) -> bool {
        self.sistemas.contains(&sistema)
    }

    /// «OpenTTD 15.3», «Linux Mint 22.3 Cinnamon»; nada si lo que hay detrás del nombre es demasiado para leerlo.
    #[must_use]
    pub fn llamado(&self, nombre: &str) -> Option<String> {
        const CABEN: usize = 3;
        if nombre.is_empty() || self.detalle.len() > CABEN {
            return None;
        }
        let mut dicho = nombre.to_owned();
        if let Some(v) = &self.version {
            dicho.push_str(&format!(" {v}"));
        }
        for p in &self.detalle {
            dicho.push(' ');
            dicho.push_str(p);
        }
        Some(dicho)
    }

    /// ¿Es ese el nombre que se ha sacado de aquí?
    #[must_use]
    pub fn se_llama_asi(&self, titulo: &str) -> bool {
        self.llamado(&self.nombre).as_deref() == Some(titulo)
    }

    /// Con qué se junta con sus otras copias: el mismo programa y la misma versión, sea para el ordenador que sea.
    #[must_use]
    pub fn llave(&self) -> Option<String> {
        let version = self.version.as_ref()?;
        if self.familia.is_empty() {
            return None;
        }
        let mut detalle: Vec<String> = self.detalle.iter().map(|p| llana(p)).collect();
        detalle.sort_unstable();
        detalle.dedup();
        let numeros: Vec<String> = version.justos().iter().map(u32::to_string).collect();
        let previa = version
            .previa
            .map(|(cual, n)| format!("{}{n}", cual.palabra()))
            .unwrap_or_default();
        let aparte = if self.aparte { "|aparte" } else { "" };
        Some(format!(
            "{}|{}{previa}|{}{aparte}",
            self.familia,
            numeros.join("."),
            detalle.join(" ")
        ))
    }
}

/// Cómo se llaman los sistemas que se conocen, para entender uno mal escrito.
pub fn sistemas() -> impl Iterator<Item = &'static str> {
    /// Los que se escriben separados.
    const SEPARADOS: [&str; 4] = ["linux mint", "arch linux", "kali linux", "void linux"];
    ENTEROS.iter().chain(&SEPARADOS).copied()
}

/// Sistemas enteros. Que sean de Linux no los hace programas para Linux.
const ENTEROS: [&str; 36] = [
    "ubuntu",
    "kubuntu",
    "xubuntu",
    "lubuntu",
    "edubuntu",
    "debian",
    "fedora",
    "linuxmint",
    "archlinux",
    "manjaro",
    "opensuse",
    "gentoo",
    "slackware",
    "zorin",
    "antix",
    "nixos",
    "kali",
    "endeavouros",
    "almalinux",
    "centos",
    "proxmox",
    "raspios",
    "freebsd",
    "openbsd",
    "netbsd",
    "ghostbsd",
    "haiku",
    "reactos",
    "freedos",
    "bazzite",
    "cachyos",
    "knoppix",
    "voidlinux",
    "tailsos",
    "mxlinux",
    "elementaryos",
];

/// Los que se llaman como otras cosas: solo lo son con su apellido, «Arch Linux», «Pop OS».
const CON_APELLIDO: [&str; 12] = [
    "mint",
    "arch",
    "pop",
    "mx",
    "void",
    "tails",
    "parrot",
    "alpine",
    "elementary",
    "solus",
    "rocky",
    "deepin",
];

/// Cómo viene, y no qué es, esté donde esté.
const DE_LA_COPIA: [&str; 27] = [
    "setup",
    "installer",
    "install",
    "instalador",
    "portable",
    "standalone",
    "generic",
    "gog",
    "netinstaller",
    "msvc",
    "bit",
    "bits",
    "64",
    "32",
    "86",
    "exe",
    "msi",
    "dmg",
    "zip",
    "rar",
    "7z",
    "tar",
    "gz",
    "xz",
    "deb",
    "rpm",
    "apple",
];

/// Lo mismo, si va detrás de la versión o entre paréntesis. Delante es del nombre: «Docker Desktop».
const DE_LA_COPIA_DETRAS: [&str; 48] = [
    "archive",
    "binary",
    "binaries",
    "edition",
    "file",
    "v7a",
    "v8a",
    "release",
    "final",
    "stable",
    "full",
    "desktop",
    "latest",
    "lts",
    "for",
    "para",
    "de",
    "the",
    "and",
    "with",
    "free",
    "download",
    "multilingual",
    "multi",
    "ml",
    "english",
    "spanish",
    "espanol",
    "official",
    "oficial",
    "torrent",
    "eng",
    "rus",
    "esp",
    "spa",
    "ita",
    "ger",
    "fre",
    "en",
    "es",
    "fr",
    "it",
    "us",
    "usa",
    "europe",
    "world",
    "build",
    "version",
];

/// Lo que lo acompaña y no se abre.
const APARTE: [&str; 7] = [
    "source",
    "sources",
    "src",
    "sourcecode",
    "fuente",
    "fuentes",
    "manual",
];

/// Extensiones de lo que se reparte, también de dos en dos: «.tar.xz».
const EXTENSIONES: [&str; 40] = [
    "exe", "msi", "msix", "appx", "dmg", "pkg", "deb", "rpm", "appimage", "flatpak", "snap", "apk",
    "xapk", "apks", "ipa", "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "bz2", "zst", "iso",
    "img", "torrent", "app", "nsp", "xci", "nsz", "gb", "gbc", "gba", "nes", "sfc", "smc", "z64",
    "nds", "jar",
];

/// Un nombre entero, para comparar: «Linux Mint» y «linuxmint» son el mismo.
#[must_use]
pub fn junto(nombre: &str) -> String {
    nombre.split_whitespace().map(llana).collect()
}

/// Una palabra sin tildes ni mayúsculas ni signos. El más es de su nombre: «Notepad++» no es «Notepad».
fn llana(p: &str) -> String {
    plegar(&p.replace('+', "plus"))
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Lee el nombre con el que se reparte un programa o un juego. En un juego, un número suelto es de su nombre: «Doom 3».
#[must_use]
pub fn leer(titulo: &str, categoria: Category) -> Programa {
    let de_juego = categoria == Category::Games;
    let mut p = Programa::default();
    let (nombre, extensiones) = sin_extensiones(piezas::sin_sitio(titulo).trim());
    // Un «.pkg» también es como se reparte lo de una PlayStation, que lo dice con su número de serie.
    let play = de_playstation(titulo);
    for e in extensiones.iter().filter(|e| play.is_none() || *e != "pkg") {
        poner(&mut p.sistemas, Sistema::de_extension(e));
    }
    let consola = play
        .or_else(|| maquina(titulo).filter(|m| de_juego && !matches!(*m, "Android" | "iPhone")));
    if let Some(cual) = consola {
        poner(&mut p.sistemas, Some(Sistema::Maquina(cual)));
    }
    let entero = nombre;
    let trozos = trozos(entero);
    // «Doom 3 v1.3»: con otra detrás que lo es a las claras, el número suelto es del nombre.
    let hay_otra = |desde: usize| {
        let resto = trozos.iter().skip(desde);
        resto.map(|t| t.texto).any(es_version_clara)
    };
    let mut puestos: Vec<&Trozo<'_>> = Vec::new();
    let mut chips: Vec<Chip> = Vec::new();
    let mut i = 0;
    while let Some(t) = trozos.get(i) {
        let palabra = llana(t.texto);
        let siguiente = trozos.get(i + 1).map(|t| llana(t.texto));
        i += 1;
        if palabra.is_empty() {
            continue;
        }
        // «x86_64» y «64 bit» llegan partidos.
        if palabra == "x86" && siguiente.as_deref() == Some("64") {
            chips.push(Chip::Intel);
            i += 1;
            continue;
        }
        if let ("64" | "32", Some("bit" | "bits")) = (palabra.as_str(), siguiente.as_deref()) {
            chips.push(if palabra == "64" {
                Chip::Intel
            } else {
                Chip::DeAntes
            });
            i += 1;
            continue;
        }
        let empieza = puestos.is_empty() && p.version.is_none();
        if DE_LA_COPIA.contains(&palabra.as_str()) && !(empieza && siguiente.is_none()) {
            continue;
        }
        // «Cross Platform Edition»: para todos.
        if matches!(palabra.as_str(), "multiplatform" | "crossplatform")
            || palabra == "cross" && siguiente.as_deref() == Some("platform")
        {
            for s in [Sistema::Mac, Sistema::Windows, Sistema::Linux] {
                poner(&mut p.sistemas, Some(s));
            }
            i += usize::from(palabra == "cross");
            continue;
        }
        let os_x = palabra == "os" && siguiente.as_deref() == Some("x");
        let sistema = Sistema::de_palabra(&palabra).or(os_x.then_some(Sistema::Mac));
        // «Linux Mint», «Android Studio»: con lo que empieza es su nombre. «Arch Linux», también.
        let apellido = palabra == "linux" && p.version.is_none() && !t.dentro && {
            let antes: Vec<&str> = puestos.iter().map(|t| t.texto).collect();
            es_entero(&antes, true)
        };
        if !empieza && !apellido && (sistema.is_some() || Chip::de_palabra(&palabra).is_some()) {
            poner(&mut p.sistemas, sistema);
            chips.extend(Chip::de_palabra(&palabra));
            // «Mac OS X».
            while (palabra == "mac" || os_x)
                && trozos
                    .get(i)
                    .is_some_and(|t| matches!(llana(t.texto).as_str(), "os" | "x"))
            {
                i += 1;
            }
            continue;
        }
        if !empieza && APARTE.contains(&palabra.as_str()) {
            p.aparte = true;
            i += usize::from(siguiente.as_deref() == Some("code"));
            continue;
        }
        // «VLC for Mac», «0 A.D. Release 27».
        let de_paso = matches!(palabra.as_str(), "for" | "para") && {
            siguiente
                .as_deref()
                .is_some_and(|s| Sistema::de_palabra(s).is_some())
        };
        let anuncia = matches!(palabra.as_str(), "release" | "version" | "build")
            && trozos
                .get(i)
                .is_some_and(|t| t.texto.starts_with(|c: char| c.is_ascii_digit()));
        if !empieza && (de_paso || anuncia) {
            continue;
        }
        if p.version.is_none() && !empieza {
            let anunciada = i >= 2
                && matches!(
                    llana(trozos[i - 2].texto).as_str(),
                    "release" | "version" | "build"
                );
            let suelta = !es_version_clara(t.texto) && previa(&palabra).is_none();
            let del_nombre = suelta && !anunciada && (de_juego || hay_otra(i));
            if !del_nombre && let Some((v, gastados)) = version(&trozos[i - 1..]) {
                p.version = Some(v);
                i += gastados - 1;
                continue;
            }
        }
        let detras = t.dentro || p.version.is_some();
        let numero_suyo = t.dentro && palabra.bytes().all(|b| b.is_ascii_digit());
        if !empieza
            && detras
            && (DE_LA_COPIA_DETRAS.contains(&palabra.as_str())
                || numero_suyo
                || es_un_ano(&palabra))
        {
            continue;
        }
        // «OBS Studio 33.0 - Ubuntu» es para Linux; «Kubuntu 26.10 - Kubuntu» repite su nombre.
        if p.version.is_some() && ENTEROS.contains(&palabra.as_str()) {
            let suyo = es_entero(&puestos.iter().map(|t| t.texto).collect::<Vec<_>>(), false);
            poner(&mut p.sistemas, (!suyo).then_some(Sistema::Linux));
            continue;
        }
        if detras {
            p.detalle.push(t.texto.to_owned());
        } else {
            puestos.push(t);
        }
    }
    p.para_pc = p.sistemas.is_empty() && dice_pc(titulo, de_juego);
    let nombre: Vec<&str> = puestos.iter().map(|t| t.texto).collect();
    p.sistema_entero = es_entero(&nombre, false);
    if p.sistema_entero {
        p.sistemas.clear();
    }
    // Uno para Intel y para Apple Silicon es para los dos; si no, manda lo más concreto, que va detrás.
    let los_dos = chips.contains(&Chip::Arm) && chips.contains(&Chip::Intel);
    p.chip = if los_dos && p.es_para(Sistema::Mac) {
        Some(Chip::Universal)
    } else {
        chips.last().copied()
    };
    p.familia = nombre.iter().map(|t| llana(t)).collect();
    p.nombre = seguido(entero, &puestos).unwrap_or_else(|| nombre.join(" "));
    p
}

/// La consola, por el número de serie de sus discos y descargas: «CUSA00000», «PPSA 00000».
fn de_playstation(titulo: &str) -> Option<&'static str> {
    let llano = titulo.to_ascii_uppercase();
    [("CUSA", "PS4"), ("PPSA", "PS5")]
        .into_iter()
        .find(|(serie, _)| {
            llano.match_indices(serie).any(|(i, _)| {
                let numero = llano[i + serie.len()..].trim_start_matches([' ', '-', '_']);
                let suelto = !llano[..i].ends_with(|c: char| c.is_alphanumeric());
                suelto && numero.bytes().take_while(u8::is_ascii_digit).count() == 5
            })
        })
        .map(|(_, cual)| cual)
}

/// ¿Dice que es para PC? De un juego basta la palabra; de lo que nadie ha clasificado, «[PC]» o «PC Game»: una revista
/// también puede llamarse «PC».
fn dice_pc(titulo: &str, de_juego: bool) -> bool {
    let palabras = crate::publicacion::nombre_llano(titulo);
    let entre_corchetes = ["[pc]", "(pc)", "[pc "]
        .iter()
        .any(|p| titulo.to_ascii_lowercase().contains(p));
    entre_corchetes
        || palabras
            .windows(2)
            .any(|w| w[0] == "pc" && matches!(w[1].as_str(), "game" | "games" | "juego"))
        || de_juego && palabras.iter().skip(1).any(|p| p == "pc" || p == "pcdvd")
}

/// Las palabras del nombre tal como están escritas, si van seguidas: «0 A.D.».
fn seguido(entero: &str, puestos: &[&Trozo<'_>]) -> Option<String> {
    let (primero, ultimo) = (puestos.first()?, puestos.last()?);
    let inicio = primero.sitio;
    let fin = ultimo.sitio + ultimo.texto.len();
    let largo: usize = puestos.iter().map(|t| t.texto.len()).sum();
    // Entre una y otra no hay más que lo que las separa.
    if fin - inicio >= largo + puestos.len() * 3 {
        return None;
    }
    let suyo = &entero[inicio..fin];
    if suyo.contains(' ') {
        // «A.D.» acaba en punto, y lo que sigue no es de la versión.
        let con_punto = suyo.contains('.') && entero[fin..].starts_with('.');
        return Some(format!("{suyo}{}", if con_punto { "." } else { "" }));
    }
    None
}

/// «v14», «15.3»: con uve o con puntos no puede ser otra cosa.
fn es_version_clara(p: &str) -> bool {
    let p = p.to_ascii_lowercase();
    let numero = p.strip_prefix('v').unwrap_or(&p);
    numero.starts_with(|c: char| c.is_ascii_digit()) && (numero.len() < p.len() || p.contains('.'))
}

/// El sistema que se pide al buscar, si se pide con su nombre detrás: «libreoffice windows», «vlc para android».
/// «Linux Mint» y «Android Studio» son nombres.
#[must_use]
pub fn sistema_pedido(texto: &str) -> Option<Sistema> {
    let palabras: Vec<String> = texto
        .split_whitespace()
        .map(llana)
        .filter(|p| !p.is_empty())
        .collect();
    let (ultima, antes) = palabras.split_last()?;
    let antes: Vec<&str> = antes.iter().map(String::as_str).collect();
    let de_uno = es_entero(&antes, ultima == "linux");
    Sistema::de_palabra(ultima).filter(|_| !antes.is_empty() && !de_uno)
}

/// Las palabras con las que se pide lo que `p` es, aunque su nombre lo diga de otra manera: «win64», «.dmg».
#[must_use]
pub fn dicho_de_otra_manera(p: &Programa) -> String {
    let palabras = p.para_que().iter().flat_map(|s| s.palabras());
    palabras.copied().collect::<Vec<_>>().join(" ")
}

/// ¿Es el nombre de un sistema? Quien escribe «krita mac» no busca nada que se llame «mac».
#[must_use]
pub fn dice_un_sistema(palabra: &str) -> bool {
    Sistema::de_palabra(palabra).is_some()
}

/// ¿Es el nombre de un sistema entero? `con_apellido` es que le sigue «Linux».
fn es_entero(nombre: &[&str], con_apellido: bool) -> bool {
    let palabras: Vec<String> = nombre.iter().map(|p| llana(p)).collect();
    let dice = |cual: &str| palabras.iter().any(|p| p == cual);
    let apellido = con_apellido || dice("linux") || dice("os");
    palabras
        .iter()
        .any(|p| ENTEROS.contains(&p.as_str()) || apellido && CON_APELLIDO.contains(&p.as_str()))
}

fn poner(sistemas: &mut Vec<Sistema>, uno: Option<Sistema>) {
    if let Some(s) = uno.filter(|s| !sistemas.contains(s)) {
        sistemas.push(s);
    }
}

fn es_un_ano(p: &str) -> bool {
    p.len() == 4 && p.parse::<u32>().is_ok_and(|a| (1970..2100).contains(&a))
}

/// El nombre sin sus extensiones, y cuáles eran.
fn sin_extensiones(titulo: &str) -> (&str, Vec<String>) {
    let (mut nombre, mut quitadas) = (titulo, Vec::new());
    while let Some((antes, extension)) = nombre.rsplit_once('.') {
        let extension = extension.trim().to_ascii_lowercase();
        if antes.is_empty() || !EXTENSIONES.contains(&extension.as_str()) {
            break;
        }
        quitadas.push(extension);
        nombre = antes;
    }
    (nombre, quitadas)
}

/// Un trozo del nombre, y si va entre paréntesis.
#[derive(Debug)]
struct Trozo<'a> {
    texto: &'a str,
    /// En qué byte empieza.
    sitio: usize,
    dentro: bool,
}

/// Las palabras del nombre. Un punto separa, salvo entre dos cifras: «Blender.4.2.3.x64».
fn trozos(nombre: &str) -> Vec<Trozo<'_>> {
    let mut salida = Vec::new();
    let (mut hondo, mut inicio) = (0_u32, 0);
    let letras: Vec<(usize, char)> = nombre.char_indices().collect();
    let cifra = |i: Option<usize>| {
        i.and_then(|i| letras.get(i))
            .is_some_and(|(_, c)| c.is_ascii_digit())
    };
    for (n, &(i, c)) in letras.iter().enumerate() {
        let punto = c == '.' && !(cifra(n.checked_sub(1)) && cifra(Some(n + 1)));
        if !(punto || c.is_whitespace() || "-_()[]{},;:|/·–—&".contains(c)) {
            continue;
        }
        if inicio < i {
            salida.push(Trozo {
                texto: &nombre[inicio..i],
                sitio: inicio,
                dentro: hondo > 0,
            });
        }
        inicio = i + c.len_utf8();
        match c {
            '(' | '[' | '{' => hondo += 1,
            ')' | ']' | '}' => hondo = hondo.saturating_sub(1),
            _ => {}
        }
    }
    if inicio < nombre.len() {
        salida.push(Trozo {
            texto: &nombre[inicio..],
            sitio: inicio,
            dentro: hondo > 0,
        });
    }
    salida
}

/// La versión con la que empiezan esos trozos y cuántos ocupa: «15.3», «v14», «16.0-beta2», «Alpha 26». Un número suelto
/// lo es si no es un año.
fn version(trozos: &[Trozo<'_>]) -> Option<(Version, usize)> {
    let primero = trozos.first()?.texto.to_ascii_lowercase();
    if previa(&primero).is_some() {
        // «Alpha 26», sin otro número delante, es la vigésimo sexta.
        let cifras = trozos.get(1)?.texto.to_owned();
        let numeros = vec![cifras.parse().ok()?];
        let suya = Version {
            numeros,
            cifras,
            previa: None,
        };
        return Some((suya, 2));
    }
    let con_uve = primero
        .strip_prefix('v')
        .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let texto = con_uve.unwrap_or(&primero);
    let fin = texto
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(texto.len());
    let (cifras, cola) = texto.split_at(fin);
    let numeros: Vec<u32> = cifras
        .split('.')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let suelta = numeros.len() == 1 && con_uve.is_none();
    if suelta && (numeros[0] >= 1900 || matches!(numeros[0], 64 | 32) || !cola.is_empty()) {
        return None;
    }
    // «3.6rc1», «1.4b», «15.0» «beta3», «16.0» «RC» «2».
    let mut gastados = 1;
    let mut prueba = partida(cola);
    if prueba.is_none()
        && let Some(siguiente) = trozos.get(1)
        && let Some((cual, n)) = partida(&siguiente.texto.to_ascii_lowercase())
        && siguiente.texto.len() > 1
    {
        gastados = 2;
        let suyo = trozos.get(2).and_then(|t| t.texto.parse::<u32>().ok());
        prueba = Some(match suyo.filter(|n2| n == 0 && *n2 < 100) {
            Some(n) => {
                gastados = 3;
                (cual, n)
            }
            None => (cual, n),
        });
    }
    Some((
        Version {
            numeros,
            cifras: cifras.to_owned(),
            previa: prueba,
        },
        gastados,
    ))
}

fn previa(p: &str) -> Option<Previa> {
    Some(match p {
        "alpha" | "alfa" => Previa::Alfa,
        "beta" => Previa::Beta,
        "rc" => Previa::Candidata,
        _ => return None,
    })
}

/// «beta3» es la tercera beta; «rc», una candidata.
fn partida(p: &str) -> Option<(Previa, u32)> {
    let fin = p.find(|c: char| c.is_ascii_digit()).unwrap_or(p.len());
    let (palabra, numero) = p.split_at(fin);
    let n = if numero.is_empty() {
        0
    } else {
        numero.parse().ok()?
    };
    previa(palabra.trim_matches(['.', '-'])).map(|cual| (cual, n))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_sabe_que_es_de_windows_o_de_una_consola_aunque_no_lo_diga_asi() {
        let para = |t: &str, c| leer(t, c).para_que().to_vec();
        for titulo in [
            "[PC] Mar abierto (Eng).iso",
            "Mar Abierto MULTi13 PC Grupo.iso",
            "Mar abierto [PC Game].zip",
        ] {
            assert_eq!(
                para(titulo, Category::Games),
                [Sistema::Windows],
                "{titulo}"
            );
        }
        assert_eq!(
            para("Mar.Abierto.CUSA00000.Marea-Grupo.pkg", Category::Games),
            [Sistema::Maquina("PS4")]
        );
        assert_eq!(para("mar_abierto_1_0.pkg", Category::Games), [Sistema::Mac]);
        // El nombre manda, y una revista no es un programa.
        assert_eq!(
            para("Mar abierto PC Linux", Category::Games),
            [Sistema::Linux]
        );
        assert!(para("Revista PC 2009", Category::Otros).is_empty());
        assert!(para("Mar abierto", Category::Games).is_empty());
    }

    #[test]
    fn una_version_se_ensena_como_esta_escrita() {
        let v = |t: &str| leer(t, Category::Programas).version.expect("la dice");
        assert_eq!(v("Faro 1.03").to_string(), "1.03");
        assert!(v("Faro 1.03") < v("Faro 1.30"));
        assert_eq!(v("Faro 26.04"), v("Faro 26.4"));
    }

    fn leido(titulo: &str) -> (String, String, Vec<Sistema>, Option<Chip>) {
        let categoria = if titulo.contains("Doom") {
            Category::Games
        } else {
            Category::Programas
        };
        let p = leer(titulo, categoria);
        let version = p.version.map_or_else(String::new, |v| v.to_string());
        (p.nombre, version, p.sistemas, p.chip)
    }

    /// Nombres tal como los dan eD2k, FOSS Torrents y los demás.
    #[test]
    fn se_sabe_que_es_que_version_y_para_que_ordenador() {
        use Chip::{Arm, DeAntes, Intel, Universal};
        use Sistema::{Android, Linux, Mac, Windows};
        for (titulo, nombre, version, sistemas, chip) in [
            (
                "openttd-15.3-windows-win64.exe",
                "openttd",
                "15.3",
                vec![Windows],
                Some(Intel),
            ),
            (
                "[torrent emule-qt.org] openttd-16.0-macos-universal.dmg",
                "openttd",
                "16.0",
                vec![Mac],
                Some(Universal),
            ),
            (
                "OpenTTD 16.0 - macOS (amd64)",
                "OpenTTD",
                "16.0",
                vec![Mac],
                Some(Intel),
            ),
            (
                "OpenTTD 16.0 - Installer (arm64)",
                "OpenTTD",
                "16.0",
                vec![],
                Some(Arm),
            ),
            (
                "openttd-16.0-beta2-windows-win64.zip",
                "openttd",
                "16.0 beta 2",
                vec![Windows],
                Some(Intel),
            ),
            (
                "setup_openttd_15.3_(64bit)_(89959).exe",
                "openttd",
                "15.3",
                vec![Windows],
                Some(Intel),
            ),
            (
                "openttd-1.0.3-windows-win32.exe",
                "openttd",
                "1.0.3",
                vec![Windows],
                Some(DeAntes),
            ),
            (
                "openttd-jgrpp-0.66-rc1-linux-ubuntu-jammy-amd64.deb",
                "openttd jgrpp",
                "0.66 RC 1",
                vec![Linux],
                Some(Intel),
            ),
            ("OpenTTD v14.1", "OpenTTD", "14.1", vec![], None),
            (
                "Blender 5.2.6 - macOS (Apple Silicon) (arm64)",
                "Blender",
                "5.2.6",
                vec![Mac],
                Some(Arm),
            ),
            (
                "Blender.4.2.3.x64.msi",
                "Blender",
                "4.2.3",
                vec![Windows],
                Some(Intel),
            ),
            (
                "LibreOffice_26.8.4_MacOS_x86-64.dmg",
                "LibreOffice",
                "26.8.4",
                vec![Mac],
                Some(Intel),
            ),
            (
                "VLC for Mac OS X 2.0.1 Intel",
                "VLC",
                "2.0.1",
                vec![Mac],
                Some(Intel),
            ),
            (
                "Docker Desktop 4.50 Windows",
                "Docker Desktop",
                "4.50",
                vec![Windows],
                None,
            ),
            (
                "Notepad++ 8.8.1 Portable (x64)",
                "Notepad++",
                "8.8.1",
                vec![],
                Some(Intel),
            ),
            (
                "0 A.D. Release 27.1 - Windows",
                "0 A.D.",
                "27.1",
                vec![Windows],
                None,
            ),
            (
                "Xonotic 0.8.6 - Cross Platform Edition (amd64)",
                "Xonotic",
                "0.8.6",
                vec![Mac, Windows, Linux],
                Some(Intel),
            ),
            ("0 A.D. Alpha 26", "0 A.D.", "26", vec![], None),
            (
                "Battle for Wesnoth 1.18.6 (Android)",
                "Battle for Wesnoth",
                "1.18.6",
                vec![Android],
                None,
            ),
            ("Doom 3 v1.3", "Doom 3", "1.3", vec![], None),
            ("Doom 3", "Doom 3", "", vec![], None),
            ("Warzone 2100 4.6.1", "Warzone 2100", "4.6.1", vec![], None),
            (
                "OBS Studio 33.0.3 - Ubuntu (x86_64)",
                "OBS Studio",
                "33.0.3",
                vec![Linux],
                Some(Intel),
            ),
            (
                "LibreOffice 26.8.4 - macOS - Apple Sillicon (aarch64)",
                "LibreOffice",
                "26.8.4",
                vec![Mac],
                Some(Arm),
            ),
        ] {
            let espera = (nombre.to_owned(), version.to_owned(), sistemas, chip);
            assert_eq!(leido(titulo), espera, "{titulo}");
        }
    }

    #[test]
    fn un_sistema_entero_no_es_un_programa_para_linux() {
        for titulo in [
            "ubuntu-26.04-desktop-amd64.iso",
            "Linux Mint 22.3 Cinnamon 64bit",
            "Arch Linux 2026.12.01",
            "archlinux-2026.12.01-x86_64.iso",
            "FreeBSD 15.0 amd64",
        ] {
            let p = leer(titulo, Category::Programas);
            assert!(p.sistema_entero && p.sistemas.is_empty(), "{titulo}: {p:?}");
        }
        // «Tails» y «Arch» también son otras cosas.
        for titulo in ["Tails Adventure windows", "Arch Rivals (win64)"] {
            assert!(!leer(titulo, Category::Games).sistema_entero, "{titulo}");
        }
    }

    #[test]
    fn las_versiones_se_comparan_numero_a_numero() {
        let v = |t: &str| {
            leer(&format!("X {t}"), Category::Programas)
                .version
                .expect("la dice")
        };
        for (nueva, vieja) in [
            ("16.0", "15.3"),
            ("15.3", "1.9.2"),
            ("1.41", "1.9"),
            ("14.1", "1.41"),
            ("16.0", "16.0-rc2"),
            ("16.0-rc2", "16.0-beta3"),
            ("16.0-beta3", "16.0-beta2"),
            ("16.0-beta2", "15.3"),
        ] {
            assert!(v(nueva) > v(vieja), "{nueva} / {vieja}");
        }
        assert_eq!(v("15.3"), v("15.3.0"));
    }

    #[test]
    fn el_mismo_programa_y_version_se_juntan_sea_para_lo_que_sea() {
        let llave = |t: &str| leer(t, Category::Programas).llave();
        for (a, b) in [
            (
                "openttd-15.3-windows-win64.exe",
                "OpenTTD 15.3 - macOS (amd64)",
            ),
            (
                "linuxmint-22.3-cinnamon-64bit.iso",
                "Linux Mint 22.3 Cinnamon",
            ),
            ("blender 5.0 macos.dmg", "Blender 5.0 Windows (Portable)"),
        ] {
            assert!(llave(a).is_some() && llave(a) == llave(b), "{a} / {b}");
        }
        for (a, b) in [
            (
                "Linux Mint 22.3 Cinnamon 64bit",
                "Linux Mint 22.3 MATE 64bit",
            ),
            ("openttd-15.3-windows-win64.exe", "openttd-15.3-source.zip"),
            (
                "openttd-16.0-windows-win64.exe",
                "openttd-16.0-beta2-windows-win64.zip",
            ),
            ("openttd-0.66.zip", "openttd-jgrpp-0.66.zip"),
        ] {
            assert_ne!(llave(a), llave(b), "{a} / {b}");
        }
        // Sin versión no se sabe si es la misma.
        assert_eq!(llave("Blender"), None);
    }

    #[test]
    fn el_sistema_se_pide_detras_del_nombre() {
        for (texto, pedido) in [
            ("libreoffice windows", Some(Sistema::Windows)),
            ("vlc para android", Some(Sistema::Android)),
            ("openttd mac", Some(Sistema::Mac)),
            ("linux mint", None),
            ("arch linux", None),
            ("android studio", None),
            ("windows", None),
            ("openttd", None),
        ] {
            assert_eq!(sistema_pedido(texto), pedido, "{texto}");
        }
    }
}
