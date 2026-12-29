//! Lo que hay puesto de cada pieza, lo que había antes y lo que no vale, en `piezas.json`.
//!
//! El cambio son dos movimientos de carpeta. Antes de cada uno se apunta qué se va a hacer: si la app se cierra o
//! se va la luz en medio, [`Estante::recomponer`] lo acaba o lo deshace.

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use undaload_sistema::SistemaMac;

use crate::lista::{Aviso, Entrega, Lista, Rechazo};
use crate::pieza::{Pieza, es_mayor};

/// Cuántas versiones que no valen se recuerdan de cada pieza.
const MALAS: usize = 8;

/// Lo que se sabe de una pieza.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Puesta {
    /// La que hay.
    pub version: String,
    /// De qué archivos salió, si se sabe.
    pub huella: String,
    /// La de antes, si sigue guardada.
    pub anterior: Option<String>,
    /// De qué archivos salió la de antes.
    pub huella_anterior: String,
    /// Cuándo se cambió, en segundos desde 1970.
    pub cambiada: u64,
    /// Acaba de cambiarse: si falla, vuelve la de antes.
    pub estreno: bool,
    /// Las que han fallado aquí, o de las que ha vuelto la persona. No se insiste con ellas.
    pub malas: Vec<String>,
}

/// Un cambio que ha empezado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Obra {
    pieza: Pieza,
    sitio: PathBuf,
    /// Cómo queda si se acaba.
    queda: Puesta,
    que: Paso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Paso {
    /// No había ninguna.
    Poner,
    /// La nueva ocupa el sitio de la que hay.
    Cambiar,
    /// La de antes vuelve a su sitio.
    Volver,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Registro {
    piezas: BTreeMap<Pieza, Puesta>,
    /// La última lista que ha valido, para no quedarse sin ella al reabrir sin red.
    lista: Option<Lista>,
    obra: Option<Obra>,
    /// Cuándo se miró por última vez si había algo nuevo, en segundos desde 1970.
    mirado: u64,
}

/// El registro y los cambios. Todas las copias son el mismo.
#[derive(Clone, Debug)]
pub struct Estante {
    ruta: Arc<PathBuf>,
    dentro: Arc<Mutex<Registro>>,
}

/// Dónde se deja algo de un sitio que está en `datos`: `deno` guarda la suya de antes en `deno.anterior`. Lo de una
/// app que está en Aplicaciones no puede quedarse allí, a la vista: va con los datos.
fn junto_a(datos: &Path, sitio: &Path, que: &str) -> PathBuf {
    let mut ruta = if sitio.starts_with(datos) {
        sitio.as_os_str().to_owned()
    } else {
        let nombre = sitio.file_name().unwrap_or_default();
        datos.join("piezas-de-antes").join(nombre).into_os_string()
    };
    ruta.push(".");
    ruta.push(que);
    PathBuf::from(ruta)
}

fn quitar(ruta: &Path) -> Result<()> {
    match std::fs::remove_dir_all(ruta) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

impl Estante {
    /// El de esa carpeta de datos, con lo que quedara a medias ya resuelto.
    #[must_use]
    pub fn en(datos: &Path) -> Self {
        let ruta = datos.join("piezas.json");
        // Uno que no se entiende no es motivo para quedarse sin nada: lo que hay puesto se vuelve a mirar.
        let registro = std::fs::read(&ruta)
            .ok()
            .and_then(|t| serde_json::from_slice(&t).ok())
            .unwrap_or_default();
        let estante = Self {
            ruta: Arc::new(ruta),
            dentro: Arc::new(Mutex::new(registro)),
        };
        if let Err(e) = estante.recomponer() {
            undaload_sistema::diario::anotar("piezas", e);
        }
        estante
    }

    fn abrir(&self) -> MutexGuard<'_, Registro> {
        self.dentro.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lo deja escrito de golpe: a medias no sirve de nada.
    fn guardar(&self, registro: &Registro) -> Result<()> {
        if let Some(carpeta) = self.ruta.parent() {
            std::fs::create_dir_all(carpeta)?;
        }
        let aparte = self.ruta.with_extension("json.tmp");
        {
            use std::io::Write as _;
            let mut archivo = std::fs::File::create(&aparte)?;
            archivo.write_all(&serde_json::to_vec_pretty(registro)?)?;
            archivo.sync_all()?;
        }
        std::fs::rename(aparte, &*self.ruta)
    }

    fn cambiar(&self, como: impl FnOnce(&mut Registro)) -> Result<()> {
        let mut dentro = self.abrir();
        let mut nuevo = dentro.clone();
        como(&mut nuevo);
        if nuevo != *dentro {
            self.guardar(&nuevo)?;
            *dentro = nuevo;
        }
        Ok(())
    }

    // --- la lista ---

    /// Se queda con una lista recién bajada, si vale y no es anterior a la que ya había.
    ///
    /// # Errors
    /// Si no vale; se sigue con la de antes.
    pub fn recibir(&self, sellada: &str, claves: &[[u8; 32]]) -> std::result::Result<(), Rechazo> {
        let nueva = Lista::abrir(sellada, claves)?;
        if self
            .lista()
            .is_some_and(|l| l.numero > nueva.numero || l.numero == nueva.numero && l != nueva)
        {
            return Err(Rechazo::Vieja);
        }
        if let Err(e) = self.cambiar(|r| r.lista = Some(nueva)) {
            undaload_sistema::diario::anotar("piezas", e);
        }
        Ok(())
    }

    /// La última que ha valido.
    #[must_use]
    pub fn lista(&self) -> Option<Lista> {
        self.abrir().lista.clone()
    }

    /// Cuándo se miró por última vez si había algo nuevo, en segundos desde 1970; 0, nunca.
    #[must_use]
    pub fn mirado(&self) -> u64 {
        self.abrir().mirado
    }

    /// Se acaba de mirar si hay algo nuevo.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar_mirado(&self) -> Result<()> {
        self.cambiar(|r| r.mirado = crate::ahora())
    }

    // --- lo que hay ---

    /// Lo que se sabe de esa pieza.
    #[must_use]
    pub fn puesta(&self, pieza: Pieza) -> Option<Puesta> {
        self.abrir().piezas.get(&pieza).cloned()
    }

    /// Apunta la que se acaba de instalar o la que se ha encontrado puesta. Lo que no valía sigue sin valer.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar(&self, pieza: Pieza, version: &str, huella: &str) -> Result<()> {
        self.cambiar(|r| {
            let p = r.piezas.entry(pieza).or_default();
            if p.version != version || p.huella != huella {
                *p = Puesta {
                    version: version.to_owned(),
                    huella: huella.to_owned(),
                    malas: std::mem::take(&mut p.malas),
                    anterior: p.anterior.take(),
                    huella_anterior: std::mem::take(&mut p.huella_anterior),
                    ..Puesta::default()
                };
            }
        })
    }

    /// Apunta un cambio que ha hecho otro, para las que guardan cada versión en su carpeta.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar_cambio(&self, pieza: Pieza, version: &str, huella: &str) -> Result<()> {
        self.cambiar(|r| {
            let antes = r.piezas.remove(&pieza).unwrap_or_default();
            r.piezas.insert(pieza, tras(&antes, version, huella));
        })
    }

    /// Ya no está instalada.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar(&self, pieza: Pieza) -> Result<()> {
        self.cambiar(|r| {
            r.piezas.remove(&pieza);
        })
    }

    /// Ha pasado la primera hora sin fallar.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn confirmar(&self, pieza: Pieza) -> Result<()> {
        self.cambiar(|r| {
            if let Some(p) = r.piezas.get_mut(&pieza) {
                p.estreno = false;
            }
        })
    }

    /// Ya no se guarda la de antes.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar_anterior(&self, pieza: Pieza) -> Result<()> {
        self.cambiar(|r| {
            if let Some(p) = r.piezas.get_mut(&pieza) {
                p.anterior = None;
                p.huella_anterior.clear();
            }
        })
    }

    /// Esa versión no vale en este Mac: no se vuelve a intentar.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn vetar(&self, pieza: Pieza, version: &str) -> Result<()> {
        self.cambiar(|r| vetar(r.piezas.entry(pieza).or_default(), version))
    }

    /// Da otra oportunidad a las que no valían aquí. Las retiradas en la lista siguen sin valer.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn perdonar(&self, pieza: Pieza) -> Result<()> {
        self.cambiar(|r| {
            if let Some(p) = r.piezas.get_mut(&pieza) {
                p.malas.clear();
            }
        })
    }

    /// La más nueva de las que no valen aquí, si lo es más que la que hay.
    #[must_use]
    pub fn apartada(&self, pieza: Pieza) -> Option<String> {
        let puesta = self.puesta(pieza)?;
        puesta
            .malas
            .into_iter()
            .filter(|m| es_mayor(m, &puesta.version))
            .reduce(|a, b| if es_mayor(&b, &a) { b } else { a })
    }

    /// ¿Se ha dicho que esa versión no vale, aquí o en la lista?
    #[must_use]
    pub fn no_vale(&self, pieza: Pieza, version: &str) -> bool {
        let r = self.abrir();
        let suya = |lista: &[String]| lista.iter().any(|v| v == version);
        r.piezas.get(&pieza).is_some_and(|p| suya(&p.malas))
            || r.lista
                .as_ref()
                .and_then(|l| l.ficha(pieza))
                .is_some_and(|f| suya(&f.retiradas))
    }

    /// La mejor entre la que trae la app y la de la lista: la más nueva que valga aquí.
    #[must_use]
    pub fn mejor(
        &self,
        pieza: Pieza,
        mac: SistemaMac,
        de_fabrica: Option<Entrega>,
    ) -> Option<Entrega> {
        let de_lista = self
            .lista()
            .and_then(|l| l.ficha(pieza)?.para(mac).cloned());
        // La lista, detrás: con la misma versión gana la suya, que puede traer una parte más nueva.
        de_fabrica
            .into_iter()
            .chain(de_lista)
            .filter(|e| !self.no_vale(pieza, &e.version))
            .reduce(|a, b| {
                if es_mayor(&a.version, &b.version) {
                    a
                } else {
                    b
                }
            })
    }

    /// La que habría que poner en lugar de la que hay, y por qué. Nada si está al día.
    #[must_use]
    pub fn pendiente(
        &self,
        pieza: Pieza,
        mac: SistemaMac,
        de_fabrica: Option<Entrega>,
    ) -> Option<(Entrega, Aviso)> {
        let puesta = self.puesta(pieza).filter(|p| !p.version.is_empty())?;
        let mejor = self.mejor(pieza, mac, de_fabrica)?;
        let retirada = self.no_vale(pieza, &puesta.version);
        let otra_parte = mejor.version == puesta.version
            && !puesta.huella.is_empty()
            && puesta.huella != mejor.huella();
        let toca = es_mayor(&mejor.version, &puesta.version)
            || otra_parte
            // Una que se ha retirado se cambia aunque haya que ir hacia atrás.
            || retirada && mejor.version != puesta.version;
        let aviso = if retirada {
            Aviso::Seguridad
        } else {
            self.lista()
                .and_then(|l| Some(l.ficha(pieza)?.aviso))
                .unwrap_or_default()
        };
        toca.then_some((mejor, aviso))
    }

    // --- el cambio ---

    /// Dónde está guardada la de antes.
    #[must_use]
    pub fn sitio_anterior(&self, sitio: &Path) -> PathBuf {
        self.aparte(sitio, "anterior")
    }

    fn aparte(&self, sitio: &Path, que: &str) -> PathBuf {
        junto_a(self.ruta.parent().unwrap_or(&self.ruta), sitio, que)
    }

    /// Pone `nueva` en `sitio` y guarda la que había. Las dos carpetas tienen que estar en el mismo disco.
    ///
    /// # Errors
    /// Si el disco no deja; sigue la que había.
    pub fn estrenar(
        &self,
        pieza: Pieza,
        sitio: &Path,
        nueva: &Path,
        version: &str,
        huella: &str,
    ) -> Result<()> {
        if !nueva.is_dir() {
            return Err(Error::other("no está la versión nueva"));
        }
        let (anterior, sobra) = (self.sitio_anterior(sitio), self.aparte(sitio, "sobra"));
        for padre in [sitio.parent(), anterior.parent()].into_iter().flatten() {
            std::fs::create_dir_all(padre)?;
        }
        quitar(&sobra)?;
        if anterior.exists() {
            std::fs::rename(&anterior, &sobra)?;
        }
        let habia = sitio.exists();
        let antes = self.puesta(pieza).unwrap_or_default();
        let queda = if habia {
            tras(&antes, version, huella)
        } else {
            Puesta {
                anterior: None,
                ..tras(&antes, version, huella)
            }
        };
        let obra = Obra {
            pieza,
            sitio: sitio.to_path_buf(),
            queda,
            que: if habia { Paso::Cambiar } else { Paso::Poner },
        };
        let hecho = self.cambiar(|r| r.obra = Some(obra)).and_then(|()| {
            if habia {
                std::fs::rename(sitio, &anterior)?;
            }
            std::fs::rename(nueva, sitio)
        });
        // Acaba lo que haya podido hacerse, o devuelve cada cosa a su sitio.
        self.recomponer()?;
        // Con el registro sin escribir no se ha llegado a mover nada: la de antes, a su sitio.
        self.reponer_sobra(sitio)?;
        hecho
    }

    /// Devuelve a su sitio la de antes. La que había no se vuelve a poner. Dice cuál queda.
    ///
    /// # Errors
    /// Si no hay ninguna guardada o el disco no deja.
    pub fn volver(&self, pieza: Pieza, sitio: &Path) -> Result<String> {
        let anterior = self.sitio_anterior(sitio);
        let Some(puesta) = self.puesta(pieza).filter(|_| anterior.is_dir()) else {
            return Err(Error::other("no hay ninguna versión anterior guardada"));
        };
        let queda = de_vuelta(puesta);
        let version = queda.version.clone();
        let obra = Obra {
            pieza,
            sitio: sitio.to_path_buf(),
            queda,
            que: Paso::Volver,
        };
        self.cambiar(|r| r.obra = Some(obra))?;
        self.recomponer()?;
        Ok(version)
    }

    /// Apunta una vuelta que ha hecho otro, para las que guardan cada versión en su carpeta.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn apuntar_vuelta(&self, pieza: Pieza, version: &str) -> Result<()> {
        self.cambiar(|r| {
            let puesta = r.piezas.remove(&pieza).unwrap_or_default();
            let queda = Puesta {
                version: version.to_owned(),
                ..de_vuelta(puesta)
            };
            r.piezas.insert(pieza, queda);
        })
    }

    /// Acaba o deshace el cambio que quedara a medias.
    fn recomponer(&self) -> Result<()> {
        let obra = self.abrir().obra.clone();
        let Some(Obra {
            pieza,
            sitio,
            queda,
            que,
        }) = obra
        else {
            return Ok(());
        };
        let anterior = self.sitio_anterior(&sitio);
        let acabada = match que {
            Paso::Poner => sitio.exists(),
            Paso::Cambiar if anterior.exists() && !sitio.exists() => {
                std::fs::rename(&anterior, &sitio)?;
                false
            }
            Paso::Cambiar => anterior.exists(),
            Paso::Volver => {
                let mala = self.aparte(&sitio, "mala");
                if anterior.exists() {
                    if sitio.exists() {
                        quitar(&mala)?;
                        std::fs::rename(&sitio, &mala)?;
                    }
                    std::fs::rename(&anterior, &sitio)?;
                }
                true
            }
        };
        self.cambiar(|r| {
            r.obra = None;
            if acabada {
                r.piezas.insert(pieza, queda);
            }
        })?;
        // Ya no hacen falta, y si no se pueden borrar no estorban.
        let _ = quitar(&self.aparte(&sitio, "mala"));
        if acabada && que == Paso::Cambiar {
            let _ = quitar(&self.aparte(&sitio, "sobra"));
        }
        self.reponer_sobra(&sitio)
    }

    /// La que se apartó para hacer sitio vuelve a ser la anterior si el cambio no llegó a hacerse.
    fn reponer_sobra(&self, sitio: &Path) -> Result<()> {
        let (anterior, sobra) = (self.sitio_anterior(sitio), self.aparte(sitio, "sobra"));
        if sobra.exists() && !anterior.exists() {
            std::fs::rename(sobra, anterior)?;
        }
        Ok(())
    }
}

/// Cómo queda el registro al pasar de `antes` a esa versión.
fn tras(antes: &Puesta, version: &str, huella: &str) -> Puesta {
    Puesta {
        version: version.to_owned(),
        huella: huella.to_owned(),
        anterior: (!antes.version.is_empty()).then(|| antes.version.clone()),
        huella_anterior: antes.huella.clone(),
        cambiada: crate::ahora(),
        estreno: true,
        malas: antes.malas.clone(),
    }
}

/// Cómo queda al volver a la de antes: la que se deja no se vuelve a poner.
fn de_vuelta(mut puesta: Puesta) -> Puesta {
    let dejada = std::mem::take(&mut puesta.version);
    vetar(&mut puesta, &dejada);
    Puesta {
        version: puesta.anterior.take().unwrap_or_default(),
        huella: std::mem::take(&mut puesta.huella_anterior),
        cambiada: crate::ahora(),
        estreno: false,
        ..puesta
    }
}

fn vetar(puesta: &mut Puesta, version: &str) {
    if version.is_empty() || puesta.malas.iter().any(|v| v == version) {
        return;
    }
    if puesta.malas.len() == MALAS {
        puesta.malas.remove(0);
    }
    puesta.malas.push(version.to_owned());
}

#[cfg(test)]
mod pruebas {
    use undaload_sistema::{Arquitectura, VersionMac};

    use super::*;
    use crate::lista::pruebas::{clave, entrega, firmada, lista};

    const MAC: SistemaMac = SistemaMac {
        version: VersionMac::nueva(27, 2, 0),
        arquitectura: Arquitectura::Arm64,
    };

    struct Banco {
        dir: PathBuf,
        sitio: PathBuf,
    }

    impl Banco {
        fn nuevo(nombre: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("undaload-estante-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("carpeta");
            Self {
                sitio: dir.join("deno"),
                dir,
            }
        }

        fn carpeta(&self, donde: &str, dice: &str) -> PathBuf {
            let ruta = self.dir.join(donde);
            std::fs::create_dir_all(&ruta).expect("carpeta");
            std::fs::write(ruta.join("programa"), dice).expect("programa");
            ruta
        }

        fn hay(&self, donde: &str) -> Option<String> {
            std::fs::read_to_string(self.dir.join(donde).join("programa")).ok()
        }

        fn estrenar(&self, estante: &Estante, version: &str) -> Result<()> {
            let nueva = self.carpeta("nueva", version);
            estante.estrenar(Pieza::Deno, &self.sitio, &nueva, version, version)
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn versiones(estante: &Estante) -> (String, Option<String>) {
        let p = estante.puesta(Pieza::Deno).expect("puesta");
        (p.version, p.anterior)
    }

    #[test]
    fn se_cambia_se_guarda_la_de_antes_y_se_puede_volver() {
        let b = Banco::nuevo("cambio");
        let e = Estante::en(&b.dir);
        b.estrenar(&e, "1.0").expect("la primera");
        assert_eq!(versiones(&e), ("1.0".into(), None));
        b.estrenar(&e, "2.0").expect("la segunda");
        b.estrenar(&e, "3.0").expect("la tercera");
        // Con otro que lee lo escrito: es lo que pasa al reabrir la app.
        let e = Estante::en(&b.dir);
        assert_eq!(versiones(&e), ("3.0".into(), Some("2.0".into())));
        assert_eq!(b.hay("deno").as_deref(), Some("3.0"));
        assert_eq!(b.hay("deno.anterior").as_deref(), Some("2.0"));
        assert_eq!(e.volver(Pieza::Deno, &b.sitio).expect("vuelve"), "2.0");
        assert_eq!(b.hay("deno").as_deref(), Some("2.0"));
        assert_eq!(b.hay("deno.anterior"), None);
        assert!(e.no_vale(Pieza::Deno, "3.0"), "no se insiste con esa");
        assert_eq!(e.apartada(Pieza::Deno).as_deref(), Some("3.0"));
        assert!(e.volver(Pieza::Deno, &b.sitio).is_err(), "no hay más");
        e.perdonar(Pieza::Deno).expect("se le da otra oportunidad");
        assert!(!e.no_vale(Pieza::Deno, "3.0"));
        let quedan = std::fs::read_dir(&b.dir).expect("carpeta").count();
        assert_eq!(quedan, 2, "la pieza y el registro, sin restos");
    }

    /// Se corta después de cada movimiento posible, y al reabrir siempre hay una que funciona.
    #[test]
    fn un_corte_a_medias_se_arregla_al_abrir() {
        type Corte = fn(&Banco);
        let casos: [(&str, Corte, &str, Option<&str>); 4] = [
            ("apuntado y nada más", |_| {}, "2.0", Some("1.0")),
            (
                "la que había, ya apartada",
                |b| {
                    std::fs::rename(&b.sitio, b.dir.join("deno.anterior")).expect("mover");
                },
                "2.0",
                Some("1.0"),
            ),
            (
                "todo movido y sin apuntar",
                |b| {
                    std::fs::rename(&b.sitio, b.dir.join("deno.anterior")).expect("mover");
                    std::fs::rename(b.dir.join("nueva"), &b.sitio).expect("mover");
                },
                "3.0",
                Some("2.0"),
            ),
            (
                "ni siquiera estaba la de antes",
                |b| {
                    std::fs::remove_dir_all(b.dir.join("deno.sobra")).expect("borrar");
                },
                "2.0",
                None,
            ),
        ];
        for (caso, cortar, queda, detras) in casos {
            let b = Banco::nuevo("corte");
            let e = Estante::en(&b.dir);
            b.estrenar(&e, "1.0").expect("la primera");
            b.estrenar(&e, "2.0").expect("la segunda");
            b.carpeta("nueva", "3.0");
            // Lo que hace `estrenar` antes de mover nada.
            std::fs::rename(b.dir.join("deno.anterior"), b.dir.join("deno.sobra")).expect("aparta");
            let obra = Obra {
                pieza: Pieza::Deno,
                sitio: b.sitio.clone(),
                queda: tras(&e.puesta(Pieza::Deno).expect("puesta"), "3.0", "3.0"),
                que: Paso::Cambiar,
            };
            e.cambiar(|r| r.obra = Some(obra)).expect("apuntar");
            cortar(&b);
            let e = Estante::en(&b.dir);
            assert_eq!(b.hay("deno").as_deref(), Some(queda), "{caso}");
            assert_eq!(b.hay("deno.anterior").as_deref(), detras, "{caso}");
            assert_eq!(versiones(&e).0, queda, "{caso}");
            assert!(!b.dir.join("deno.sobra").exists(), "{caso}: sin restos");
        }
    }

    #[test]
    fn una_vuelta_a_medias_se_acaba() {
        let b = Banco::nuevo("vuelta");
        let e = Estante::en(&b.dir);
        b.estrenar(&e, "1.0").expect("la primera");
        b.estrenar(&e, "2.0").expect("la segunda");
        let obra = Obra {
            pieza: Pieza::Deno,
            sitio: b.sitio.clone(),
            queda: de_vuelta(e.puesta(Pieza::Deno).expect("puesta")),
            que: Paso::Volver,
        };
        e.cambiar(|r| r.obra = Some(obra)).expect("apuntar");
        std::fs::rename(&b.sitio, b.dir.join("deno.mala")).expect("mover");
        let e = Estante::en(&b.dir);
        assert_eq!(b.hay("deno").as_deref(), Some("1.0"));
        assert_eq!(versiones(&e), ("1.0".into(), None));
        assert!(e.no_vale(Pieza::Deno, "2.0"));
        assert!(!b.dir.join("deno.mala").exists());
    }

    #[test]
    fn si_no_se_puede_mover_sigue_la_que_habia() {
        let b = Banco::nuevo("falla");
        let e = Estante::en(&b.dir);
        b.estrenar(&e, "1.0").expect("la primera");
        let falta = b.dir.join("no-existe");
        assert!(
            e.estrenar(Pieza::Deno, &b.sitio, &falta, "2.0", "")
                .is_err()
        );
        assert_eq!(b.hay("deno").as_deref(), Some("1.0"));
        assert_eq!(versiones(&e), ("1.0".into(), None));
    }

    #[test]
    fn se_elige_la_mas_nueva_que_valga_y_nunca_una_anterior() {
        let b = Banco::nuevo("elegir");
        let e = Estante::en(&b.dir);
        let una = clave();
        let claves = [una.public_key];
        let fabrica = || Some(entrega("2.9.9"));
        let toca = |e: &Estante| {
            e.pendiente(Pieza::Deno, MAC, fabrica())
                .map(|(n, a)| (n.version, a))
        };
        assert_eq!(toca(&e), None, "no está instalada");
        e.apuntar(Pieza::Deno, "2.9.8", "").expect("apuntar");
        assert_eq!(
            toca(&e),
            Some(("2.9.9".into(), Aviso::Ninguno)),
            "la de la app"
        );
        e.recibir(&firmada(&lista(5, "2.9.10"), &una), &claves)
            .expect("vale");
        assert_eq!(toca(&e), Some(("2.9.10".into(), Aviso::Ninguno)));
        e.vetar(Pieza::Deno, "2.9.10").expect("vetar");
        assert_eq!(toca(&e), Some(("2.9.9".into(), Aviso::Ninguno)));
        e.apuntar(Pieza::Deno, "2.9.11", "").expect("apuntar");
        assert_eq!(toca(&e), None, "la puesta es más nueva que todas");

        // Una lista vieja, o la misma con otra cosa dentro, no pasa por nueva.
        for vieja in [lista(4, "2.9.12"), lista(5, "2.9.12")] {
            assert_eq!(
                e.recibir(&firmada(&vieja, &una), &claves),
                Err(Rechazo::Vieja)
            );
        }
        // Retirada: aquí sí se va hacia atrás, y corre prisa.
        let mut l = lista(6, "2.9.9");
        l.piezas.get_mut("deno").expect("deno").retiradas = vec!["2.9.11".into()];
        e.recibir(&firmada(&l, &una), &claves).expect("vale");
        assert_eq!(toca(&e), Some(("2.9.9".into(), Aviso::Seguridad)));
        assert_eq!(Estante::en(&b.dir).lista().map(|l| l.numero), Some(6));
    }

    #[test]
    fn otra_parte_con_la_misma_version_tambien_se_cambia() {
        let b = Banco::nuevo("parte");
        let e = Estante::en(&b.dir);
        let antes = entrega("2.9.9");
        e.apuntar(Pieza::Deno, "2.9.9", &antes.huella())
            .expect("apuntar");
        assert!(e.pendiente(Pieza::Deno, MAC, Some(antes.clone())).is_none());
        let mut otra = antes;
        otra.partes[0].sha256 = "a".repeat(64);
        assert!(e.pendiente(Pieza::Deno, MAC, Some(otra)).is_some());
    }

    #[test]
    fn de_una_app_de_aplicaciones_la_de_antes_no_queda_a_la_vista() {
        let b = Banco::nuevo("app");
        let datos = b.dir.join("datos");
        let app = b.dir.join("Aplicaciones/ScummVM.app");
        let e = Estante::en(&datos);
        for version in ["1.0", "2.0"] {
            let nueva = b.carpeta("nueva", version);
            e.estrenar(Pieza::Scummvm, &app, &nueva, version, "")
                .expect("se cambia");
        }
        let en_aplicaciones = std::fs::read_dir(b.dir.join("Aplicaciones")).expect("carpeta");
        assert_eq!(en_aplicaciones.count(), 1);
        assert_eq!(e.volver(Pieza::Scummvm, &app).expect("vuelve"), "1.0");
        assert_eq!(b.hay("Aplicaciones/ScummVM.app").as_deref(), Some("1.0"));
    }

    #[test]
    fn un_registro_ilegible_no_impide_abrir() {
        let b = Banco::nuevo("ilegible");
        std::fs::write(b.dir.join("piezas.json"), "{\"piezas\":").expect("roto");
        let e = Estante::en(&b.dir);
        assert_eq!(e.puesta(Pieza::Deno), None);
        b.estrenar(&e, "1.0").expect("se puede seguir");
    }
}
