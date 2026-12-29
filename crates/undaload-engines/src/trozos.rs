//! Comprimidos partidos en varios archivos: cuáles van juntos, por cuál se empieza y cuál falta. Para la
//! persona es una sola cosa, y suelto ninguno sirve de nada.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};

/// Los que se admiten como mucho: con más, el nombre es una casualidad o una trampa.
const MAX_TROZOS: u32 = 5_000;
/// De cuántos de los que faltan se guarda el nombre: con el primero basta para decirlo, y de un solo trozo con
/// un número alto faltarían miles.
const NOMBRADOS: usize = 8;
/// Hasta dónde puede estar el final de un ZIP: su cola y el comentario más largo.
const COLA_ZIP: u64 = 22 + 65_535;

/// Lo más que RAR rellena con ceros al final de un trozo para que todos midan igual.
const RELLENO: usize = 64 << 10;

/// Cómo se llaman los trozos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Esquema {
    /// `x.part1.rar`, `x.part2.rar`…
    Parte,
    /// `x.rar`, `x.r00`, `x.r01`… y tras `x.r99`, `x.s00`.
    RarAntiguo,
    /// `x.z01`, `x.z02`… y el último, `x.zip`.
    ZipAntiguo,
    /// `x.7z.001`, `x.zip.001`, `x.001`: cortado sin más.
    Cortado,
}

/// Lo que dice un nombre: de qué va y qué puesto ocupa, contando desde uno. El último de un ZIP antiguo no
/// dice cuál es.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Puesto {
    esquema: Esquema,
    /// Lo común a todos, como está escrito.
    base: String,
    numero: Option<u32>,
    /// Con cuántas cifras se escribe.
    cifras: usize,
}

fn cifras(t: &str) -> Option<u32> {
    (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        .then(|| t.parse().ok())
        .flatten()
        .filter(|n| *n <= MAX_TROZOS)
}

/// El nombre, partido por su última extensión, si es de las que no cambian de largo en minúsculas.
fn partido(nombre: &str) -> Option<(&str, String)> {
    let (base, extension) = nombre.rsplit_once('.')?;
    (!base.is_empty()).then(|| (base, extension.to_ascii_lowercase()))
}

fn puesto(nombre: &str) -> Option<Puesto> {
    let (base, extension) = partido(nombre)?;
    let en = |esquema, base: &str, numero, cifras| {
        Some(Puesto {
            esquema,
            base: base.to_owned(),
            numero,
            cifras,
        })
    };
    match extension.as_str() {
        "rar" => {
            if let Some((antes, cual)) = partido(base)
                && let Some(n) = cual.strip_prefix("part").and_then(cifras)
                && n > 0
            {
                return en(Esquema::Parte, antes, Some(n), cual.len() - 4);
            }
            en(Esquema::RarAntiguo, base, Some(1), 2)
        }
        "zip" => en(Esquema::ZipAntiguo, base, None, 2),
        // Con tres cifras. «recibo.2024» no es un trozo.
        e if (e.len() == 3 || e.len() > 3 && e.starts_with('0'))
            && cifras(e).is_some_and(|n| n > 0) =>
        {
            en(Esquema::Cortado, base, cifras(e), e.len())
        }
        e => {
            let letra = e.chars().next()?;
            let n = cifras(e.get(1..)?).filter(|_| e.len() == 3)?;
            match letra {
                'z' if n > 0 => en(Esquema::ZipAntiguo, base, Some(n), 2),
                'r'..='y' => {
                    let vuelta = letra as u32 - 'r' as u32;
                    en(Esquema::RarAntiguo, base, Some(vuelta * 100 + n + 2), 2)
                }
                _ => None,
            }
        }
    }
}

impl Puesto {
    /// Lo que comparten los que van juntos. macOS escribe las tildes de dos maneras y no distingue mayúsculas.
    fn clave(&self) -> (Esquema, String) {
        (self.esquema, llano(&self.base))
    }

    /// ¿Basta su nombre para saber que es un trozo?
    fn va_con_otros(&self) -> bool {
        match self.esquema {
            Esquema::Parte => true,
            // «programa-1.0.123» es una versión: lo cortado conserva detrás del nombre su extensión.
            Esquema::Cortado => {
                self.numero == Some(1)
                    || partido(&self.base).is_some_and(|(_, e)| {
                        (2..=5).contains(&e.len()) && e.bytes().any(|b| b.is_ascii_alphabetic())
                    })
            }
            // Con las letras de después de la «r» hay otras cosas.
            Esquema::RarAntiguo => self.numero.is_some_and(|n| (2..=101).contains(&n)),
            // «.z64» solo es un juego de Nintendo 64, y «.z80», una partida de Spectrum.
            Esquema::ZipAntiguo => self.numero.is_some_and(|n| !matches!(n, 64 | 80)),
        }
    }

    /// Cómo se llama el que ocupa el puesto `n`.
    fn nombre(&self, n: u32) -> String {
        let (base, cifras) = (&self.base, self.cifras);
        match self.esquema {
            Esquema::Parte => format!("{base}.part{n:0cifras$}.rar"),
            Esquema::RarAntiguo if n == 1 => format!("{base}.rar"),
            Esquema::RarAntiguo => {
                let letra = char::from(b'r' + u8::try_from((n - 2) / 100).unwrap_or(0));
                format!("{base}.{letra}{:02}", (n - 2) % 100)
            }
            Esquema::ZipAntiguo => format!("{base}.z{n:02}"),
            Esquema::Cortado => format!("{base}.{n:0cifras$}"),
        }
    }

    /// Cómo se llama el conjunto, sin lo que dice el trozo: `x.tar` si es `x.tar.001`.
    fn entero(&self) -> String {
        match self.esquema {
            Esquema::Parte | Esquema::RarAntiguo => format!("{}.rar", self.base),
            Esquema::ZipAntiguo => format!("{}.zip", self.base),
            Esquema::Cortado => self.base.clone(),
        }
    }
}

/// Un nombre para compararlo: macOS escribe las tildes de dos maneras y no distingue mayúsculas.
pub(crate) fn llano(t: &str) -> String {
    objc2_foundation::NSString::from_str(t)
        .precomposedStringWithCanonicalMapping()
        .to_string()
        .to_lowercase()
}

/// Un comprimido partido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conjunto {
    /// Cómo se llama entero: «serie.rar».
    pub nombre: String,
    /// Por el que se empieza a abrir. Si falta, donde estaría.
    pub principal: PathBuf,
    /// Los que hay, por orden.
    pub trozos: Vec<PathBuf>,
    /// Cómo se llaman los primeros que faltan, de los que se sabe que faltan.
    pub faltan: Vec<String>,
    /// Cuántos faltan en total.
    pub cuantos_faltan: usize,
}

impl Conjunto {
    /// Apunta que faltan esos.
    fn poner_los_que_faltan(&mut self, suyo: &Puesto, cuales: impl Iterator<Item = u32>) {
        let mut cuales = cuales.peekable();
        self.faltan.clear();
        while self.faltan.len() < NOMBRADOS
            && let Some(n) = cuales.next()
        {
            self.faltan.push(suyo.nombre(n));
        }
        self.cuantos_faltan = self.faltan.len() + cuales.count();
    }

    /// Qué falta, para la persona.
    #[must_use]
    pub fn falta(&self) -> Option<String> {
        let dicho = |n: &String| format!("«{n}»");
        match &*self.faltan {
            [] => None,
            [uno] => Some(format!("Falta un trozo: {}", dicho(uno))),
            [uno, dos] => Some(format!(
                "Faltan dos trozos: {} y {}",
                dicho(uno),
                dicho(dos)
            )),
            [uno, ..] => Some(format!(
                "Faltan {} trozos: {} y {} más",
                self.cuantos_faltan,
                dicho(uno),
                self.cuantos_faltan - 1
            )),
        }
    }

    /// El principal, o si falta el primero que haya.
    #[must_use]
    pub fn primero(&self) -> &Path {
        if self.trozos.contains(&self.principal) {
            &self.principal
        } else {
            self.trozos.first().unwrap_or(&self.principal)
        }
    }

    /// Los trozos con el nombre por el que los busca quien los abre, si alguno no lo lleva tal cual: en un
    /// disco que distingue las mayúsculas no daría con él.
    pub(crate) fn mal_llamados(&self) -> Option<Vec<(&Path, String)>> {
        let suyo = |r: &Path| r.file_name()?.to_str().map(str::to_owned);
        let principal = suyo(&self.principal)?;
        let molde = puesto(&principal)?;
        // De los RAR y de lo cortado cuenta también cómo está escrita la extensión del primero.
        let mayuscula = principal.rsplit_once('.').is_some_and(|(_, e)| {
            e.chars().any(char::is_alphabetic) && e.chars().all(|c| !c.is_lowercase())
        });
        let bien: Vec<(&Path, String)> = self
            .trozos
            .iter()
            .filter_map(|t| {
                let nombre = suyo(t)?;
                let n = puesto(&nombre)?.numero;
                let esperado = match n {
                    _ if *t == self.principal => principal.clone(),
                    Some(n) if mayuscula => {
                        let hecho = molde.nombre(n);
                        let (base, e) = hecho.rsplit_once('.')?;
                        format!("{base}.{}", e.to_uppercase())
                    }
                    Some(n) => molde.nombre(n),
                    None => principal.clone(),
                };
                Some((t.as_path(), esperado))
            })
            .collect();
        bien.iter()
            .any(|(t, n)| suyo(t).as_ref() != Some(n))
            .then_some(bien)
    }

    /// Lo que ocupan juntos.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.trozos
            .iter()
            .filter_map(|t| t.symlink_metadata().ok())
            .fold(0, |suma, m| suma.saturating_add(m.len()))
    }
}

/// ¿Es, por su nombre, un trozo que no dice nada por sí solo? Un `.rar` o un `.zip` puede ir solo: de esos no
/// se sabe hasta ver si hay más.
#[must_use]
pub fn es_trozo(ruta: &Path) -> bool {
    ruta.file_name()
        .and_then(|n| n.to_str())
        .and_then(puesto)
        .is_some_and(|p| p.va_con_otros())
}

/// ¿Podría ser un trozo? También un `.rar` o un `.zip`, que por el nombre no lo dicen.
pub(crate) fn puede_ser_trozo(ruta: &Path) -> bool {
    ruta.file_name()
        .and_then(|n| n.to_str())
        .and_then(puesto)
        .is_some()
}

/// Cómo se llama entero lo que está partido en trozos como este: agrupa los de una lista sin mirar el disco.
/// Dos trozos del mismo comprimido dan lo mismo.
#[must_use]
pub fn entero(ruta: &Path) -> Option<PathBuf> {
    let suyo = puesto(ruta.file_name()?.to_str()?)?;
    es_trozo(ruta).then(|| ruta.with_file_name(suyo.entero()))
}

/// Junta los que van juntos entre `archivos`, que están en la misma carpeta o en varias. Los que van solos no
/// salen.
#[must_use]
pub fn juntar(archivos: &[&Path]) -> Vec<Conjunto> {
    let mut grupos: BTreeMap<_, Vec<(Puesto, &Path)>> = BTreeMap::new();
    for ruta in archivos.iter().copied() {
        let suyo = ruta.file_name().and_then(|n| n.to_str()).and_then(puesto);
        if let Some(suyo) = suyo {
            let carpeta = ruta.parent().unwrap_or(Path::new(""));
            grupos
                .entry((carpeta, suyo.clave()))
                .or_default()
                .push((suyo, ruta));
        }
    }
    grupos
        .into_values()
        .filter_map(|grupo| conjunto(grupo))
        .collect()
}

fn conjunto(mut grupo: Vec<(Puesto, &Path)>) -> Option<Conjunto> {
    // El último de un ZIP antiguo no tiene número y va detrás de todos.
    grupo.sort_by_key(|(p, _)| p.numero.unwrap_or(u32::MAX));
    grupo.dedup_by_key(|(p, _)| p.numero);
    let (primero, ruta) = grupo.first()?;
    // Un `.rar` o un `.zip` solo no está partido, que se sepa.
    if !grupo.iter().any(|(p, _)| p.va_con_otros()) {
        return None;
    }
    // Van por orden y sin repetir.
    let puestos: Vec<u32> = grupo.iter().filter_map(|(p, _)| p.numero).collect();
    let ultimo = *puestos.last()?;
    let mut falta_el_final = false;
    let principal = if primero.esquema == Esquema::ZipAntiguo {
        let cola = grupo.iter().find(|(p, _)| p.numero.is_none());
        falta_el_final = cola.is_none();
        cola.map_or_else(
            || ruta.with_file_name(primero.entero()),
            |(_, r)| r.to_path_buf(),
        )
    } else if puestos.first() == Some(&1) {
        ruta.to_path_buf()
    } else {
        ruta.with_file_name(primero.nombre(1))
    };
    let mut hecho = Conjunto {
        nombre: primero.entero(),
        principal,
        trozos: grupo.iter().map(|(_, r)| r.to_path_buf()).collect(),
        faltan: Vec::new(),
        cuantos_faltan: 0,
    };
    let no_estan = (1..=ultimo).filter(|n| puestos.binary_search(n).is_err());
    hecho.poner_los_que_faltan(primero, no_estan);
    if falta_el_final {
        hecho.cuantos_faltan += 1;
        if hecho.faltan.len() < NOMBRADOS {
            hecho.faltan.push(primero.entero());
        }
    }
    Some(hecho)
}

/// El comprimido partido del que `ruta` es un trozo, con lo que haya en su carpeta. Nada si va solo. Mira
/// también, en lo que se deja leer, si después del último falta alguno.
#[must_use]
pub fn de(ruta: &Path) -> Option<Conjunto> {
    let suyo = puesto(ruta.file_name()?.to_str()?)?;
    let clave = suyo.clave();
    let carpeta = ruta.parent().filter(|c| !c.as_os_str().is_empty());
    let mut juntos: Vec<PathBuf> = std::fs::read_dir(carpeta.unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .flatten()
        // Un enlace llevaría a leer otra cosa.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            let nombre = e.file_name();
            nombre
                .to_str()
                .and_then(puesto)
                .is_some_and(|p| p.clave() == clave)
        })
        .map(|e| ruta.with_file_name(e.file_name()))
        .collect();
    juntos.sort();
    let mut hecho = juntar(&juntos.iter().map(PathBuf::as_path).collect::<Vec<_>>()).pop();
    if hecho.is_none() && ruta.is_file() && le_falta_algo(&suyo, ruta) {
        // Está solo, pero él mismo dice que es el principio, o el final, de algo mayor.
        hecho = Some(Conjunto {
            nombre: suyo.entero(),
            principal: ruta.to_owned(),
            trozos: vec![ruta.to_owned()],
            faltan: Vec::new(),
            cuantos_faltan: 0,
        });
    }
    let mut hecho = hecho?;
    if hecho.faltan.is_empty() || suyo.esquema == Esquema::ZipAntiguo {
        faltan_despues(&suyo, &mut hecho);
    }
    Some(hecho)
}

/// Los comprimidos partidos que hay en una carpeta, por sus nombres. Lee la carpeta una vez.
pub(crate) fn los_de(carpeta: &Path) -> Vec<Conjunto> {
    let donde = if carpeta.as_os_str().is_empty() {
        Path::new(".")
    } else {
        carpeta
    };
    let mut hay: Vec<PathBuf> = std::fs::read_dir(donde)
        .into_iter()
        .flatten()
        .flatten()
        // Un enlace llevaría a leer otra cosa.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| carpeta.join(e.file_name()))
        .filter(|r| puede_ser_trozo(r))
        .collect();
    hay.sort();
    juntar(&hay.iter().map(PathBuf::as_path).collect::<Vec<_>>())
}

/// ¿Dice por dentro que va con otros? Solo para el que no lo dice con su nombre.
fn le_falta_algo(suyo: &Puesto, ruta: &Path) -> bool {
    match suyo.esquema {
        Esquema::RarAntiguo => sigue_en_otro(ruta) == Some(true),
        Esquema::ZipAntiguo => discos_de_zip(ruta).is_some_and(|n| n > 0),
        Esquema::Parte | Esquema::Cortado => true,
    }
}

/// Añade los que faltan por detrás del último que hay.
fn faltan_despues(suyo: &Puesto, c: &mut Conjunto) {
    match suyo.esquema {
        Esquema::Parte | Esquema::RarAntiguo => {
            let hay = c.trozos.len() as u32;
            if c.trozos
                .last()
                .is_some_and(|u| sigue_en_otro(u) == Some(true))
            {
                c.poner_los_que_faltan(suyo, std::iter::once(hay + 1));
            }
        }
        Esquema::ZipAntiguo => {
            let Some(discos) = discos_de_zip(&c.principal) else {
                return;
            };
            let hay: Vec<u32> = c
                .trozos
                .iter()
                .filter_map(|t| puesto(t.file_name()?.to_str()?)?.numero)
                .collect();
            let no_estan = (1..=discos.min(MAX_TROZOS)).filter(|n| !hay.contains(n));
            c.poner_los_que_faltan(suyo, no_estan);
        }
        Esquema::Cortado => {
            let Some(total) = c.trozos.first().and_then(|p| largo_de_7z(p)) else {
                return;
            };
            let uno = c
                .trozos
                .first()
                .and_then(|p| p.metadata().ok())
                .map_or(0, |m| m.len());
            let hay = c.bytes();
            if hay < total && uno > 0 {
                let cuantos = u32::try_from(total.div_ceil(uno)).unwrap_or(MAX_TROZOS);
                let desde = c.trozos.len() as u32 + 1;
                c.poner_los_que_faltan(suyo, desde..=cuantos.clamp(desde, MAX_TROZOS));
            }
        }
    }
}

/// Lo que tiene que medir un 7z entero, según su cabecera.
fn largo_de_7z(primero: &Path) -> Option<u64> {
    let mut c = [0; 32];
    File::open(primero).ok()?.read_exact_at(&mut c, 0).ok()?;
    let numero = |en: usize| u64::from_le_bytes(c[en..en + 8].try_into().unwrap_or_default());
    c.starts_with(b"7z\xbc\xaf\x27\x1c")
        .then(|| 32u64.saturating_add(numero(12)).saturating_add(numero(20)))
}

/// Cuántos trozos van antes del final de un ZIP partido.
fn discos_de_zip(ultimo: &Path) -> Option<u32> {
    let mut f = File::open(ultimo).ok()?;
    let largo = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(largo.saturating_sub(COLA_ZIP)))
        .ok()?;
    let mut cola = Vec::new();
    f.take(COLA_ZIP).read_to_end(&mut cola).ok()?;
    let en = cola.windows(4).rposition(|v| v == b"PK\x05\x06")?;
    let discos = u16::from_le_bytes([*cola.get(en + 4)?, *cola.get(en + 5)?]);
    if discos != u16::MAX {
        return Some(discos.into());
    }
    // Con ZIP64 el número va en su propio final, y antes en quien dice dónde está.
    let antes = cola
        .get(..en)?
        .windows(4)
        .rposition(|v| v == b"PK\x06\x07")?;
    let total = cola.get(antes + 16..antes + 20)?;
    Some(u32::from_le_bytes(total.try_into().ok()?).saturating_sub(1))
}

/// ¿Dice el final de este RAR que sigue en otro trozo? Nada si no se deja leer: va cifrado o está cortado.
fn sigue_en_otro(ruta: &Path) -> Option<bool> {
    let f = File::open(ruta).ok()?;
    let largo = f.metadata().ok()?.len();
    let mut marca = [0; 8];
    f.read_exact_at(&mut marca, 0).ok()?;
    if marca.starts_with(b"Rar!\x1a\x07\x01\x00") {
        // Su última cabecera es «tamaño 3, tipo 5, sus marcas y las del final», y detrás puede ir relleno.
        let mut cola = vec![0; RELLENO.min(usize::try_from(largo).ok()?)];
        let desde = largo - cola.len() as u64;
        f.read_exact_at(&mut cola, desde).ok()?;
        let fin = cola.iter().rposition(|b| *b != 0)?;
        let hasta = &cola[..=fin];
        return if hasta.ends_with(&[3, 5, 4, 1]) {
            Some(true)
        } else {
            hasta.ends_with(&[3, 5, 4]).then_some(false)
        };
    }
    if !marca.starts_with(b"Rar!\x1a\x07\x00") {
        return None;
    }
    // En los de antes el final mide según lo que lleve: suma, tipo 0x7B, marcas y tamaño.
    let mut cola = [0; 20];
    f.read_exact_at(&mut cola, largo.checked_sub(20)?).ok()?;
    (0..=cola.len() - 7).rev().find_map(|i| {
        let mide = usize::from(u16::from_le_bytes([cola[i + 5], cola[i + 6]]));
        (cola[i + 2] == 0x7B && mide == cola.len() - i).then(|| cola[i + 3] & 1 != 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn juntos(nombres: &[&str]) -> Vec<Conjunto> {
        juntar(&nombres.iter().map(Path::new).collect::<Vec<_>>())
    }

    /// Con un nombre cualquiera se podría hacer que la lista escribiera miles de nombres en cada fotograma.
    #[test]
    fn de_uno_con_un_numero_alto_se_cuentan_los_que_faltan_y_se_nombran_pocos() {
        let solo = &juntos(&["s.part5000.rar"])[0];
        assert_eq!((solo.cuantos_faltan, solo.faltan.len()), (4_999, NOMBRADOS));
        let dos = &juntos(&["s.part1.rar", "s.part5000.rar"])[0];
        assert_eq!(dos.cuantos_faltan, 4_998);
        assert_eq!(dos.faltan[0], "s.part2.rar");
        let dicho = dos.falta().unwrap();
        assert_eq!(dicho, "Faltan 4998 trozos: «s.part2.rar» y 4997 más");
    }

    #[test]
    fn junta_cada_uno_con_los_suyos_y_dice_cual_falta() {
        let casos: [(&[&str], &str, &str, &[&str]); 9] = [
            (
                &["s.part02.rar", "s.part01.rar", "S.PART03.RAR"],
                "s.rar",
                "s.part01.rar",
                &[],
            ),
            (
                &["s.part1.rar", "s.part4.rar"],
                "s.rar",
                "s.part1.rar",
                &["s.part2.rar", "s.part3.rar"],
            ),
            (&["s.r01", "s.rar", "s.r00"], "s.rar", "s.rar", &[]),
            (&["s.r01", "s.r00"], "s.rar", "s.rar", &["s.rar"]),
            (&["s.rar", "s.r01"], "s.rar", "s.rar", &["s.r00"]),
            (&["a.7z.001", "a.7z.003"], "a.7z", "a.7z.001", &["a.7z.002"]),
            (&["a.zip", "a.z02"], "a.zip", "a.zip", &["a.z01"]),
            (&["a.z01"], "a.zip", "a.zip", &["a.zip"]),
            (
                &["peli.mkv.002"],
                "peli.mkv",
                "peli.mkv.001",
                &["peli.mkv.001"],
            ),
        ];
        for (hay, nombre, principal, faltan) in casos {
            let fin = juntos(hay);
            assert_eq!(fin.len(), 1, "{hay:?}");
            assert_eq!(fin[0].nombre, nombre, "{hay:?}");
            assert_eq!(fin[0].principal, Path::new(principal), "{hay:?}");
            assert_eq!(fin[0].faltan, faltan, "{hay:?}");
            assert_eq!(fin[0].trozos.len(), hay.len(), "{hay:?}");
        }
        // Tras el `.r99` va el `.s00`.
        let muchos: Vec<String> = std::iter::once("s.rar".to_owned())
            .chain((0..100).map(|n| format!("s.r{n:02}")))
            .chain(["s.s00".to_owned(), "s.s02".to_owned()])
            .collect();
        let fin = juntar(&muchos.iter().map(Path::new).collect::<Vec<_>>());
        assert_eq!(fin[0].faltan, ["s.s01"]);
    }

    #[test]
    fn lo_que_va_solo_no_se_junta() {
        for solos in [
            &["a.rar", "b.rar"][..],
            &["a.zip"],
            &["a.part0.rar", "foto.jpg", "año 2024", "1.2.3", "v1.0"],
            &[
                "x/a.part1.rar.txt",
                "nota.r1",
                "nota.r123",
                "partida.x01",
                "juego.z64",
            ],
            &["programa-1.0.123", "recibo.2024", "recibo.2025"],
        ] {
            assert!(juntos(solos).is_empty(), "{solos:?}");
        }
        // Dos comprimidos distintos en la misma carpeta, y el mismo nombre en dos carpetas.
        assert_eq!(juntos(&["a.part1.rar", "b.part1.rar"]).len(), 2);
        assert_eq!(juntos(&["x/a.part1.rar", "y/a.part2.rar"]).len(), 2);
        assert!(es_trozo(Path::new("a.r00")) && es_trozo(Path::new("a.7z.001")));
        assert!(!es_trozo(Path::new("a.rar")) && !es_trozo(Path::new("a.zip")));
        // Un nombre que quiere hacer contar hasta el infinito no cuenta.
        assert!(juntos(&["a.part4000000000.rar", "a.99999999"]).is_empty());
    }

    #[test]
    fn las_tildes_y_las_mayusculas_no_separan() {
        let fin = juntos(&["canción.part1.rar", "cancio\u{301}n.part2.rar"]);
        assert_eq!(fin.len(), 1);
        assert_eq!(fin[0].trozos.len(), 2);
        assert_eq!(
            entero(Path::new("d/Serie.part2.rar")),
            Some(PathBuf::from("d/Serie.rar"))
        );
        assert_eq!(entero(Path::new("d/Serie.rar")), None);
    }

    #[test]
    fn dice_que_falta() {
        let falta = |hay: &[&str]| juntos(hay)[0].falta();
        assert_eq!(falta(&["a.part1.rar", "a.part2.rar"]), None);
        assert_eq!(
            falta(&["a.part1.rar", "a.part3.rar"]).as_deref(),
            Some("Falta un trozo: «a.part2.rar»")
        );
        assert_eq!(
            falta(&["a.part1.rar", "a.part5.rar"]).as_deref(),
            Some("Faltan 3 trozos: «a.part2.rar» y 2 más")
        );
    }
}
