//! La carpeta donde aMule deja lo que termina, y pasar a ella lo que dejó cuando era la de descargas.
//!
//! aMule comparte entera la suya. Mientras fue la general, salía a la red lo que bajaban los torrents y la
//! web. Ahora es «eD2k», dentro de la general, y solo escribe él.

use std::io::{Error, ErrorKind};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::EngineManager;
use super::ordenes::el_de_la_huella;
use crate::Result;
use crate::abridor::Marcha;
use crate::engine::{EngineKind, EstadoDescarga};
use crate::restos::{DEJADO, por_copiar};
use crate::store::Descarga;

/// La carpeta de lo de eD2k, dentro de la general o de la que elige la persona.
pub const CARPETA_ED2K: &str = "eD2k";

impl EngineManager {
    /// Pasa a la carpeta de eD2k lo suyo que siga en la general, y dice cuántos ha movido. Se puede cortar
    /// en cualquier momento: la próxima vez acaba lo que falte. Lee archivos enteros.
    pub(super) fn recoger_lo_de_ed2k(&self) -> Result<usize> {
        let (Some(general), Some(suya)) = (self.carpeta_general(), self.carpeta_de_ed2k()) else {
            return Ok(0);
        };
        if self.inner.recogiendo.swap(true, Ordering::AcqRel) {
            return Ok(0);
        }
        let hecho = self.recoger_en(&general, &suya);
        self.inner.recogiendo.store(false, Ordering::Release);
        hecho
    }

    /// Lleva una terminada a la carpeta de eD2k que hay o toca en `destino`: es la única que comparte aMule.
    pub(super) async fn mudar_de_ed2k(
        &self,
        d: &Descarga,
        ruta: PathBuf,
        destino: &Path,
        marcha: Option<Arc<Marcha>>,
    ) -> Result<()> {
        let elegida = if destino.ends_with(CARPETA_ED2K) {
            destino.parent().unwrap_or(destino)
        } else {
            destino
        };
        let mut suya = elegida.join(CARPETA_ED2K);
        // Si no es la general, aMule tiene que saber que también es suya. Apagado, se lo dirá quien baje
        // algo en ella.
        if Some(&suya) != self.carpeta_de_ed2k().as_ref()
            && self.inner.amule_propio.lock().await.is_some()
            && let (Some(carpeta), _) = self.donde_acaba_en_ed2k(Some(elegida)).await?
        {
            suya = carpeta;
        }
        let (gestor, id, tamano) = (self.clone(), d.infohash.clone(), d.tamano);
        let _mudandose = self.empieza_una_mudanza();
        tokio::task::spawn_blocking(move || {
            // Con el turno desde antes de crearla: vacía, la quitaría quien recoge las que sobran.
            let _turno = gestor.turno_de_huellas();
            crate::salud::crear_carpeta_segura(&suya)?;
            let origen =
                el_de_la_huella(&ruta, tamano, &id)?.ok_or("su archivo ya no está en su sitio")?;
            let puesta = llevar(&origen, &suya, &id, marcha.as_deref())?;
            // Si no se pudiera apuntar, se encontrará por su huella en la carpeta de eD2k.
            gestor.inner.store.cambiar_ruta(&id, &puesta)?;
            gestor.que_lo_sigan(Some(origen), Some(puesta.clone()));
            gestor.dar_por_suyo(&id, &puesta)
        })
        .await?
    }

    fn recoger_en(&self, general: &Path, suya: &Path) -> Result<usize> {
        crate::salud::crear_carpeta_segura(suya)?;
        tirar_copias_a_medias(suya);
        let mut movidos = 0;
        for d in self.inner.store.listar()? {
            // De una en una, y leída otra vez: entretanto se ha podido encontrar o quitar.
            let _turno = self.turno_de_huellas();
            let Some(d) = self.inner.store.obtener(&d.infohash)? else {
                continue;
            };
            let terminada = d.motor == EngineKind::Amule && d.estado == EstadoDescarga::Completada;
            if !terminada || self.inner.store.es_compartido_propio(&d.infohash)? {
                continue;
            }
            let pista = self.inner.store.pista(&d.infohash)?.map(|(r, _)| r);
            let apuntada = d.ruta.as_ref().map(PathBuf::from).or(pista);
            let Some(esperado) = esperado(&d, apuntada.as_deref(), general) else {
                continue;
            };
            // La huella, siempre: con el nombre y el tamaño podría ser de la persona.
            let suyo = |r: &Path| el_de_la_huella(r, d.tamano, &d.infohash).ok().flatten();
            let puesto = esperado.file_name().map(|n| suya.join(n));
            let puesto = puesto.as_deref().and_then(suyo);
            let ruta = match (suyo(&esperado), puesto) {
                (None, None) => continue,
                (None, Some(ya)) => ya,
                // Otra copia igual que no consta como suya es de la persona o de otro motor.
                (Some(origen), Some(ya)) if apuntada.as_ref() != Some(&origen) => ya,
                (Some(origen), ya) => {
                    let llevado = match ya {
                        // Se cortó con la copia hecha y el original sin quitar.
                        Some(ya) => std::fs::remove_file(&origen).map(|()| ya),
                        None => llevar(&origen, suya, &d.infohash, None),
                    };
                    match llevado {
                        Ok(ruta) => {
                            movidos += 1;
                            ruta
                        }
                        Err(e) => {
                            // Sigue donde estaba, y con su ruta: se intenta la próxima vez.
                            undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e));
                            continue;
                        }
                    }
                }
            };
            self.inner.store.cambiar_ruta(&d.infohash, &ruta)?;
            self.dar_por_suyo(&d.infohash, &ruta)?;
        }
        Ok(movidos)
    }
}

/// Dónde lo dejó aMule en la general. Nada si `apuntada` dice que está o que iba a otro sitio: la misma
/// huella demuestra que el contenido es el mismo, no que lo bajara aMule.
fn esperado(d: &Descarga, apuntada: Option<&Path>, general: &Path) -> Option<PathBuf> {
    // Desde que aMule tiene su carpeta, siempre se apunta una que se llama así.
    let de_ahora = |r: &Path| {
        let dentro = r.strip_prefix(general).unwrap_or(r);
        dentro.iter().any(|parte| parte == CARPETA_ED2K)
    };
    match apuntada {
        Some(r) if de_ahora(r) => None,
        Some(r) if r.parent() == Some(general) && !r.is_dir() => Some(r.to_owned()),
        Some(r) if r.is_file() => None,
        _ => super::panorama::en_carpeta(general, &d.nombre),
    }
}

fn a_medias(huella: &str) -> String {
    format!(".{huella}.undaload")
}

fn tirar_copias_a_medias(carpeta: &Path) {
    for entrada in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let nombre = entrada.file_name();
        let nuestra = nombre
            .to_str()
            .and_then(|n| {
                let n = n.strip_prefix('.')?;
                let suyo = n.strip_suffix(".undaload");
                suyo
            })
            .is_some_and(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        if nuestra {
            let _ = std::fs::remove_file(entrada.path());
        }
    }
}

/// Lleva `origen`, que es el de `huella`, a `carpeta` sin pisar nada. En el mismo disco es de una vez; a
/// otro se copia aparte, se comprueba la copia y solo entonces se quita el original.
pub(super) fn llevar(
    origen: &Path,
    carpeta: &Path,
    huella: &str,
    marcha: Option<&Marcha>,
) -> std::io::Result<PathBuf> {
    match poner(origen, origen, carpeta) {
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {}
        hecho => return hecho,
    }
    let ocupa = origen.metadata()?.len();
    if crate::salud::espacio_libre_bytes(carpeta).is_some_and(|libre| libre < ocupa) {
        return Err(Error::other(
            "no hay sitio suficiente en el disco de destino",
        ));
    }
    let copia = carpeta.join(a_medias(huella));
    let copiada =
        copiar(origen, &copia, huella, marcha).and_then(|()| poner(&copia, origen, carpeta));
    if copiada.is_err() {
        let _ = std::fs::remove_file(&copia);
    }
    let ruta = copiada?;
    std::fs::remove_file(origen)?;
    Ok(ruta)
}

fn copiar(
    origen: &Path,
    copia: &Path,
    huella: &str,
    marcha: Option<&Marcha>,
) -> std::io::Result<()> {
    if let Some(marcha) = marcha {
        marcha.empezar(por_copiar(&origen.metadata()?));
    }
    // Una de otra vez, sin acabar.
    let _ = std::fs::remove_file(copia);
    crate::restos::copiar(origen, copia, marcha)?;
    let archivo = std::fs::File::options().write(true).open(copia)?;
    // aMule reconoce lo suyo también por la fecha.
    archivo.set_modified(origen.metadata()?.modified()?)?;
    archivo.sync_all()?;
    if marcha.is_some_and(|m| !m.rematar()) {
        return Err(Error::other(DEJADO));
    }
    let igual = crate::compartir::hash_ed2k(copia).is_ok_and(|h| h.eq_ignore_ascii_case(huella));
    if igual {
        Ok(())
    } else {
        Err(Error::other("la copia no ha salido igual que el original"))
    }
}

/// Mueve `que` a `carpeta` con el nombre de `como`, o el primero libre, como los pone aMule.
pub(crate) fn poner(que: &Path, como: &Path, carpeta: &Path) -> std::io::Result<PathBuf> {
    let base = como.file_stem().unwrap_or_default().to_string_lossy();
    let extension = como
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let nombres = std::iter::once(format!("{base}{extension}"))
        .chain((0..1000).map(|n| format!("{base}({n}){extension}")));
    for nombre in nombres {
        let ruta = carpeta.join(nombre);
        match mover_si_libre(que, &ruta) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            hecho => return hecho.map(|()| ruta),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Cambia de sitio en un solo paso, sin dejar nada en medio si se corta. Vale para archivos y carpetas.
///
/// # Errors
/// `AlreadyExists` si el sitio está cogido, aunque sea por un enlace.
pub fn mover_si_libre(de: &Path, a: &Path) -> std::io::Result<()> {
    let c = |r: &Path| std::ffi::CString::new(r.as_os_str().as_bytes());
    let (origen, destino) = (c(de)?, c(a)?);
    // SAFETY: las dos son cadenas de C vivas durante la llamada, que no guarda ninguna.
    let fin = unsafe { libc::renamex_np(origen.as_ptr(), destino.as_ptr(), libc::RENAME_EXCL) };
    if fin == 0 {
        return Ok(());
    }
    let error = Error::last_os_error();
    // Hay discos, como los exFAT, que no saben hacerlo de una vez.
    if matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return crate::directa::mover_a_libre(de, a);
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compartir::hash_ed2k;
    use crate::store::Store;

    struct Casa {
        base: PathBuf,
        general: PathBuf,
        suya: PathBuf,
    }

    impl Casa {
        fn nueva(nombre: &str) -> Self {
            let base =
                std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let general = base.join("Undaload");
            std::fs::create_dir_all(&general).expect("carpeta");
            Self {
                suya: general.join(CARPETA_ED2K),
                general,
                base,
            }
        }

        /// La app abierta otra vez, con lo que quedó guardado.
        fn abrir(&self) -> EngineManager {
            let store = Store::abrir(&self.base.join("datos.sqlite")).expect("store");
            EngineManager::nueva(store)
                .con_rqbit_persistente(&self.general, &self.base.join("sesion"))
        }

        fn bajada(&self, nombre: &str, datos: &[u8], ruta: Option<&Path>) -> String {
            let archivo = self.general.join(nombre);
            std::fs::write(&archivo, datos).expect("archivo");
            let id = hash_ed2k(&archivo).expect("huella");
            let ficha = Descarga {
                infohash: id.clone(),
                nombre: nombre.into(),
                motor: EngineKind::Amule,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: Some(datos.len() as u64),
                ruta: ruta.map(|r| r.display().to_string()),
            };
            self.abrir().store().alta(&ficha).expect("alta");
            id
        }

        fn ruta(&self, id: &str) -> PathBuf {
            let d = self.abrir().store().obtener(id).expect("leer");
            d.expect("ficha").ruta.expect("ruta").into()
        }

        fn en(carpeta: &Path) -> Vec<String> {
            let mut nombres: Vec<String> = std::fs::read_dir(carpeta)
                .expect("carpeta")
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            nombres.sort();
            nombres
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn solo_se_mueve_lo_que_consta_que_es_de_ed2k() {
        let c = Casa::nueva("llegada");
        let suya = c.bajada("suya.avi", b"de ed2k", Some(&c.general.join("suya.avi")));
        let sin_ruta = c.bajada("sin ruta.avi", b"tambien", None);
        // Se llama y mide como una de eD2k, pero la persona puso otra cosa en su lugar.
        let cambiada = c.bajada(
            "cambiada.avi",
            b"original",
            Some(&c.general.join("cambiada.avi")),
        );
        std::fs::write(c.general.join("cambiada.avi"), b"personal").expect("cambiar");
        std::fs::write(c.general.join("torrent.mkv"), b"de un torrent").expect("ajeno");
        std::fs::create_dir_all(&c.suya).expect("carpeta");
        std::fs::write(c.suya.join("suya.avi"), b"otra").expect("cogido");

        assert_eq!(c.abrir().recoger_lo_de_ed2k().expect("recoger"), 2);
        assert_eq!(c.ruta(&suya), c.suya.join("suya(0).avi"));
        assert_eq!(c.ruta(&sin_ruta), c.suya.join("sin ruta.avi"));
        assert_eq!(c.ruta(&cambiada), c.general.join("cambiada.avi"));
        assert_eq!(Casa::en(&c.general), ["cambiada.avi", "torrent.mkv"]);
        assert_eq!(
            Casa::en(&c.suya),
            ["sin ruta.avi", "suya(0).avi", "suya.avi"]
        );
        assert_eq!(c.abrir().recoger_lo_de_ed2k().expect("otra vez"), 0);
    }

    /// Al cambiar la carpeta de descargas, lo de eD2k sigue en la única que comparte aMule, con lo que se
    /// sabía de él; lo que aún baja acabará en la nueva, porque aMule ya solo escribe en ella.
    #[tokio::test(flavor = "multi_thread")]
    async fn al_mudar_de_carpeta_lo_de_ed2k_va_a_la_que_comparte_amule() {
        let c = Casa::nueva("llegada-mudar");
        let nueva = c.base.join("Nueva");
        std::fs::create_dir_all(&c.suya).expect("carpeta");
        std::fs::create_dir_all(c.general.join("Cine/eD2k")).expect("carpeta");
        let suya = c.bajada("eD2k/suya.avi", b"en la suya", None);
        let antigua = c.bajada(
            "antigua.avi",
            b"de antes",
            Some(&c.general.join("antigua.avi")),
        );
        let elegida = c.bajada(
            "Cine/eD2k/elegida.avi",
            b"en una elegida",
            Some(&c.general.join("Cine/eD2k/elegida.avi")),
        );
        let m = c.abrir();
        let puesta = c.suya.join("suya.avi");
        m.store().cambiar_ruta(&suya, &puesta).expect("ruta");
        m.dar_por_suyo(&suya, &puesta).expect("suyo");
        // Aún sin comprobar cuál es: solo se sabe dónde estaba.
        m.store()
            .poner_en_duda(&antigua, &c.general.join("antigua.avi"))
            .expect("duda");
        let bajando = Descarga {
            infohash: "b".repeat(32),
            nombre: "bajando.avi".into(),
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Descargando,
            progreso: 10.0,
            tamano: Some(9),
            ruta: Some(c.suya.display().to_string()),
        };
        m.store().alta(&bajando).expect("alta");

        let antes = m.por_mudar(&c.general).expect("lista").len();
        assert_eq!(antes, 3, "lo que baja no se cuenta");
        m.cambiar_carpeta(&nueva).await.expect("cambiar");
        assert_eq!(c.ruta(&bajando.infohash), nueva.join(CARPETA_ED2K));
        assert_eq!(c.ruta(&suya), puesta, "lo que ya había no se toca");
        assert_eq!(m.por_mudar(&c.general).expect("lista").len(), 3);

        let hecho = m
            .mudar(&c.general, &nueva, &Arc::default(), |_, _| {})
            .await
            .expect("mudar");
        assert_eq!(
            (hecho.movidas, &hecho.quedan[..]),
            (3, &[][..]),
            "{hecho:?}"
        );
        for (id, acaba) in [
            (&suya, "eD2k/suya.avi"),
            (&antigua, "eD2k/antigua.avi"),
            (&elegida, "Cine/eD2k/elegida.avi"),
        ] {
            assert_eq!(c.ruta(id), nueva.join(acaba));
            // Consta comprobado: no se vuelve a leer entero ni se queda sin poder verse.
            let (pista, sello) = m.store().pista(id).expect("leer").expect("pista");
            assert!(pista == nueva.join(acaba) && sello.is_some(), "{pista:?}");
        }
        assert!(Casa::en(&c.general).is_empty() && Casa::en(&c.suya).is_empty());
    }

    /// Una copia igual, de un torrent o de la web, no es de aMule aunque tenga su misma huella.
    #[test]
    fn una_copia_igual_que_no_es_suya_ni_se_borra_ni_se_mueve() {
        for (caso, carpeta) in [("suya", "eD2k"), ("elegida", "Películas/eD2k")] {
            let c = Casa::nueva(&format!("llegada-copia-{caso}"));
            let carpeta = c.general.join(carpeta);
            std::fs::create_dir_all(&carpeta).expect("carpeta");
            // Recién terminada: consta la carpeta, y aún no se ha mirado cuál es su archivo.
            let id = c.bajada("obra.avi", b"lo mismo", Some(&carpeta));
            let ajena = c.general.join("obra.avi");
            std::fs::copy(&ajena, carpeta.join("obra.avi")).expect("la de aMule");
            assert_eq!(
                c.abrir().recoger_lo_de_ed2k().expect("recoger"),
                0,
                "{caso}"
            );
            assert!(
                ajena.exists() && carpeta.join("obra.avi").exists(),
                "{caso}"
            );
            assert_eq!(c.ruta(&id), carpeta, "{caso}");
        }
        // La suya está en un disco sin conectar: la igual de la general sigue siendo de otro.
        let c = Casa::nueva("llegada-copia-fuera");
        let fuera = Path::new("/Volumes/UndaloadDiscoInexistente99999/eD2k/obra.avi");
        c.bajada("obra.avi", b"lo mismo", Some(fuera));
        assert_eq!(c.abrir().recoger_lo_de_ed2k().expect("recoger"), 0);
        assert_eq!(Casa::en(&c.general), ["obra.avi"]);
        // De antes y sin ruta, con otra igual ya en la carpeta de eD2k: esa es la suya.
        let c = Casa::nueva("llegada-copia-antes");
        std::fs::create_dir_all(&c.suya).expect("carpeta");
        let id = c.bajada("obra.avi", b"lo mismo", None);
        std::fs::copy(c.general.join("obra.avi"), c.suya.join("obra.avi")).expect("copia");
        c.abrir().recoger_lo_de_ed2k().expect("recoger");
        assert_eq!(c.ruta(&id), c.suya.join("obra.avi"));
        assert_eq!(Casa::en(&c.general), ["obra.avi"]);
    }

    #[test]
    fn lo_que_se_analizo_vale_igual_despues_de_moverlo() {
        let c = Casa::nueva("llegada-analisis");
        let id = c.bajada("a.avi", b"limpia", Some(&c.general.join("a.avi")));
        let veredicto = crate::store::Veredicto {
            infohash: id.clone(),
            archivo: "a.avi".into(),
            resultado: crate::store::VeredictoMalware::Limpio,
            escaner: "clamscan".into(),
        };
        c.abrir()
            .store()
            .alta_veredicto(&veredicto)
            .expect("apuntar");
        c.abrir().recoger_lo_de_ed2k().expect("recoger");
        assert_eq!(c.abrir().store().veredictos(&id).expect("leer").len(), 1);
    }

    /// Lo que deja cada corte posible, y qué hay al reabrir: uno solo, entero y con su ruta.
    fn tras_cada_corte(c: &Casa, suya: &Path) {
        let recoger = || {
            let m = c.abrir();
            let general = m.carpeta_general().expect("general");
            m.recoger_en(&general, suya).expect("recoger");
        };
        type Corte = fn(&Path, &Path, &str);
        let casos: [(&str, Corte); 4] = [
            ("sin empezar", |_, _, _| {}),
            ("movido y sin apuntar", |de, a, _| {
                std::fs::copy(de, a).expect("poner");
                std::fs::remove_file(de).expect("quitar");
            }),
            ("con la copia a medias", |_, a, id| {
                let copia = a.with_file_name(a_medias(id));
                std::fs::write(copia, b"la mit").expect("a medias");
            }),
            ("copiado y sin quitar el original", |de, a, _| {
                std::fs::copy(de, a).expect("copiar");
            }),
        ];
        for (n, (caso, cortar)) in casos.into_iter().enumerate() {
            let nombre = format!("obra {n}.avi");
            let datos = format!("la mitad y el resto de la {n}");
            let origen = c.general.join(&nombre);
            let id = c.bajada(&nombre, datos.as_bytes(), Some(&origen));
            std::fs::create_dir_all(suya).expect("carpeta");
            cortar(&origen, &suya.join(&nombre), &id);
            recoger();
            assert_eq!(c.ruta(&id), suya.join(&nombre), "{caso}");
            assert_eq!(
                std::fs::read(suya.join(&nombre)).expect("leer"),
                datos.as_bytes(),
                "{caso}"
            );
            assert!(!origen.exists(), "{caso}");
        }
        assert_eq!(
            Casa::en(suya).len(),
            4,
            "ni uno de más: {:?}",
            Casa::en(suya)
        );
        assert!(Casa::en(&c.general).is_empty());
    }

    #[test]
    fn un_corte_en_cualquier_paso_no_pierde_ni_repite_nada() {
        let c = Casa::nueva("llegada-corte");
        tras_cada_corte(&c, &c.suya.clone());
    }

    #[test]
    #[ignore = "monta una imagen de disco con hdiutil"]
    fn en_vivo_tampoco_se_pierde_nada_al_pasar_a_otro_disco() {
        let c = Casa::nueva("llegada-disco");
        let disco = crate::manager::pruebas::Disco::montar(&c.base);
        let suya = disco.0.join(CARPETA_ED2K);
        tras_cada_corte(&c, &suya);
        // Si no cabe, se queda donde estaba.
        let relleno = disco.llenar(20_000);
        let grande = c.general.join("grande.avi");
        let id = c.bajada("grande.avi", &vec![7; 200_000], Some(&grande));
        let m = c.abrir();
        assert_eq!(m.recoger_en(&c.general, &suya).expect("recoger"), 0);
        assert!(grande.exists() && c.ruta(&id) == grande);
        assert_eq!(Casa::en(&suya).len(), 4);
        std::fs::remove_file(relleno).expect("vaciar");
        assert_eq!(m.recoger_en(&c.general, &suya).expect("recoger"), 1);
        assert_eq!(c.ruta(&id), suya.join("grande.avi"));
    }

    /// Un sitio cogido no se pisa, aunque lo que lo ocupe sea un enlace que no lleva a ninguna parte.
    #[test]
    fn a_un_sitio_cogido_no_se_mueve_nada() {
        let casa = Casa::nueva("mover-libre");
        let en = |n: &str| casa.general.join(n);
        std::fs::write(en("de"), "nuevo").expect("escribir");
        std::fs::write(en("archivo"), "suyo").expect("escribir");
        std::fs::create_dir(en("vacia")).expect("carpeta");
        std::os::unix::fs::symlink("/no/existe", en("enlace")).expect("enlace");
        for cogido in ["archivo", "vacia", "enlace"] {
            let e = mover_si_libre(&en("de"), &en(cogido)).expect_err(cogido);
            assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists, "{cogido}");
            assert_eq!(std::fs::read(en("de")).expect("sigue"), b"nuevo");
        }
        assert_eq!(std::fs::read(en("archivo")).expect("leer"), b"suyo");
        mover_si_libre(&en("de"), &en("libre")).expect("libre");
        assert!(!en("de").exists() && en("libre").exists());
        let _ = std::fs::remove_dir_all(&casa.base);
    }
}
