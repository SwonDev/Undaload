//! Lo que el análisis ha apartado: verlo, tirarlo o devolverlo a su sitio. El antivirus también se
//! equivoca.

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use super::EngineManager;
use super::carpeta::{deshacer, llevar};
use crate::Result;
use crate::directa::sanear_nombre;
use crate::engine::EngineKind;
use crate::nombre_de;
use crate::store::{Descarga, FichaApartado, NuevoApartado};

/// Un archivo en la cuarentena.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apartado {
    /// De qué descarga era. Lo que apartó una versión anterior no lo dice.
    pub de: Option<DeDonde>,
    /// Cómo se llama en la cuarentena.
    pub nombre: String,
    /// Dónde está ahora.
    pub sitio: PathBuf,
    pub tamano: u64,
    /// Cuándo se apartó, en segundos Unix.
    pub fecha: i64,
}

/// De dónde salió un archivo apartado, y por qué.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeDonde {
    /// Su número en la base.
    pub ficha: i64,
    pub infohash: String,
    /// El nombre de la descarga.
    pub titulo: String,
    /// El suyo dentro de ella.
    pub archivo: String,
    pub motivo: String,
    /// Dónde estaba.
    pub origen: PathBuf,
    /// Cómo era al apartarlo: si ha cambiado, no se devuelve.
    pub sha256: String,
}

impl Apartado {
    /// ¿Era de esa descarga?
    #[must_use]
    pub fn es_de(&self, infohash: &str) -> bool {
        self.de.as_ref().is_some_and(|d| d.infohash == infohash)
    }
}

impl EngineManager {
    /// Lo que hay en `cuarentena`, lo último primero.
    ///
    /// # Errors
    /// Si no se puede leer la carpeta o la base.
    pub fn apartados(&self, cuarentena: &Path) -> Result<Vec<Apartado>> {
        self.reconocer_los_de_antes(cuarentena)?;
        let store = &self.inner.store;
        let mut lista = Vec::new();
        let mut vistos = HashSet::new();
        for f in store.apartados()? {
            if self.volviendo().contains(&f.id) {
                // De camino a otro disco, el de aquí sigue un rato: no es uno sin dueño.
                vistos.insert(f.sitio);
                continue;
            }
            if self.acabar_de_volver(&f)? {
                continue;
            }
            let Some(m) = f.sitio.symlink_metadata().ok().filter(|m| m.is_file()) else {
                // Se tiró desde el Finder.
                if f.sitio.starts_with(cuarentena) && cuarentena.is_dir() {
                    store.apartado_tirado(f.id)?;
                }
                continue;
            };
            vistos.insert(f.sitio.clone());
            lista.push(Apartado {
                nombre: nombre_de(&f.sitio),
                sitio: f.sitio,
                tamano: m.len(),
                fecha: f.fecha,
                de: Some(DeDonde {
                    ficha: f.id,
                    infohash: f.infohash,
                    titulo: f.titulo,
                    archivo: f.archivo,
                    motivo: f.motivo,
                    origen: f.origen,
                    sha256: f.sha256,
                }),
            });
        }
        let entradas = match std::fs::read_dir(cuarentena) {
            Ok(entradas) => entradas,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(lista),
            Err(e) => return Err(e.into()),
        };
        for entrada in entradas.flatten() {
            let sitio = entrada.path();
            // `metadata` de una entrada no sigue los enlaces.
            let Some(m) = entrada.metadata().ok().filter(std::fs::Metadata::is_file) else {
                continue;
            };
            let nombre = nombre_de(&sitio);
            if !vistos.contains(&sitio) && !nombre.starts_with('.') {
                lista.push(Apartado {
                    de: None,
                    nombre,
                    tamano: m.len(),
                    // Moverlo no cambia su fecha de escritura, pero sí la de su ficha en el disco.
                    fecha: m.ctime(),
                    sitio,
                });
            }
        }
        lista.sort_by_key(|a| std::cmp::Reverse(a.fecha));
        Ok(lista)
    }

    fn volviendo(&self) -> MutexGuard<'_, HashSet<i64>> {
        self.inner
            .volviendo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Si la app se cerró mientras volvía, decide según dónde esté el archivo. Dice si ya no está aquí.
    fn acabar_de_volver(&self, f: &FichaApartado) -> Result<bool> {
        let store = &self.inner.store;
        let Some(v) = store.volviendo(f.id)? else {
            return Ok(false);
        };
        if crate::salud::volumen_ausente(&v.vuelve_a).is_some() {
            // Hasta que se conecte no se sabe si llegó.
            return Ok(!f.sitio.exists());
        }
        let es_el = |ruta: &Path| {
            let llano = ruta.symlink_metadata().is_ok_and(|m| m.is_file());
            llano && crate::hash::sha256_archivo(ruta).is_ok_and(|h| h == f.sha256)
        };
        let entradas = std::fs::read_dir(&v.vuelve_a).into_iter().flatten();
        let llego = entradas
            .flatten()
            .map(|e| e.path())
            .any(|r| se_aparto_como(&nombre_de(&r), &v.con_nombre) && es_el(&r));
        if !llego {
            store.no_vuelve(&f.sha256, Some(f.id), v.recien_admitido)?;
            return Ok(false);
        }
        store.recuperado(f.id, &f.infohash, &f.archivo)?;
        if f.sitio.exists() {
            // Era a otro disco: la copia está entera y falta quitar esta.
            std::fs::remove_file(&f.sitio)?;
        }
        Ok(true)
    }

    /// Una versión anterior no apuntaba de dónde salía lo que apartaba. Se sabe por su nombre si solo puede
    /// ser de una descarga; si no, se queda sin dueño.
    fn reconocer_los_de_antes(&self, cuarentena: &Path) -> Result<()> {
        let store = &self.inner.store;
        let mut faltan = store.malware_sin_apuntar()?;
        if faltan.is_empty() || !cuarentena.is_dir() {
            return Ok(());
        }
        let mut analisis = HashMap::new();
        for (infohash, _, _) in &faltan {
            if !analisis.contains_key(infohash) {
                analisis.insert(infohash.clone(), store.analisis(infohash)?);
            }
        }
        // El que no se pudo apartar sigue en su sitio.
        faltan.retain(|(infohash, archivo, _)| {
            let a = analisis.get(infohash).and_then(Option::as_ref);
            a.is_none_or(|a| a.no_se_aislo(archivo).is_none())
        });
        let conocidos: HashSet<PathBuf> = store.apartados()?.into_iter().map(|f| f.sitio).collect();
        let mut sueltos = Vec::new();
        for entrada in std::fs::read_dir(cuarentena)?.flatten() {
            let sitio = entrada.path();
            if let Ok(m) = entrada.metadata()
                && m.is_file()
                && !conocidos.contains(&sitio)
            {
                sueltos.push((nombre_de(&sitio), sitio, m.ctime()));
            }
        }
        for (infohash, archivo, ruta) in &faltan {
            let nombre = nombre_de(Path::new(archivo));
            let iguales = faltan
                .iter()
                .filter(|(_, otro, _)| nombre_de(Path::new(otro)) == nombre);
            let mut suyos = sueltos
                .iter()
                .filter(|(n, _, _)| se_aparto_como(n, &nombre));
            let (Some((_, sitio, fecha)), None, 1) = (suyos.next(), suyos.next(), iguales.count())
            else {
                continue;
            };
            let origen = if !ruta.is_dir() && nombre_de(ruta) == nombre {
                ruta.clone()
            } else {
                ruta.join(archivo)
            };
            store.apuntar_apartado(&NuevoApartado {
                infohash,
                archivo,
                origen: &origen,
                sitio,
                motivo: "El análisis lo tomó por malware con una versión anterior, que no apuntaba \
                         por qué",
                sha256: &crate::hash::sha256_archivo(sitio)?,
                fecha: *fecha,
            })?;
        }
        Ok(())
    }

    /// Devuelve un archivo a su descarga, o a la carpeta general si no se sabe de cuál era. No se vuelve a
    /// apartar uno igual, pero tampoco pasa por limpio. No pisa nada: dice dónde ha quedado.
    ///
    /// # Errors
    /// Si ya no está, ha cambiado, falta su disco, no se puede mover o no se puede apuntar: entonces sigue
    /// apartado, y consta como antes.
    pub async fn recuperar_apartado(&self, a: &Apartado) -> Result<PathBuf> {
        let (sitio, esperado) = (a.sitio.clone(), a.de.as_ref().map(|d| d.sha256.clone()));
        let sha256 =
            tokio::task::spawn_blocking(move || crate::hash::sha256_archivo(&sitio)).await??;
        if esperado.is_some_and(|e| e != sha256) {
            return Err("ese archivo ha cambiado desde que se apartó: no lo devuelvo".into());
        }
        let ficha = match &a.de {
            Some(de) => self.inner.store.obtener(&de.infohash)?,
            None => None,
        };
        let destino = match (&a.de, &ficha) {
            // Su descarga puede haberse movido desde entonces.
            (Some(de), Some(d)) => match d.ruta.as_deref().map(Path::new) {
                Some(ruta) if d.motor == EngineKind::Rqbit && ruta != de.origen => {
                    let suya = ruta.join(&de.archivo);
                    if ruta.is_dir() { suya } else { ruta.to_owned() }
                }
                Some(ruta) if !ruta.is_dir() => ruta.to_owned(),
                _ => de.origen.clone(),
            },
            (Some(de), None) => de.origen.clone(),
            (None, _) => self
                .carpeta_general()
                .ok_or("no hay carpeta de descargas")?
                .join(&a.nombre),
        };
        let carpeta = destino
            .parent()
            .ok_or("no se sabe dónde estaba")?
            .to_owned();
        crate::salud::crear_carpeta_segura(&carpeta).map_err(|e| {
            crate::salud::CausaFallo::clasificar_io(&e, Some(&carpeta))
                .mensaje_usuario(Some(&carpeta))
        })?;
        // Un torrent puede haber dejado en su sitio un hueco del mismo tamaño.
        let de_torrent = ficha.as_ref().is_some_and(|d| d.motor == EngineKind::Rqbit);
        if de_torrent
            && destino
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.blocks() == 0)
        {
            std::fs::remove_file(&destino)?;
        }
        // Antes de moverlo: si se analizara justo entonces, se apartaría otra vez.
        let ficha_id = a.de.as_ref().map(|d| d.ficha);
        let _vuelve = ficha_id.map(|id| Volviendo::nueva(self, id));
        let nombre = sanear_nombre(&nombre_de(&destino));
        let store = &self.inner.store;
        let nueva = store.admitir(&sha256, ficha_id, &carpeta, &nombre)?;
        let sitio = a.sitio.clone();
        let llevado =
            tokio::task::spawn_blocking(move || llevar(&sitio, &carpeta, &nombre, None)).await;
        let (puesto, copiado) = match llevado.map_err(Into::into).flatten() {
            Ok(llevado) => llevado,
            Err(e) => {
                store.no_vuelve(&sha256, ficha_id, nueva)?;
                return Err(e);
            }
        };
        if let Some(de) = &a.de
            && let Err(e) = store.recuperado(de.ficha, &de.infohash, &de.archivo)
        {
            let e = deshacer(&a.sitio, &puesto, copiado, e);
            // Si no se deja, ya está fuera: sigue apuntado, y al mirar otra vez se acaba.
            if a.sitio.exists() {
                store.no_vuelve(&sha256, ficha_id, nueva)?;
            }
            return Err(e);
        }
        if copiado && let Err(e) = std::fs::remove_file(&a.sitio) {
            // Ya ha vuelto, comprobado: lo que queda es una copia, y se ve en la cuarentena.
            undaload_sistema::diario::anotar(
                "cuarentena",
                undaload_sistema::diario::del_disco(e.kind()),
            );
        }
        // El archivo ya está fuera: si su motor no se entera, la lista dirá lo que vea en el disco.
        if let Some(d) = ficha
            && let Err(e) = self.decir_donde_esta(&d, &puesto, puesto == destino).await
        {
            undaload_sistema::diario::anotar("cuarentena", e);
        }
        Ok(puesto)
    }

    async fn decir_donde_esta(&self, d: &Descarga, puesto: &Path, en_su_sitio: bool) -> Result<()> {
        match d.motor {
            // Que sepa que ya no le falta: si no, lo volvería a bajar encima.
            EngineKind::Rqbit => self.comprobar_datos(&d.infohash).await.map(drop),
            _ if en_su_sitio => Ok(()),
            _ => self.situar_en_su_motor(d, puesto),
        }
    }

    /// Lo manda a la Papelera.
    ///
    /// # Errors
    /// Si macOS no lo admite.
    pub fn tirar_apartado(&self, cuarentena: &Path, a: &Apartado) -> Result<()> {
        crate::salud::mover_a_papelera(std::slice::from_ref(&a.sitio), cuarentena)?;
        if let Some(de) = &a.de {
            self.inner.store.apartado_tirado(de.ficha)?;
        }
        Ok(())
    }
}

/// Mientras dura, ese apartado está de camino.
struct Volviendo<'a>(&'a EngineManager, i64);

impl<'a> Volviendo<'a> {
    fn nueva(gestor: &'a EngineManager, ficha: i64) -> Self {
        gestor.volviendo().insert(ficha);
        Self(gestor, ficha)
    }
}

impl Drop for Volviendo<'_> {
    fn drop(&mut self) {
        self.0.volviendo().remove(&self.1);
    }
}

/// ¿Puede llamarse así en la cuarentena uno que se llamaba `nombre`? Si ya había otro, lleva un número.
fn se_aparto_como(alli: &str, nombre: &str) -> bool {
    let partes = |n: &str| match n.rsplit_once('.') {
        Some((raiz, extension)) if !extension.is_empty() => {
            (raiz.to_owned(), Some(extension.to_owned()))
        }
        _ => (n.to_owned(), None),
    };
    let ((alli_raiz, alli_ext), (raiz, ext)) = (partes(alli), partes(nombre));
    alli == nombre
        || alli_ext == ext
            && alli_raiz
                .strip_prefix(&raiz)
                .and_then(|r| r.strip_prefix('-'))
                .is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EstadoDescarga;
    use crate::gate::Gate;
    use crate::manager::pruebas::gestor;
    use crate::salud::basura::Basura;
    use crate::verificacion::{Resumen, resultado_guardado, verificar_archivos_en};

    const MALO: &str = "vídeo.mp4.exe";

    struct Banco {
        base: PathBuf,
        m: EngineManager,
    }

    impl Banco {
        fn nuevo(que: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("undaload-apartados-{que}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("bajadas")).expect("base");
            let base = base.canonicalize().expect("base");
            let m = gestor(&base.join("bajadas"));
            let b = Self { base, m };
            std::fs::write(b.suyo(), b"MZ\x90\0 programa").expect("malo");
            let ficha = Descarga {
                infohash: "directa:x".into(),
                nombre: "La obra".into(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(13),
                ruta: Some(b.suyo().display().to_string()),
            };
            b.m.store().alta(&ficha).expect("alta");
            b
        }

        fn suyo(&self) -> PathBuf {
            self.base.join("bajadas").join(MALO)
        }

        fn cuarentena(&self) -> PathBuf {
            self.base.join("Cuarentena")
        }

        async fn analizar(&self) -> Resumen {
            let gate = Gate::nueva(self.m.store().clone(), self.cuarentena());
            let raiz = self.base.join("bajadas");
            verificar_archivos_en(&gate, "directa:x", &self.suyo(), &[self.suyo()], &raiz)
                .await
                .expect("analizar")
        }

        fn hay(&self) -> Vec<Apartado> {
            self.m.apartados(&self.cuarentena()).expect("apartados")
        }
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[tokio::test]
    async fn se_ve_por_que_se_aparto_y_recuperado_no_vuelve_ni_pasa_por_limpio() {
        let b = Banco::nuevo("recuperar");
        assert!(b.hay().is_empty(), "sin carpeta no hay nada");
        assert_eq!(b.analizar().await.aislados, [MALO]);
        let apartados = b.hay();
        let [a] = &apartados[..] else {
            panic!("{apartados:?}")
        };
        let de = a.de.as_ref().expect("se sabe de cuál es");
        assert_eq!((de.titulo.as_str(), de.archivo.as_str()), ("La obra", MALO));
        assert!(de.motivo.contains("se hace pasar") || de.motivo.contains("Se hace pasar"));
        assert!(!b.suyo().exists());

        // Si mientras tanto hay otro en su sitio, no se pisa.
        std::fs::write(b.suyo(), "de la persona").expect("otro");
        let puesto = b.m.recuperar_apartado(a).await.expect("recuperar");
        assert_ne!(puesto, b.suyo());
        assert_eq!(std::fs::read(b.suyo()).expect("leer"), b"de la persona");
        assert!(b.hay().is_empty() && !a.sitio.exists());
        std::fs::rename(&puesto, b.suyo()).expect("a su sitio");

        let r = b.analizar().await;
        assert!(b.suyo().is_file(), "se lo ha vuelto a llevar");
        assert_eq!(r.recuperados, [MALO]);
        assert!(r.aislados.is_empty() && r.dudosos.is_empty());
        assert!(!b.m.tiene_malware("directa:x").expect("leer"));
        // Y al reabrir se dice lo mismo, no que está limpio.
        let guardado = resultado_guardado(b.m.store(), "directa:x", &b.suyo(), None);
        assert!(guardado.is_none_or(|g| g.recuperados == [MALO]));
        assert!(
            crate::verificacion::resultado_de_antes(b.m.store(), "directa:x", &b.suyo(), None)
                .is_none()
        );
    }

    /// Si no se puede llevar a su sitio, todo sigue como estaba: apartado, con malware y sin admitir.
    #[tokio::test]
    async fn si_no_se_puede_devolver_sigue_apartado_y_consta() {
        let b = Banco::nuevo("no-se-puede");
        b.analizar().await;
        let a = b.hay().remove(0);
        let sha256 = a.de.as_ref().expect("de").sha256.clone();
        let bajadas = b.base.join("bajadas");
        let permisos = |modo| {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&bajadas, std::fs::Permissions::from_mode(modo))
                .expect("permisos");
        };
        permisos(0o555);
        let fallo = b.m.recuperar_apartado(&a).await;
        permisos(0o755);
        assert!(fallo.is_err(), "{fallo:?}");
        assert_eq!(b.hay(), std::slice::from_ref(&a));
        assert!(b.m.tiene_malware("directa:x").expect("leer"));
        assert!(!b.m.store().se_recupero(&sha256).expect("leer"));
        b.m.recuperar_apartado(&a).await.expect("ahora sí");
        assert!(b.suyo().is_file());
    }

    /// El archivo ya había vuelto a su carpeta y la app decía que no, con el
    /// malware puesto y la ficha perdida.
    #[tokio::test]
    async fn si_no_se_puede_apuntar_que_vuelve_no_vuelve() {
        for corte in [
            "INSERT ON cambios_a_medias",
            "DELETE ON veredictos",
            "DELETE ON cuarentena",
        ] {
            let b = Banco::nuevo("sin-apuntar");
            b.analizar().await;
            let a = b.hay().remove(0);
            let sha256 = a.de.as_ref().expect("de").sha256.clone();
            b.m.store().sin_dejar(corte);
            assert!(b.m.recuperar_apartado(&a).await.is_err(), "{corte}");
            b.m.store().dejar();
            assert!(!b.suyo().exists() && a.sitio.is_file(), "{corte}");
            assert_eq!(b.hay(), std::slice::from_ref(&a), "{corte}");
            assert!(b.m.tiene_malware("directa:x").expect("leer"), "{corte}");
            assert!(!b.m.store().se_recupero(&sha256).expect("leer"), "{corte}");
            b.m.recuperar_apartado(&a).await.expect("ahora sí");
            assert!(b.suyo().is_file() && b.hay().is_empty(), "{corte}");
        }
    }

    /// La app se cierra a mitad de devolverlo: al mirar otra vez, o ha vuelto o sigue apartado.
    #[tokio::test]
    async fn un_corte_al_devolver_se_acaba_o_se_deshace() {
        let b = Banco::nuevo("corte-devolver");
        b.analizar().await;
        let a = b.hay().remove(0);
        let de = a.de.clone().expect("de");
        let bajadas = b.base.join("bajadas");
        let empezar = || {
            let store = b.m.store();
            assert!(
                store
                    .admitir(&de.sha256, Some(de.ficha), &bajadas, MALO)
                    .expect("apunte")
            );
        };
        // Antes de moverlo.
        empezar();
        assert_eq!(b.hay(), std::slice::from_ref(&a));
        assert!(!b.m.store().se_recupero(&de.sha256).expect("leer"));
        assert!(b.m.tiene_malware("directa:x").expect("leer"));
        // Copiado a otro disco y sin quitar de aquí, con el nombre bueno cogido.
        empezar();
        std::fs::write(b.suyo(), "de la persona").expect("otro");
        let puesto = bajadas.join("vídeo.mp4-2.exe");
        std::fs::copy(&a.sitio, &puesto).expect("copia");
        assert!(b.hay().is_empty() && !a.sitio.exists());
        assert!(puesto.is_file() && b.suyo().is_file());
        assert!(b.m.store().se_recupero(&de.sha256).expect("leer"));
        assert!(!b.m.tiene_malware("directa:x").expect("leer"));
        assert!(b.m.store().cambios_a_medias().expect("leer").is_empty());
    }

    /// Movido y sin apuntar: antes se perdía la ficha y quedaba el malware puesto.
    #[tokio::test]
    async fn un_corte_con_el_archivo_ya_fuera_lo_da_por_devuelto() {
        let b = Banco::nuevo("corte-fuera");
        b.analizar().await;
        let a = b.hay().remove(0);
        let de = a.de.clone().expect("de");
        b.m.store()
            .admitir(&de.sha256, Some(de.ficha), &b.base.join("bajadas"), MALO)
            .expect("apunte");
        std::fs::rename(&a.sitio, b.suyo()).expect("mover");
        assert!(b.hay().is_empty());
        assert!(!b.m.tiene_malware("directa:x").expect("leer"));
        assert!(
            b.analizar().await.aislados.is_empty(),
            "se lo vuelve a llevar"
        );
    }

    /// Lo que apartó una versión anterior vuelve a su descarga si solo puede ser de ella.
    #[tokio::test]
    async fn lo_apartado_sin_apuntar_se_reconoce_si_no_hay_duda() {
        let b = Banco::nuevo("de-antes");
        b.analizar().await;
        let apuntado = b.hay().remove(0);
        let ficha = apuntado.de.as_ref().expect("de").ficha;
        // Como lo dejaba la versión anterior, y con otro del mismo nombre: no se sabe cuál es.
        b.m.store().olvidar_apartado(ficha).expect("sin ficha");
        let otro = b.cuarentena().join("vídeo.mp4-2.exe");
        std::fs::write(&otro, "x").expect("otro");
        assert!(b.hay().iter().all(|a| a.de.is_none()), "{:?}", b.hay());
        std::fs::remove_file(&otro).expect("quitar");

        let a = b.hay().remove(0);
        let de = a.de.as_ref().expect("solo puede ser suyo");
        assert_eq!((de.infohash.as_str(), &de.origen), ("directa:x", &b.suyo()));
        assert_eq!(b.hay(), std::slice::from_ref(&a), "se apunta una vez");
        assert_eq!(b.m.recuperar_apartado(&a).await.expect("vuelve"), b.suyo());
        assert!(!b.m.tiene_malware("directa:x").expect("leer"));
    }

    /// Tirado el suyo, uno que se llame igual es de otra: no se le da.
    #[tokio::test]
    async fn a_la_que_ya_se_tiro_lo_suyo_no_se_le_da_el_de_otra() {
        let b = Banco::nuevo("de-otra");
        b.analizar().await;
        let _basura = Basura::de(&b.base);
        b.m.tirar_apartado(&b.cuarentena(), &b.hay()[0])
            .expect("tirar");
        assert!(b.hay().is_empty());
        std::fs::write(b.cuarentena().join(MALO), "de otra").expect("otro");
        let hay = b.hay();
        assert!(hay.len() == 1 && hay[0].de.is_none(), "{hay:?}");
        assert!(b.m.tiene_malware("directa:x").expect("leer"));
    }

    #[test]
    fn el_nombre_en_la_cuarentena_puede_llevar_un_numero() {
        for (alli, nombre, si) in [
            ("obra.exe", "obra.exe", true),
            ("obra-2.exe", "obra.exe", true),
            ("obra-2", "obra", true),
            ("obra-1.exe", "obra.exe", false),
            ("obra-dos.exe", "obra.exe", false),
            ("obra-2.zip", "obra.exe", false),
            ("obrador.exe", "obra.exe", false),
        ] {
            assert_eq!(se_aparto_como(alli, nombre), si, "{alli} {nombre}");
        }
    }

    /// Quitar la descarga no se lleva lo apartado, y lo de antes de que se apuntara también se ve.
    #[tokio::test]
    async fn sobrevive_a_quitar_su_descarga_y_se_puede_tirar() {
        let b = Banco::nuevo("tirar");
        b.analizar().await;
        std::fs::write(b.cuarentena().join("antiguo.exe"), "x").expect("antiguo");
        b.m.store().quitar("directa:x").expect("quitar");
        let _basura = Basura::de(&b.base);
        let apartados = b.hay();
        assert_eq!(apartados.len(), 2, "{apartados:?}");
        assert_eq!(apartados.iter().filter(|a| a.de.is_none()).count(), 1);
        for a in &apartados {
            b.m.tirar_apartado(&b.cuarentena(), a).expect("tirar");
            assert!(!a.sitio.exists());
        }
        assert!(b.hay().is_empty());
    }
}
