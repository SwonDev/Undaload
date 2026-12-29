//! Las versiones de Mast que guarda Undaload: la que usan los juegos, la de antes y las de los juegos que se han
//! quedado en una. Lo que la persona tenga en Aplicaciones no se toca: para cambiar la app de otro, macOS le pediría
//! permiso, y su propia app ya se pone al día.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::mast::{APP, EQUIPO, Mast};
use super::{Motor as _, lugar};
use crate::componentes::{self, ArtefactoOficial};
use crate::gate::Gate;
use crate::instalar::{self, Firma};
use crate::propiedades::Propiedades;
use crate::salida::Salida;
use crate::{Result, programa};

/// Una versión publicada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publicada {
    pub numero: String,
    pub url: String,
    pub sha256: String,
}

impl Publicada {
    /// Desde su etiqueta, `v1.0.1`. Nada si no es un número de versión: las de prueba no se ponen.
    #[must_use]
    pub fn nueva(etiqueta: &str, url: &str, sha256: &str) -> Option<Self> {
        let numero = etiqueta.strip_prefix('v').unwrap_or(etiqueta);
        es_numero(numero).then(|| Self {
            numero: numero.to_owned(),
            url: url.to_owned(),
            sha256: sha256.to_lowercase(),
        })
    }
}

/// En qué ha quedado ponerlo al día.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlDia {
    YaEstaba,
    /// Está bajada y probada, y se estrena cuando no haya juegos abiertos.
    Esperando(String),
    Estrenada(String),
}

/// Los números, separados por puntos: con ellos se hace el nombre de una carpeta.
fn es_numero(v: &str) -> bool {
    v.len() <= 24
        && !v.is_empty()
        && v.split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// La versión que declara una app.
#[must_use]
pub fn numero_de(app: &Path) -> Option<String> {
    Propiedades::leer(&app.join("Contents/Info.plist"))?
        .texto("CFBundleShortVersionString")
        .filter(|v| es_numero(v))
}

/// ¿Es `una` posterior a `otra`?
#[must_use]
pub fn es_mas_nueva(una: &str, otra: &str) -> bool {
    otra.is_empty() && !una.is_empty()
        || programa::comparar_versiones(una, otra) == Some(Ordering::Greater)
}

/// Dónde se guardan.
#[derive(Clone, Debug)]
pub struct Versiones {
    base: PathBuf,
}

impl Versiones {
    #[must_use]
    pub fn en(todos: &Path) -> Self {
        Self {
            base: todos.join(".motores"),
        }
    }

    fn apuntada(&self, cual: &str) -> Option<String> {
        let v = std::fs::read_to_string(self.base.join(cual)).ok()?;
        Some(v.trim().to_owned()).filter(|v| es_numero(v))
    }

    fn apuntar(&self, cual: &str, numero: &str) -> Result<()> {
        crate::de_paso::escribir_entero(&self.base.join(cual), "motor", |mut a| {
            use std::io::Write as _;
            a.write_all(numero.as_bytes())
                .map_err(|e| crate::fallos::causa(&e))
        })?;
        Ok(())
    }

    /// Una de las guardadas.
    #[must_use]
    pub fn de(&self, numero: &str) -> Option<PathBuf> {
        let app = self.base.join(numero).join(APP.0);
        (es_numero(numero) && app.is_dir()).then_some(app)
    }

    /// La que usan los juegos, si es una de las guardadas.
    #[must_use]
    pub fn actual(&self) -> Option<PathBuf> {
        self.de(&self.apuntada("actual")?)
    }

    /// La que está probada y espera a que se cierren los juegos.
    #[must_use]
    pub fn esperando(&self) -> Option<String> {
        self.apuntada("esperando").filter(|v| self.de(v).is_some())
    }

    /// Guarda una copia de `app`, que en el mismo disco no ocupa.
    async fn guardar(&self, app: &Path, numero: &str) -> Result<PathBuf> {
        if !es_numero(numero) {
            return Err("Esa versión de Mast tiene un número que no se entiende".into());
        }
        if let Some(ya) = self.de(numero) {
            return Ok(ya);
        }
        tokio::fs::create_dir_all(&self.base).await?;
        let aparte = crate::de_paso::carpeta(&self.base, "motor")?;
        let (de, a) = (app.to_owned(), aparte.join(APP.0));
        let copiada = tokio::task::spawn_blocking(move || lugar::copiar_carpeta(&de, &a))
            .await
            .is_ok_and(|fin| fin.is_ok());
        let destino = self.base.join(numero);
        let puesta = copiada && tokio::fs::rename(&aparte, &destino).await.is_ok();
        if puesta {
            Ok(destino.join(APP.0))
        } else {
            let _ = tokio::fs::remove_dir_all(&aparte).await;
            Err("No se ha podido guardar la versión nueva de Mast".into())
        }
    }

    /// Los juegos pasan a usar esa.
    fn estrenar(&self, numero: &str, la_de_ahora: Option<&str>) -> Result<()> {
        if let Some(antes) = la_de_ahora.filter(|v| *v != numero) {
            self.apuntar("anterior", antes)?;
        }
        self.apuntar("actual", numero)?;
        let _ = std::fs::remove_file(self.base.join("esperando"));
        Ok(())
    }

    /// Quita las que ya no hacen falta: ni la de ahora, ni la de antes, ni las de `fijadas`.
    pub fn limpiar(&self, fijadas: &BTreeSet<String>) {
        let sirven: Vec<String> = ["actual", "anterior", "esperando"]
            .iter()
            .filter_map(|c| self.apuntada(c))
            .chain(fijadas.iter().cloned())
            .collect();
        for e in std::fs::read_dir(&self.base)
            .into_iter()
            .flatten()
            .flatten()
        {
            let nombre = e.file_name().to_string_lossy().into_owned();
            if es_numero(&nombre) && !sirven.contains(&nombre) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// ¿La firma su autor, la ha revisado Apple y no le falta ni le sobra nada?
///
/// # Errors
/// Con lo que no cuadra.
pub async fn esta_entera(app: &Path) -> Result<()> {
    if instalar::identificador_de(app).await.as_deref() != Some(APP.1) {
        return Err("Eso no es Mast".into());
    }
    match instalar::firma(app).await? {
        (Firma::Notarizada(_), Some(e)) if e == EQUIPO => Ok(()),
        _ => Err("Mast no lleva la firma de su autor revisada por Apple".into()),
    }
}

/// Pone los juegos en `nueva`, si es posterior: la baja aparte, la comprueba, la prueba y solo entonces la estrena.
/// `la_de_ahora` es la app que se usa, y se guarda. Con `repetir` se pone aunque sea la misma, porque la que hay está
/// estropeada.
///
/// # Errors
/// Si no se puede bajar, no es la publicada, no la firma su autor o no pasa la prueba. Entonces todo sigue como estaba.
#[allow(clippy::too_many_arguments)]
pub async fn poner_al_dia(
    motor: &Mast,
    todos: &Path,
    la_de_ahora: Option<&Path>,
    nueva: &Publicada,
    repetir: bool,
    (gate, trabajo): (&Gate, &Path),
    salida: &Salida,
    hay_abiertos: impl Fn() -> bool,
) -> Result<AlDia> {
    let v = Versiones::en(todos);
    let ahora = la_de_ahora.and_then(numero_de);
    if !repetir && !es_mas_nueva(&nueva.numero, ahora.as_deref().unwrap_or_default()) {
        return Ok(AlDia::YaEstaba);
    }
    if repetir && hay_abiertos() {
        return Err("Cierra antes los juegos de Windows que tengas abiertos".into());
    }
    if repetir || v.de(&nueva.numero).is_none() {
        let dmg = bajar(nueva, &v.base, salida).await?;
        let fin = async {
            let lista = instalar::preparar(&dmg, gate, trabajo, &v.base).await?;
            let (app, quien, equipo) = lista.quien_es();
            if quien != APP.1
                || equipo != Some(EQUIPO)
                || !matches!(lista.firma, Firma::Notarizada(_))
            {
                return Err("La versión nueva de Mast no lleva la firma de su autor".into());
            }
            if numero_de(app).as_deref() != Some(nueva.numero.as_str()) {
                return Err("La versión nueva de Mast no es la que dice su publicación".into());
            }
            if repetir {
                // La estropeada no se quita hasta tener con qué cambiarla.
                let _ = tokio::fs::remove_dir_all(v.base.join(&nueva.numero)).await;
            }
            v.guardar(app, &nueva.numero).await
        }
        .await;
        let _ = tokio::fs::remove_file(&dmg).await;
        let puesta = fin?;
        // Lo que se comprobó estaba en el disco de la imagen: se mira otra vez la copia.
        if let Err(e) = probada(motor, &puesta).await {
            let _ = tokio::fs::remove_dir_all(v.base.join(&nueva.numero)).await;
            return Err(e);
        }
    }
    if hay_abiertos() {
        v.apuntar("esperando", &nueva.numero)?;
        return Ok(AlDia::Esperando(nueva.numero.clone()));
    }
    // La de ahora se guarda antes de dejarla: puede estar solo en Aplicaciones, y la persona puede quitarla.
    if !repetir && let (Some(app), Some(n)) = (la_de_ahora, &ahora) {
        v.guardar(app, n).await?;
    }
    v.estrenar(&nueva.numero, ahora.as_deref().filter(|_| !repetir))?;
    Ok(AlDia::Estrenada(nueva.numero.clone()))
}

/// Entera y funcionando.
///
/// # Errors
/// Con lo que no va.
pub async fn probada(motor: &Mast, app: &Path) -> Result<()> {
    esta_entera(app).await?;
    let (motor, app) = (motor.clone(), app.to_owned());
    tokio::task::spawn_blocking(move || motor.probar(&app)).await?
}

/// Estrena la que esperaba, si la hay y no hay juegos abiertos. Dice cuál.
///
/// # Errors
/// Si no se puede apuntar.
pub async fn estrenar_la_que_espera(
    todos: &Path,
    la_de_ahora: Option<&Path>,
    hay_abiertos: impl Fn() -> bool,
) -> Result<Option<String>> {
    let v = Versiones::en(todos);
    let Some(numero) = v.esperando().filter(|_| !hay_abiertos()) else {
        return Ok(None);
    };
    let ahora = la_de_ahora.and_then(numero_de);
    if let (Some(app), Some(n)) = (la_de_ahora, &ahora) {
        v.guardar(app, n).await?;
    }
    v.estrenar(&numero, ahora.as_deref())?;
    Ok(Some(numero))
}

/// Vuelve a la anterior que se guardó, si está entera y funciona. Dice cuál.
pub async fn volver_a_la_anterior(motor: &Mast, todos: &Path) -> Option<String> {
    let v = Versiones::en(todos);
    let numero = v.apuntada("anterior")?;
    probada(motor, &v.de(&numero)?).await.ok()?;
    v.estrenar(&numero, None).ok()?;
    Some(numero)
}

/// La baja en `base` con su número. Si se corta, la próxima vez sigue; lo que quedara de otra versión se quita.
async fn bajar(nueva: &Publicada, base: &Path, salida: &Salida) -> Result<PathBuf> {
    tokio::fs::create_dir_all(base).await?;
    let ruta = base.join(format!("{}.dmg", nueva.numero));
    let suya = format!("{}.dmg{A_MEDIAS}", nueva.numero);
    for e in std::fs::read_dir(base)?.flatten() {
        let nombre = e.file_name().to_string_lossy().into_owned();
        let otra = nombre
            .strip_suffix(A_MEDIAS)
            .and_then(|n| n.strip_suffix(".dmg"));
        if otra.is_some_and(es_numero) && nombre != suya {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let pide = ArtefactoOficial {
        nombre: APP.0.to_owned(),
        url: nueva.url.clone(),
        bytes: 0,
        sha256: nueva.sha256.clone(),
        licencia: "AGPL-3.0".to_owned(),
        verificar_firma_pkg: false,
    };
    componentes::bajar(&pide, &ruta, salida, &|_| {}).await?;
    Ok(ruta)
}

/// Cómo acaba lo que se queda a medias.
const A_MEDIAS: &str = ".parcial";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::componentes::pruebas::servidor_con_range;

    fn base(nombre: &str) -> PathBuf {
        let b = std::env::temp_dir().join(format!(
            "undaload-versiones-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).expect("carpeta");
        b
    }

    fn app(en: &Path, numero: &str) -> PathBuf {
        let app = en.join(APP.0);
        std::fs::create_dir_all(app.join("Contents")).expect("carpeta");
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>{}</string>\
             <key>CFBundleShortVersionString</key><string>{numero}</string></dict></plist>",
            APP.1
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).expect("escribir");
        app
    }

    #[test]
    fn solo_valen_versiones_con_numero() {
        let de = |e: &str| Publicada::nueva(e, "https://x", "AB").map(|p| p.numero);
        assert_eq!(de("v1.0.1").as_deref(), Some("1.0.1"));
        for mala in ["v1.1.0-beta.1", "nightly", "v", "../1", "1..2", ""] {
            assert_eq!(de(mala), None, "{mala}");
        }
        assert!(es_mas_nueva("1.0.10", "1.0.9") && es_mas_nueva("1.0.0", ""));
        assert!(!es_mas_nueva("1.0.0", "1.0.0") && !es_mas_nueva("0.9", "1.0.0"));
    }

    #[tokio::test]
    async fn se_guarda_la_anterior_y_las_fijadas_y_se_limpia_el_resto() {
        let b = base("guardar");
        let v = Versiones::en(&b);
        for n in ["1.0.0", "1.0.1", "1.0.2", "1.0.3"] {
            let suya = app(&b.join(format!("de-fuera-{n}")), n);
            let puesta = v.guardar(&suya, n).await.expect("guardar");
            assert_eq!(numero_de(&puesta).as_deref(), Some(n));
        }
        assert!(v.actual().is_none(), "guardar no es estrenar");
        v.estrenar("1.0.3", Some("1.0.2")).expect("estrenar");
        v.limpiar(&["1.0.0".to_owned()].into());
        assert_eq!(v.actual(), v.de("1.0.3"));
        assert!(v.de("1.0.2").is_some() && v.de("1.0.0").is_some() && v.de("1.0.1").is_none());
        assert!(v.guardar(&b, "../fuera").await.is_err() && v.de("..").is_none());
        let _ = std::fs::remove_dir_all(b);
    }

    #[tokio::test]
    async fn la_que_espera_no_se_estrena_con_un_juego_abierto() {
        let b = base("esperar");
        let v = Versiones::en(&b);
        let ahora = app(&b.join("Aplicaciones"), "1.0.0");
        v.guardar(&app(&b.join("nueva"), "1.0.1"), "1.0.1")
            .await
            .expect("guardar");
        v.apuntar("esperando", "1.0.1").expect("apuntar");
        let hay = estrenar_la_que_espera(&b, Some(&ahora), || true)
            .await
            .expect("mirar");
        assert!(hay.is_none() && v.actual().is_none());
        let hay = estrenar_la_que_espera(&b, Some(&ahora), || false)
            .await
            .expect("mirar");
        assert_eq!(hay.as_deref(), Some("1.0.1"));
        assert_eq!(v.actual(), v.de("1.0.1"));
        assert!(v.de("1.0.0").is_some(), "la de Aplicaciones se ha guardado");
        assert!(v.esperando().is_none() && ahora.is_dir());
        let _ = std::fs::remove_dir_all(b);
    }

    #[tokio::test]
    async fn una_sin_la_firma_de_su_autor_no_vale() {
        let b = base("firma");
        assert!(esta_entera(&app(&b, "1.0.0")).await.is_err());
        let _ = std::fs::remove_dir_all(b);
    }

    /// Lo que se deja atrás puede llevar mucho en el disco: se comprueba como lo recién bajado.
    #[tokio::test]
    async fn a_la_anterior_solo_se_vuelve_si_esta_entera() {
        let b = base("volver");
        let (v, motor) = (Versiones::en(&b), Mast::en(&b));
        assert_eq!(volver_a_la_anterior(&motor, &b).await, None);
        for n in ["1.0.0", "1.0.1"] {
            v.guardar(&app(&b.join(format!("de-fuera-{n}")), n), n)
                .await
                .expect("guardar");
        }
        v.estrenar("1.0.1", Some("1.0.0")).expect("estrenar");
        assert_eq!(volver_a_la_anterior(&motor, &b).await, None);
        assert_eq!(v.actual(), v.de("1.0.1"), "sigue la que estaba");
        assert!(v.de("1.0.0").is_some());
        let _ = std::fs::remove_dir_all(b);
    }
    #[tokio::test]
    async fn la_nueva_sigue_por_donde_iba_y_lo_de_otra_se_quita() {
        let b = base("a-medias");
        let datos: Vec<u8> = (0..60_000_u32).map(|n| (n % 251) as u8).collect();
        let (url, llamadas) = servidor_con_range(datos.clone(), None);
        let nueva = Publicada::nueva("v1.0.2", &url, &crate::hash::sha256_bytes(&datos));
        let nueva = nueva.expect("con número");
        std::fs::write(b.join("1.0.2.dmg.parcial"), &datos[..25_000]).expect("a medias");
        std::fs::write(b.join("1.0.1.dmg.parcial"), "de otra").expect("la de antes");
        std::fs::write(b.join("notas.parcial"), "no es nuestro").expect("otra cosa");
        let dmg = bajar(&nueva, &b, &Salida::default()).await.expect("sigue");
        assert_eq!(std::fs::read(&dmg).expect("leer"), datos);
        assert_eq!(llamadas.load(std::sync::atomic::Ordering::SeqCst), 1);
        let hay = |n: &str| b.join(n).exists();
        assert!(!hay("1.0.2.dmg.parcial") && !hay("1.0.1.dmg.parcial") && hay("notas.parcial"));
        // Otra cosa con ese número: ni se usa ni se guarda.
        let falsa = Publicada {
            numero: "1.0.3".to_owned(),
            sha256: "0".repeat(64),
            ..nueva
        };
        assert!(bajar(&falsa, &b, &Salida::default()).await.is_err());
        assert!(!hay("1.0.3.dmg.parcial") && !hay("1.0.3.dmg"));
        let _ = std::fs::remove_dir_all(b);
    }
}
