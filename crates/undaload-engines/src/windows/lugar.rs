//! La carpeta de un juego: su disco `C:`, lo que guarda y con qué se abre. Cada juego tiene la suya y no ve otra.
//!
//! El juego va dentro de su disco, y no al lado: así encuentra lo que busca una carpeta más arriba.

use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component as Trozo, Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use super::que_es::archivos;
use crate::descomprimir::{Como, Cupo, repasar};
use crate::escaneo_local::LimitesExtraccion;
use crate::herencia::Fallo;
use crate::{Result, dentro, restos};
use sha2::Digest as _;

/// Cómo se llama su disco para el motor.
const DISCO: &str = "juego";
/// Lo que instalan los paquetes de Microsoft, que el motor enseña a los programas sin dejarles cambiarlo.
const COMUN: &str = "shared";
/// Dónde van en su disco los que no se instalan.
const JUEGOS: &str = "Juegos";
/// Dónde espera un instalador mientras se usa.
const INSTALADOR: &str = "Instalador";
/// Lo que el motor guarda para sí dentro de un disco; lleva una clave propia.
const DEL_MOTOR: &str = ".mast.own";

/// Dónde deja accesos directos lo que se instala, dentro del disco.
pub(super) const DE_ATAJOS: [&str; 4] = [
    "ProgramData/Microsoft/Windows/Start Menu",
    "Users/User/AppData/Roaming/Microsoft/Windows/Start Menu",
    "Users/User/Desktop",
    "Users/Public/Desktop",
];
/// Dónde se instalan los programas, dentro del disco.
pub(super) const DE_PROGRAMAS: [&str; 5] = [
    "Program Files",
    "Program Files (x86)",
    "Games",
    "GOG Games",
    "Users/User/AppData/Local/Programs",
];
/// Dónde guardan las partidas, dentro del disco.
const DE_PARTIDAS: [&str; 4] = [
    "Users/User/Documents",
    "Users/User/Saved Games",
    "Users/User/AppData/Roaming",
    "Users/User/AppData/Local",
];
/// Lo que hay entre las partidas y no lo es.
const NO_SON_PARTIDAS: [&str; 6] = [
    "temp",
    "cache",
    "shadercache",
    "crashdumps",
    "microsoft",
    "d3dscache",
];

/// La carpeta de un juego.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lugar {
    raiz: PathBuf,
}

impl Lugar {
    /// La de `clave`, en la carpeta de todos. No la crea.
    #[must_use]
    pub fn de(todos: &Path, clave: &str) -> Self {
        let sirve = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let nombre = if !clave.is_empty() && clave.len() <= 64 && clave.chars().all(sirve) {
            clave.to_owned()
        } else {
            // De un archivo de la persona la clave es su ruta: ni cabe ni hace falta que se lea.
            let huella = sha2::Sha256::digest(clave.as_bytes());
            huella.iter().take(16).map(|b| format!("{b:02x}")).collect()
        };
        Self {
            raiz: todos.join(nombre),
        }
    }

    /// Lo de Microsoft, que se instala una vez para todos.
    #[must_use]
    pub fn plantilla(todos: &Path) -> Self {
        Self {
            raiz: todos.join(".plantilla"),
        }
    }

    /// Apunta qué grupo de procesos lo tiene abierto, para saberlo aunque se cierre la app.
    pub(super) fn apuntar_abierto(&self, grupo: i32) {
        let _ = std::fs::write(self.ajustes().join("abierto"), grupo.to_string());
    }

    /// ¿Sigue abierto? Puede haberlo dejado así otra vez que estuvo la app.
    #[must_use]
    pub fn abierto(&self) -> bool {
        let Some(grupo) = std::fs::read_to_string(self.ajustes().join("abierto"))
            .ok()
            .and_then(|g| g.trim().parse::<i32>().ok())
        else {
            return false;
        };
        // El número puede ser ya de otro programa: tiene que ser uno del motor.
        Command::new("/bin/ps")
            .args(["-axo", "pgid=,comm="])
            .output()
            .is_ok_and(|s| {
                String::from_utf8_lossy(&s.stdout).lines().any(|l| {
                    let (suyo, que) = l.trim().split_once(' ').unwrap_or_default();
                    suyo.parse() == Ok(grupo) && que.contains("mast")
                })
            })
    }

    /// El juego escribe en su carpeta: antes de tocarla desde fuera hay que saber que no ha puesto un enlace en
    /// lugar de una de las que se usan.
    fn sin_enlaces(&self) -> Result<()> {
        let enlace = |r: &PathBuf| r.symlink_metadata().is_ok_and(|m| m.is_symlink());
        let suyas = [
            self.raiz.clone(),
            self.contenedores(),
            self.disco(),
            self.suelto(),
            self.comun(),
            self.caches(),
            self.traducciones(),
            self.fallos(),
            self.ajustes(),
        ];
        if suyas.iter().any(enlace) {
            return Err(
                "La carpeta del juego no está como se dejó: quítalo y vuelve a ponerlo".into(),
            );
        }
        Ok(())
    }

    /// Crea lo que falte.
    ///
    /// # Errors
    /// Si no se puede escribir, o el juego ha puesto un enlace donde va una de sus carpetas.
    pub fn crear(&self) -> Result<()> {
        self.sin_enlaces()?;
        for c in [
            self.contenedores(),
            self.caches(),
            self.traducciones(),
            self.fallos(),
            self.ajustes(),
        ] {
            std::fs::create_dir_all(c)?;
        }
        std::fs::set_permissions(&self.raiz, std::fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    #[must_use]
    pub fn raiz(&self) -> &Path {
        &self.raiz
    }

    #[must_use]
    pub fn contenedores(&self) -> PathBuf {
        self.raiz.join("contenedores")
    }

    #[must_use]
    pub fn caches(&self) -> PathBuf {
        self.raiz.join("caches")
    }

    #[must_use]
    pub fn traducciones(&self) -> PathBuf {
        self.raiz.join("traducciones")
    }

    /// Los informes de cuando se cae.
    #[must_use]
    pub fn fallos(&self) -> PathBuf {
        self.raiz.join("fallos")
    }

    /// Lo que solo escribe la app: el juego no puede cambiarlo por un enlace a un archivo de la persona.
    #[must_use]
    pub fn ajustes(&self) -> PathBuf {
        self.raiz.join("ajustes")
    }

    /// Las fotos que hace el motor de su ventana, si se le deja.
    pub(super) fn fotos(&self) -> PathBuf {
        self.raiz.join("fotos")
    }

    /// Con qué motor gráfico ha pintado la última vez, según el propio motor.
    #[must_use]
    pub fn pinto_con(&self) -> Option<String> {
        // Este lo escriben desde dentro de la caja: puede ser un enlace, o no acabarse nunca.
        let archivo = dentro::abrir_suelto(&self.ajustes().join("last-game.conf")).ok()?;
        let mut dicho = String::new();
        archivo.take(1 << 16).read_to_string(&mut dicho).ok()?;
        let suyo = dicho.lines().find_map(|l| l.strip_prefix("got "))?;
        Some(super::limpio(suyo)).filter(|s| !s.is_empty())
    }

    #[must_use]
    pub fn salida(&self) -> PathBuf {
        self.ajustes().join("salida.txt")
    }

    /// Lo que el juego ve como `C:`.
    #[must_use]
    pub fn disco(&self) -> PathBuf {
        self.contenedores().join(DISCO)
    }

    /// Dónde van los que no se instalan.
    #[must_use]
    pub fn suelto(&self) -> PathBuf {
        self.disco().join(JUEGOS)
    }

    #[must_use]
    pub fn instalador(&self) -> PathBuf {
        self.disco().join(INSTALADOR)
    }

    pub(super) fn comun(&self) -> PathBuf {
        self.contenedores().join(COMUN)
    }

    /// ¿Hay algo suyo?
    #[must_use]
    pub fn hay(&self) -> bool {
        self.disco().is_dir()
    }

    /// Lo que ocupa. Lo clonado cuenta, aunque no gaste.
    #[must_use]
    pub fn ocupa(&self) -> u64 {
        archivos(&self.disco(), 40)
            .iter()
            .filter_map(|r| r.symlink_metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    /// Deja en `destino` una copia de lo bajado, sin ocupar si están en el mismo disco. Un programa suelto se lleva
    /// solo a sí mismo: a su lado puede estar toda la carpeta de descargas.
    ///
    /// # Errors
    /// Si no se puede copiar.
    pub fn traer(que: &Path, destino: &Path) -> Result<()> {
        std::fs::create_dir_all(destino)?;
        if que.is_file() {
            let nombre = que.file_name().ok_or("No tiene nombre")?;
            let copia = destino.join(nombre);
            restos::clonar(que, &copia)?;
            return dejar_escribir(&copia);
        }
        copiar_carpeta(que, destino)?;
        repasar(destino, &destino.canonicalize()?, false)?;
        dejar_escribir(destino)
    }

    /// Saca un comprimido en `destino`.
    ///
    /// # Errors
    /// Si no se puede abrir, pide clave, le faltan trozos o no cabe.
    pub fn sacar(archivo: &Path, destino: &Path) -> Result<()> {
        std::fs::create_dir_all(destino)?;
        let limites = LimitesExtraccion::para(archivo);
        Cupo::default().sacar(archivo, destino, limites, Como::default())?;
        repasar(destino, &destino.canonicalize()?, false)?;
        dejar_escribir(destino)
    }

    /// Le pone lo de Microsoft que hay en la plantilla. Es un clon: no ocupa, y lo que haga con él no llega a otros.
    ///
    /// # Errors
    /// Si no se puede copiar.
    pub fn poner_lo_comun(&self, plantilla: &Self) -> Result<()> {
        self.sin_enlaces()?;
        let (de, a) = (plantilla.comun(), self.comun());
        if !de.is_dir() {
            return Ok(());
        }
        if a.is_dir() {
            std::fs::remove_dir_all(&a)?;
        }
        copiar_carpeta(&de, &a)?;
        let _ = std::fs::remove_dir_all(a.join(DEL_MOTOR));
        Ok(())
    }

    /// Las partidas y los ajustes que ha guardado: lo de sus carpetas de siempre y lo que haya escrito al lado del
    /// juego desde que se puso.
    #[must_use]
    pub fn partidas(&self, puesto: SystemTime) -> Vec<PathBuf> {
        let disco = self.disco();
        let Ok(de_verdad) = disco.canonicalize() else {
            return Vec::new();
        };
        if self.sin_enlaces().is_err() {
            return Vec::new();
        }
        // Una de sus carpetas puede ser un enlace a las de la persona.
        let dentro = |c: &str| {
            let r = disco.join(c);
            // Para Windows da igual la mayúscula, y para el disco del Mac casi siempre.
            let bien = r.canonicalize().is_ok_and(|v| {
                v.strip_prefix(&de_verdad)
                    .is_ok_and(|v| v.to_string_lossy().eq_ignore_ascii_case(c))
            });
            bien.then_some(r)
        };
        let suya = |r: &Path| {
            let suyo = r.strip_prefix(&disco).unwrap_or(r);
            !suyo.components().any(|c| {
                let nombre = c.as_os_str().to_string_lossy().to_lowercase();
                NO_SON_PARTIDAS.contains(&nombre.as_str()) || nombre.starts_with(".mast.")
            })
        };
        let guardado = DE_PARTIDAS
            .iter()
            .filter_map(|c| dentro(c))
            .flat_map(|c| archivos(&c, 12));
        let al_lado = [JUEGOS]
            .iter()
            .chain(&DE_PROGRAMAS[..4])
            .filter_map(|c| dentro(c))
            .flat_map(|c| archivos(&c, 12))
            .filter(|r| {
                r.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|m| m > puesto)
            });
        guardado.chain(al_lado).filter(|r| suya(r)).collect()
    }

    /// Copia las partidas a una carpeta de la persona, con sus carpetas. Dice cuántos archivos.
    ///
    /// # Errors
    /// Si no se puede escribir allí.
    pub fn guardar_partidas(&self, puesto: SystemTime, destino: &Path) -> Result<usize> {
        let disco = self.disco();
        let mut cuantas = 0;
        for de in self.partidas(puesto) {
            let a = destino.join(de.strip_prefix(&disco)?);
            std::fs::create_dir_all(a.parent().unwrap_or(destino))?;
            restos::clonar(&de, &a)?;
            cuantas += 1;
        }
        Ok(cuantas)
    }
}

/// Dónde está en el Mac lo que el juego llama «C:\…». Nada si se sale de su disco o no está.
pub(super) fn del_mac(disco: &Path, ruta: &str) -> Option<PathBuf> {
    let resto = ruta
        .strip_prefix("C:\\")
        .or_else(|| ruta.strip_prefix("c:\\"))?;
    let mut aqui = disco.to_owned();
    for parte in resto.split('\\').filter(|p| !p.is_empty()) {
        let trozo = Path::new(parte);
        if !matches!(trozo.components().next(), Some(Trozo::Normal(_))) || parte.contains('/') {
            return None;
        }
        let directo = aqui.join(trozo);
        // Para Windows da igual la mayúscula; para un disco del Mac, a veces no.
        aqui = if directo.symlink_metadata().is_ok() {
            directo
        } else {
            let busca = parte.to_lowercase();
            std::fs::read_dir(&aqui)
                .ok()?
                .flatten()
                .find(|e| e.file_name().to_string_lossy().to_lowercase() == busca)?
                .path()
        };
        if aqui.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    Some(aqui)
}

/// Copia una carpeta entera en `a`, que no puede tener nada. En el mismo disco es un clon: no ocupa.
pub(super) fn copiar_carpeta(de: &Path, a: &Path) -> Result<()> {
    let de = de.canonicalize()?;
    match std::fs::remove_dir(a) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    std::fs::create_dir_all(a.parent().ok_or("No tiene carpeta")?)?;
    crate::herencia::clonar(&de, a).map_err(|f| match f {
        Fallo::Otro(m) => m.into(),
        Fallo::Abierta => "No se ha podido copiar entero".into(),
    })
}

/// Lo que viene de un disco llega de solo lectura, y un juego escribe en su carpeta.
fn dejar_escribir(ruta: &Path) -> Result<()> {
    let datos = ruta.symlink_metadata()?;
    if datos.is_symlink() {
        return Ok(());
    }
    let mut permisos = datos.permissions();
    permisos.set_mode(permisos.mode() | if datos.is_dir() { 0o700 } else { 0o600 });
    std::fs::set_permissions(ruta, permisos)?;
    if datos.is_dir() {
        for e in std::fs::read_dir(ruta)? {
            dejar_escribir(&e?.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn base(nombre: &str) -> PathBuf {
        let b =
            std::env::temp_dir().join(format!("undaload-lugar-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("carpeta");
        b
    }

    fn escribir(r: &Path) {
        std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
        std::fs::write(r, "x").expect("escribir");
    }

    #[test]
    fn de_una_ruta_de_windows_no_se_sale() {
        let b = base("rutas");
        escribir(&b.join("Program Files/Juego/juego.exe"));
        let suyo = b.join("Program Files/Juego/juego.exe");
        assert_eq!(
            del_mac(&b, r"C:\program files\JUEGO\juego.exe").and_then(|r| r.canonicalize().ok()),
            suyo.canonicalize().ok()
        );
        for mala in [
            r"C:\..\..\etc\passwd",
            r"D:\juego.exe",
            r"C:\a/../../b",
            "/etc/passwd",
            r"C:\nada.exe",
        ] {
            assert_eq!(del_mac(&b, mala), None, "{mala}");
        }
        std::os::unix::fs::symlink("/etc", b.join("fuera")).expect("enlace");
        assert_eq!(del_mac(&b, r"C:\fuera\hosts"), None);
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn se_guardan_las_partidas_y_no_el_juego_ni_sus_cachés() {
        let b = base("partidas");
        let l = Lugar::de(&b, "uno");
        l.crear().expect("crear");
        let d = l.disco();
        escribir(&d.join("Juegos/faro/faro.exe"));
        let puesto = SystemTime::now() + Duration::from_secs(1);
        std::thread::sleep(Duration::from_millis(1_100));
        escribir(&d.join("Juegos/faro/save/1.sav"));
        escribir(&d.join("Users/User/Documents/Faro/2.sav"));
        escribir(&d.join("Users/User/AppData/Local/Temp/basura"));
        escribir(&d.join("Users/User/AppData/Local/Faro/ShaderCache/a"));
        let fuera = b.join("Partidas de Faro");
        assert_eq!(l.guardar_partidas(puesto, &fuera).expect("guardar"), 2);
        assert!(fuera.join("Juegos/faro/save/1.sav").is_file());
        assert!(fuera.join("Users/User/Documents/Faro/2.sav").is_file());
        assert!(!fuera.join("Juegos/faro/faro.exe").exists());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn lo_que_el_juego_cambie_por_un_enlace_no_lleva_a_lo_de_la_persona() {
        use std::os::unix::fs::symlink;
        let b = base("enlaces");
        let l = Lugar::de(&b, "uno");
        l.crear().expect("crear");
        let de_ella = b.join("Documentos de ella");
        escribir(&de_ella.join("Faro/tesis.txt"));
        escribir(&l.disco().join("Users/User/Saved Games/1.sav"));
        symlink(&de_ella, l.disco().join("Users/User/Documents")).expect("enlace");
        assert_eq!(l.partidas(SystemTime::UNIX_EPOCH).len(), 1);

        let dicho = l.ajustes().join("last-game.conf");
        std::fs::write(&dicho, "got DXVK\n").expect("escribir");
        assert_eq!(l.pinto_con().as_deref(), Some("DXVK"));
        std::fs::remove_file(&dicho).expect("quitar");
        symlink("/dev/zero", &dicho).expect("enlace");
        assert_eq!(l.pinto_con(), None);

        std::fs::rename(l.contenedores(), b.join("aparte")).expect("mover");
        symlink(&de_ella, l.contenedores()).expect("enlace");
        assert!(l.crear().is_err() && l.poner_lo_comun(&Lugar::plantilla(&b)).is_err());
        assert!(l.partidas(SystemTime::UNIX_EPOCH).is_empty());
        // Lo que la app escribe con el juego abierto va donde él no puede cambiarlo.
        assert!(l.salida().starts_with(l.ajustes()));
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn una_carpeta_se_copia_entera_y_no_se_mezcla_con_otra() {
        let b = base("copiar");
        escribir(&b.join("de/dentro/a"));
        std::os::unix::fs::symlink("dentro/a", b.join("de/b")).expect("enlace");
        std::fs::create_dir_all(b.join("a/vacia")).expect("carpeta");
        copiar_carpeta(&b.join("de"), &b.join("a/vacia")).expect("copiar");
        assert!(b.join("a/vacia/dentro/a").is_file());
        assert!(b.join("a/vacia/b").is_symlink());
        assert!(copiar_carpeta(&b.join("de"), &b.join("a/vacia")).is_err());
        copiar_carpeta(&b.join("de"), &b.join("nueva/otra")).expect("copiar");
        assert!(b.join("nueva/otra/dentro/a").is_file());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn lo_comun_se_clona_sin_la_clave_del_motor() {
        let b = base("comun");
        let (plantilla, l) = (Lugar::de(&b, "plantilla"), Lugar::de(&b, "uno"));
        l.crear().expect("crear");
        l.poner_lo_comun(&plantilla)
            .expect("sin plantilla no hay nada que poner");
        assert!(!l.comun().exists());
        escribir(&plantilla.comun().join("Windows/System32/msvcp140.dll"));
        escribir(&plantilla.comun().join(DEL_MOTOR).join("key"));
        for _ in 0..2 {
            l.poner_lo_comun(&plantilla).expect("poner");
            assert!(l.comun().join("Windows/System32/msvcp140.dll").is_file());
            assert!(!l.comun().join(DEL_MOTOR).exists());
        }
        assert!(plantilla.comun().join(DEL_MOTOR).join("key").is_file());
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn un_programa_suelto_no_se_lleva_la_carpeta_de_descargas() {
        let b = base("traer");
        escribir(&b.join("Descargas/juego.exe"));
        escribir(&b.join("Descargas/nomina.pdf"));
        Lugar::traer(&b.join("Descargas/juego.exe"), &b.join("a")).expect("traer");
        assert!(b.join("a/juego.exe").is_file() && !b.join("a/nomina.pdf").exists());
        Lugar::traer(&b.join("Descargas"), &b.join("b")).expect("traer");
        assert!(b.join("b/juego.exe").is_file() && b.join("b/nomina.pdf").is_file());
        let _ = std::fs::remove_dir_all(b);
    }
}
