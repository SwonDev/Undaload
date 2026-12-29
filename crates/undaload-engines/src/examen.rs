//! Analizar lo que la persona quiera: un archivo, una carpeta o un disco entero, haya venido de donde haya venido.
//!
//! Solo se mira. A diferencia de [`crate::verificacion`], que cuida de lo que baja la app, aquí nada se aparta, ni
//! se le quita ningún permiso, ni se apunta en ninguna descarga: lo que se encuentra se cuenta, y lo que se hace con
//! ello lo dice la persona. Lo que no se ha mirado consta con su porqué.

use std::collections::VecDeque;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::biblioteca::SF_DATALESS;
use crate::escaneo_local::{EstadoClamscan, NOTA_SIN_ANTIVIRUS, sin_remedio};
use crate::fallos::Diciendo as _;
use crate::gate::{Decision, Gate, Mirada, Previo, Reporte};
use crate::hash;
use crate::instantanea::{Instantanea, Juntas};
use crate::salud::tirar;
use crate::verificacion::{Grupos, de_otras};

/// Archivos que se miran de una vez: cargar las firmas cuesta segundos, y con más tardaría en poder pararse.
const TANDA: usize = 60;
/// Y lo que pueden sumar: cada uno se lee entero.
const TANDA_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Lo que se enseña de cada lista. Lo demás se cuenta.
const EN_LISTA: usize = 200;
/// El disco de arranque, sin el sistema: ese volumen lo sella y lo comprueba Apple en cada arranque.
const DATOS: &str = "/System/Volumes/Data";
/// Lo que no son archivos de nadie, o no se puede leer mientras se usa.
const APARTE: [&str; 6] = [
    "/dev",
    "/private/var/vm",
    "/private/var/db",
    "/private/var/folders",
    "/.Spotlight-V100",
    "/.fseventsd",
];

/// Algo que no se da por bueno.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encontrado {
    pub ruta: PathBuf,
    /// La huella de lo que se miró.
    pub sha256: String,
    /// Para la persona.
    pub por_que: Vec<String>,
}

/// Algo que no se ha podido mirar, o no entero.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinMirar {
    pub ruta: PathBuf,
    pub por_que: String,
}

/// Lo que ha salido.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Informe {
    /// Qué se pidió mirar.
    pub que: PathBuf,
    /// En segundos Unix.
    pub empezo: i64,
    pub acabo: i64,
    pub mirados: usize,
    pub bytes: u64,
    /// Con malware. No se ha tocado nada.
    pub malos: Vec<Encontrado>,
    /// Raros, sin que se sepa que sean malos.
    pub dudosos: Vec<Encontrado>,
    pub sin_mirar: Vec<SinMirar>,
    /// Los que hay de verdad en cada lista, si son más de los que caben.
    pub cuantos_malos: usize,
    pub cuantos_dudosos: usize,
    pub cuantos_sin_mirar: usize,
    /// Solo están en iCloud: leerlos los bajaría.
    pub en_nube: usize,
    /// Lo que la persona ha dicho que no se mire.
    pub excluidos: usize,
    /// Los que no han cambiado desde la vez anterior, que salió completa.
    pub iguales: usize,
    /// Lo paró la persona.
    pub parado: bool,
    /// La lista de virus con la que se comparó, en segundos Unix. Nada si no se pudo usar el antivirus.
    pub firmas: Option<u64>,
    /// Lo miró también el antivirus.
    pub con_antivirus: bool,
}

impl Informe {
    /// ¿Vale para no repetir lo que no haya cambiado?
    #[must_use]
    pub fn completo(&self) -> bool {
        !self.parado && self.con_antivirus && self.acabo > 0
    }

    fn malo(&mut self, e: Encontrado) {
        self.cuantos_malos += 1;
        // Lo malo cabe siempre: es lo que hay que ver.
        self.malos.push(e);
    }

    fn dudoso(&mut self, e: Encontrado) {
        self.cuantos_dudosos += 1;
        if self.dudosos.len() < EN_LISTA {
            self.dudosos.push(e);
        }
    }

    fn falta(&mut self, ruta: &Path, por_que: impl Into<String>) {
        self.cuantos_sin_mirar += 1;
        if self.sin_mirar.len() < EN_LISTA {
            self.sin_mirar.push(SinMirar {
                ruta: ruta.to_owned(),
                por_que: por_que.into(),
            });
        }
    }
}

/// Por dónde va, y si hay que dejarlo. Se mira desde otro hilo.
#[derive(Debug, Default)]
pub struct Avance {
    parar: AtomicBool,
    mirados: AtomicUsize,
    bytes: AtomicU64,
    malos: AtomicUsize,
}

impl Avance {
    pub fn parar(&self) {
        self.parar.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn parado(&self) -> bool {
        self.parar.load(Ordering::Relaxed)
    }

    /// Los mirados, lo que suman y los que tienen malware.
    #[must_use]
    pub fn cuentas(&self) -> (usize, u64, usize) {
        (
            self.mirados.load(Ordering::Relaxed),
            self.bytes.load(Ordering::Relaxed),
            self.malos.load(Ordering::Relaxed),
        )
    }

    /// Uno por la mitad, para las escenas.
    #[must_use]
    pub fn de_muestra(mirados: usize, bytes: u64, malos: usize) -> Self {
        Self {
            parar: AtomicBool::new(false),
            mirados: AtomicUsize::new(mirados),
            bytes: AtomicU64::new(bytes),
            malos: AtomicUsize::new(malos),
        }
    }

    fn poner(&self, i: &Informe) {
        self.mirados.store(i.mirados, Ordering::Relaxed);
        self.bytes.store(i.bytes, Ordering::Relaxed);
        self.malos.store(i.cuantos_malos, Ordering::Relaxed);
    }
}

/// Qué se mira.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Encargo {
    pub que: PathBuf,
    /// Lo que no se mira, con todo lo que tenga dentro.
    pub menos: Vec<PathBuf>,
    /// Desde cuándo tiene que haber cambiado algo para volver a mirarlo, en segundos Unix.
    pub cambiado_desde: Option<i64>,
}

/// Los archivos de una carpeta, según se piden: de un disco entero no caben en una lista.
struct Recorrido<'a> {
    pendientes: Vec<PathBuf>,
    /// De qué disco es: lo que haya montado dentro es otro.
    disco: u64,
    encargo: &'a Encargo,
}

impl<'a> Recorrido<'a> {
    fn nuevo(encargo: &'a Encargo) -> std::io::Result<Self> {
        let raiz = if encargo.que == Path::new("/") {
            PathBuf::from(DATOS)
        } else {
            encargo.que.clone()
        };
        // Lo elegido puede ser un enlace; lo de dentro no se sigue.
        let raiz = raiz.canonicalize()?;
        Ok(Self {
            disco: raiz.metadata()?.dev(),
            pendientes: vec![raiz],
            encargo,
        })
    }

    fn excluido(&self, ruta: &Path) -> bool {
        self.encargo.menos.iter().any(|m| ruta.starts_with(m))
    }

    /// El siguiente archivo, con lo que mide. Lo que se salta queda en el informe.
    fn siguiente(&mut self, i: &mut Informe) -> Option<(PathBuf, u64)> {
        while let Some(ruta) = self.pendientes.pop() {
            // La misma ruta que ve la persona, y la que ha escrito al excluir algo.
            let ruta = match ruta.strip_prefix(DATOS) {
                Ok(suya) if !suya.as_os_str().is_empty() => Path::new("/").join(suya),
                _ => ruta,
            };
            if APARTE.iter().any(|a| ruta.starts_with(a))
                && !self.encargo.que.starts_with("/private")
            {
                continue;
            }
            if self.excluido(&ruta) {
                i.excluidos += 1;
                continue;
            }
            let m = match ruta.symlink_metadata() {
                Ok(m) => m,
                Err(e) => {
                    i.falta(&ruta, crate::fallos::causa(&e));
                    continue;
                }
            };
            if m.st_flags() & SF_DATALESS != 0 {
                i.en_nube += 1;
            } else if m.is_dir() {
                if m.dev() != self.disco {
                    i.falta(&ruta, "es otro disco: analízalo aparte");
                    continue;
                }
                match std::fs::read_dir(&ruta) {
                    Ok(dentro) => {
                        let mut hijos: Vec<PathBuf> = dentro.flatten().map(|e| e.path()).collect();
                        hijos.sort_unstable_by(|a, b| b.cmp(a));
                        self.pendientes.extend(hijos);
                    }
                    Err(e) => i.falta(&ruta, sin_permiso(&e)),
                }
            } else if m.is_file() {
                let cambio = m.mtime().max(m.ctime());
                if self.encargo.cambiado_desde.is_some_and(|d| cambio < d) {
                    i.iguales += 1;
                    continue;
                }
                return Some((ruta, m.len()));
            }
        }
        None
    }
}

fn sin_permiso(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        "macOS no deja leerla. Para mirarla, da a Undaload «Acceso total al disco» en Ajustes del Sistema"
            .to_owned()
    } else {
        crate::fallos::causa(e)
    }
}

fn ahora() -> i64 {
    let desde = SystemTime::now().duration_since(UNIX_EPOCH);
    desde.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Mira lo encargado y cuenta lo que ha visto. No mueve, no borra ni cambia nada.
///
/// # Errors
/// Si lo que se pide mirar no está o no se puede leer.
pub async fn mirar(gate: &Gate, encargo: &Encargo, avance: &Avance) -> crate::Result<Informe> {
    let mut i = Informe {
        que: encargo.que.clone(),
        empezo: ahora(),
        ..Informe::default()
    };
    let mut recorrido = Recorrido::nuevo(encargo)?;
    loop {
        let mut tanda: Vec<(PathBuf, String)> = Vec::new();
        let mut suman = 0;
        while tanda.len() < TANDA && suman < TANDA_BYTES && !avance.parado() {
            let Some((ruta, bytes)) = recorrido.siguiente(&mut i) else {
                break;
            };
            suman += bytes;
            let nombre = ruta.file_name().unwrap_or_default();
            let nombre = nombre.to_string_lossy().into_owned();
            tanda.push((ruta, nombre));
        }
        if avance.parado() {
            i.parado = true;
            break;
        }
        if tanda.is_empty() {
            break;
        }
        i.bytes += suman;
        una_tanda(gate, tanda, &mut i, avance).await;
        avance.poner(&i);
    }
    i.acabo = ahora();
    i.firmas = gate
        .escaneo()
        .firmas()
        .filter(|_| i.con_antivirus)
        .and_then(crate::firmas::Firmas::fecha);
    Ok(i)
}

async fn una_tanda(gate: &Gate, tanda: Vec<(PathBuf, String)>, i: &mut Informe, avance: &Avance) {
    // Se mira la foto de cada uno: el original ni se abre para escribir.
    let fotos: Vec<crate::Result<Instantanea>> =
        tanda.iter().map(|(r, _)| Instantanea::tomar(r)).collect();
    let ajenos = de_otras(&tanda);
    let grupos = Grupos::de(&tanda, &fotos, &ajenos);
    let mut sueltos: Vec<(usize, PathBuf)> = Vec::new();
    let mut paquetes: VecDeque<(usize, PathBuf)> = VecDeque::new();
    for (n, foto) in fotos.iter().enumerate() {
        let Ok(foto) = foto else { continue };
        // De los trozos de uno partido habla el primero.
        if grupos.sigue_a_otro(n) {
            continue;
        }
        let juntas = grupos.juntas(n);
        let que = Mirada {
            foto,
            nombre: Path::new(&tanda[n].1),
            juntas,
        };
        if gate.sabido(&que).is_ok_and(|s| s.is_some()) {
            continue;
        }
        let ruta = juntas.map_or_else(|| foto.ruta(), Juntas::ruta).to_owned();
        if gate.escaneo().por_dentro(&ruta) {
            paquetes.push_back((n, ruta));
        } else {
            sueltos.push((n, foto.ruta().to_owned()));
        }
    }
    let mut previos: std::collections::HashMap<usize, Previo> = std::collections::HashMap::new();
    let rutas: Vec<PathBuf> = sueltos.iter().map(|(_, r)| r.clone()).collect();
    if !rutas.is_empty()
        && let Some(lote) = gate.escaneo().escanear_clamscan_lote(&rutas)
    {
        let estados = lote.unwrap_or_else(|e| {
            undaload_sistema::diario::anotar("antivirus", e);
            vec![EstadoClamscan::NoAnalizado(NOTA_SIN_ANTIVIRUS.to_owned()); rutas.len()]
        });
        let suyos = sueltos.iter().map(|(n, _)| *n).zip(estados);
        previos.extend(suyos.map(|(n, e)| (n, Previo::Clamscan(e))));
    }
    if !paquetes.is_empty() && !avance.parado() {
        let rutas: Vec<&Path> = paquetes.iter().map(|(_, r)| r.as_path()).collect();
        let vistos = gate.escaneo().escanear_varios_por_dentro(&rutas);
        for ((n, _), visto) in paquetes.iter().zip(vistos) {
            // El que falla se intenta otra vez él solo, y si vuelve a fallar se dice de él.
            if let Ok(visto) = visto {
                previos.insert(*n, Previo::PorDentro(visto));
            }
        }
    }
    for (n, (ruta, nombre)) in tanda.iter().enumerate() {
        if avance.parado() {
            return;
        }
        if grupos.sigue_a_otro(n) {
            i.mirados += 1;
            continue;
        }
        let foto = match &fotos[n] {
            Ok(foto) => foto,
            Err(e) => {
                i.falta(ruta, crate::fallos::causa(e));
                continue;
            }
        };
        let que = Mirada {
            foto,
            nombre: Path::new(nombre),
            juntas: grupos.juntas(n),
        };
        match gate.mirar(&que, None, previos.remove(&n)).await {
            Ok(reporte) => apuntar(gate, i, ruta, reporte),
            Err(e) => i.falta(ruta, crate::fallos::causa(&e)),
        }
        avance.poner(i);
    }
}

fn apuntar(gate: &Gate, i: &mut Informe, ruta: &Path, r: Reporte) {
    i.mirados += 1;
    i.con_antivirus |= r.fuentes.iter().any(|f| f == "clamscan");
    let suyo = || Encontrado {
        ruta: ruta.to_owned(),
        sha256: r.sha256.clone(),
        por_que: r.por_que.clone(),
    };
    match r.decision {
        // Lo que la persona ya recuperó sabiendo lo que era no se le vuelve a decir como nuevo.
        Decision::Cuarentena if gate.store().se_recupero(&r.sha256).unwrap_or(false) => {
            i.dudoso(suyo());
        }
        Decision::Cuarentena => i.malo(suyo()),
        Decision::PedirMasScan if r.parcial => {
            let por_que = r.por_que.first().or(r.notas.first()).cloned();
            i.falta(
                ruta,
                por_que.unwrap_or_else(|| "no se ha podido mirar entero".to_owned()),
            );
        }
        Decision::PedirMasScan => i.dudoso(suyo()),
        Decision::Instalar if r.parcial => {
            let grande = r.notas.iter().find(|n| sin_remedio(n));
            let por_que = grande.or(r.por_que.first()).or(r.notas.first()).cloned();
            i.falta(
                ruta,
                por_que.unwrap_or_else(|| "no se ha podido mirar entero".to_owned()),
            );
        }
        Decision::Instalar => {}
    }
}

/// Lleva a la Papelera algo que la persona ha dicho que quite, si sigue siendo lo que se miró. Como lo de la
/// cuarentena, no va al diario: tiene malware y no se devuelve con un clic. Sigue en la Papelera del Mac.
///
/// # Errors
/// La causa, si ya no es lo mismo o no se puede mover.
pub fn a_la_papelera(e: &Encontrado) -> std::result::Result<(), String> {
    let m = e
        .ruta
        .symlink_metadata()
        .diciendo("análisis", "ya no está ahí")?;
    let igual = m.is_file()
        && hash::sha256_archivo(&e.ruta).is_ok_and(|h| h.eq_ignore_ascii_case(&e.sha256));
    if !igual {
        return Err("ha cambiado desde que se miró: analízalo otra vez".to_owned());
    }
    tirar(&e.ruta)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;
    use crate::store::Store;

    /// Una carpeta de la persona: algo que el analizador da por malo por su nombre, una nota y un guion suyo.
    struct Casa(PathBuf, Gate);

    const MALO: &str = "vídeo.mp4.exe";

    impl Casa {
        fn nueva(que: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-examen-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("cosas/dentro")).expect("carpeta");
            let base = base.canonicalize().expect("ruta");
            std::fs::write(base.join("cosas/nota.txt"), "hola").expect("nota");
            std::fs::write(base.join("cosas/dentro").join(MALO), b"MZ\x90\0 programa")
                .expect("malo");
            let guion = base.join("cosas/mio.sh");
            std::fs::write(&guion, "#!/bin/sh\n").expect("guion");
            std::fs::set_permissions(&guion, std::fs::Permissions::from_mode(0o755))
                .expect("permiso");
            let gate = Gate::nueva(Store::en_memoria().expect("store"), base.join("cuarentena"));
            Self(base, gate)
        }

        fn encargo(&self) -> Encargo {
            Encargo {
                que: self.0.join("cosas"),
                ..Encargo::default()
            }
        }

        async fn mirar(&self, e: &Encargo) -> Informe {
            mirar(&self.1, e, &Avance::default())
                .await
                .expect("se mira")
        }

        /// Todo lo que hay, con su contenido, sus permisos y sus marcas.
        fn como_esta(&self) -> Vec<(PathBuf, Vec<u8>, u32, i64)> {
            let mut hay = Vec::new();
            let mut pendientes = vec![self.0.join("cosas")];
            while let Some(r) = pendientes.pop() {
                let m = r.symlink_metadata().expect("ficha");
                if m.is_dir() {
                    pendientes.extend(
                        std::fs::read_dir(&r)
                            .expect("leer")
                            .flatten()
                            .map(|e| e.path()),
                    );
                } else {
                    let bytes = std::fs::read(&r).unwrap_or_default();
                    hay.push((r, bytes, m.mode(), m.ctime()));
                }
            }
            hay.sort();
            hay
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Lo de la persona se mira y se deja como estaba, también lo malo.
    #[tokio::test]
    async fn mirar_no_aparta_ni_cambia_nada() {
        let casa = Casa::nueva("no-toca");
        let antes = casa.como_esta();
        let i = casa.mirar(&casa.encargo()).await;
        assert_eq!(i.mirados, 3, "{i:?}");
        assert_eq!(i.malos.len(), 1, "{i:?}");
        assert!(i.malos[0].ruta.ends_with(MALO) && !i.malos[0].por_que.is_empty());
        assert_eq!(casa.como_esta(), antes);
        assert!(
            !casa.0.join("cuarentena").exists() || {
                std::fs::read_dir(casa.0.join("cuarentena")).is_ok_and(|d| d.count() == 0)
            }
        );
    }

    #[tokio::test]
    async fn lo_excluido_y_lo_que_no_se_puede_leer_consta() {
        let casa = Casa::nueva("excluido");
        let cerrada = casa.0.join("cosas/cerrada");
        std::fs::create_dir(&cerrada).expect("carpeta");
        std::fs::set_permissions(&cerrada, std::fs::Permissions::from_mode(0o0)).expect("permiso");
        std::os::unix::fs::symlink("/etc", casa.0.join("cosas/enlace")).expect("enlace");
        let e = Encargo {
            menos: vec![casa.0.join("cosas/dentro")],
            ..casa.encargo()
        };
        let i = casa.mirar(&e).await;
        std::fs::set_permissions(&cerrada, std::fs::Permissions::from_mode(0o755))
            .expect("permiso");
        assert!(i.malos.is_empty() && i.excluidos == 1, "{i:?}");
        let sin: Vec<_> = i.sin_mirar.iter().filter(|s| s.ruta == cerrada).collect();
        assert_eq!(sin.len(), 1, "{i:?}");
        assert!(sin[0].por_que.contains("Acceso total"), "{sin:?}");
        assert_eq!(i.mirados, 2, "por el enlace no se sale: {i:?}");
    }

    #[tokio::test]
    async fn se_puede_parar_y_consta_que_no_acabo() {
        let casa = Casa::nueva("parar");
        let avance = Avance::default();
        avance.parar();
        let i = mirar(&casa.1, &casa.encargo(), &avance)
            .await
            .expect("mira");
        assert!(i.parado && !i.completo() && i.mirados == 0);
    }

    #[tokio::test]
    async fn lo_que_no_ha_cambiado_no_se_repite() {
        let casa = Casa::nueva("iguales");
        let e = Encargo {
            cambiado_desde: Some(ahora() + 60),
            ..casa.encargo()
        };
        let i = casa.mirar(&e).await;
        assert_eq!((i.mirados, i.iguales), (0, 3));
    }

    #[tokio::test]
    async fn un_archivo_suelto_y_uno_que_no_esta() {
        let casa = Casa::nueva("suelto");
        let e = Encargo {
            que: casa.0.join("cosas/nota.txt"),
            ..Encargo::default()
        };
        assert_eq!(casa.mirar(&e).await.mirados, 1);
        let e = Encargo {
            que: casa.0.join("cosas/no-esta"),
            ..Encargo::default()
        };
        assert!(mirar(&casa.1, &e, &Avance::default()).await.is_err());
    }

    /// Solo se quita lo que se vio: si en su sitio hay ya otra cosa, no.
    #[tokio::test]
    async fn quitar_lo_malo_es_solo_lo_que_se_miro() {
        let casa = Casa::nueva("quitar");
        let i = casa.mirar(&casa.encargo()).await;
        let malo = &i.malos[0];
        std::fs::write(&malo.ruta, b"otra cosa").expect("cambiar");
        assert!(a_la_papelera(malo).is_err() && malo.ruta.exists());
        std::fs::write(&malo.ruta, b"MZ\x90\0 programa").expect("volver");
        a_la_papelera(malo).expect("se quita");
        assert!(!malo.ruta.exists());
        assert!(casa.0.join("cosas/nota.txt").exists());
    }
}
