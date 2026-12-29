use super::*;
use crate::credenciales::sin_credenciales;

/// Identificador estable `"directa:<16 hex de sha256(url)>"`. Sin su contraseña: el identificador se guarda, y es la
/// misma descarga aunque se cambie.
#[must_use]
pub fn id_para_url(url: &str) -> String {
    let url = url.trim();
    let url = super::mega::direccion_publica(url).unwrap_or_else(|| url.to_owned());
    let hash = sha256_bytes(sin_credenciales(&url).as_bytes());
    format!("directa:{}", &hash[..LEN_HASH_ID])
}

/// Identificador de una descarga con la huella que publica su autor.
#[must_use]
pub fn id_con_huella(url: &str, sha256: Option<&str>) -> String {
    match sha256 {
        Some(huella) => {
            let huella = huella.trim().to_ascii_lowercase();
            id_para_url(&format!("{huella}\n{}", url.trim()))
        }
        None => id_para_url(url),
    }
}

/// La lista en un momento dado, con su turno.
pub(super) struct Instantanea {
    turno: u64,
    datos: Vec<u8>,
}

/// Con el estado cogido, que es lo que da valor al turno.
pub(super) fn serializar_estado(estado: &EstadoCompartido) -> Instantanea {
    static SIGUIENTE: AtomicU64 = AtomicU64::new(1);
    Instantanea {
        turno: SIGUIENTE.fetch_add(1, Ordering::Relaxed),
        datos: crate::guardado::escribir_lista(
            estado.entradas.iter().map(EntradaDirecta::a_json),
            &estado.ajenas,
        ),
    }
}

impl Directas {
    /// Guarda la lista. Se escribe sin el estado cogido, así que una de antes puede llegar después:
    /// esa no pisa a la nueva, que ya lleva lo que traía.
    ///
    /// # Errors
    /// Si no se puede escribir. Queda pendiente para la siguiente vuelta.
    pub(super) fn guardar(&self, instantanea: &Instantanea) -> crate::Result<()> {
        self.guardar_con(instantanea, Disco::Consta)
    }

    /// Como [`Self::guardar`], para lo que viene de muchas en muchas, como un alta o una que se quita: queda escrita
    /// ya, y el disco se vacía enseguida una vez para todas. Quien pega doscientos enlaces esperaba más a apuntarlos
    /// que a bajarlos.
    pub(super) fn guardar_en_orden(&self, instantanea: &Instantanea) -> crate::Result<()> {
        if tokio::runtime::Handle::try_current().is_err() {
            // Fuera del motor asíncrono no hay a quién dejarle lo de después.
            return self.guardar(instantanea);
        }
        self.guardar_con(instantanea, Disco::EnOrden)?;
        self.inner.sin_vaciar.store(true, Ordering::Release);
        self.apuntar_pronto();
        Ok(())
    }

    fn guardar_con(&self, instantanea: &Instantanea, disco: Disco) -> crate::Result<()> {
        let mut ultima = bloquear(&self.inner.ultima_guardada);
        if instantanea.turno <= *ultima {
            return Ok(());
        }
        let escrita = con_anterior(&self.inner.ruta_estado, &instantanea.datos, disco);
        self.inner
            .pendiente
            .store(escrita.is_err(), Ordering::Relaxed);
        escrita.map_err(|e| lista_sin_guardar(&e))?;
        *ultima = instantanea.turno;
        Ok(())
    }

    /// Guarda lo que cambia solo. No hay nadie esperando la respuesta: si falla, se repite en la
    /// siguiente vuelta.
    pub(super) fn apuntar(&self, instantanea: &Instantanea) {
        let _ = self.guardar(instantanea);
    }

    /// Como [`Self::apuntar`], sin esperar. Con muchas pequeñas a la vez la lista cambia decenas de
    /// veces por segundo, y escribirla cada vez las paraba a todas: lo que cambie hasta que le toque
    /// va en la misma escritura.
    pub(super) fn apuntar_pronto(&self) {
        if self.inner.por_apuntar.swap(true, Ordering::AcqRel) {
            return;
        }
        let yo = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(APUNTAR_JUNTO).await;
            yo.inner.por_apuntar.store(false, Ordering::Release);
            let _ = tokio::task::spawn_blocking(move || yo.apuntar_lo_de_ahora()).await;
        });
    }

    fn apuntar_lo_de_ahora(&self) {
        let vaciar = self.inner.sin_vaciar.swap(false, Ordering::AcqRel);
        let lista = serializar_estado(&bloquear(&self.inner.estado));
        self.apuntar(&lista);
        // Si no ha cambiado nada desde el alta, no se ha vuelto a escribir.
        if vaciar && let Ok(archivo) = std::fs::File::open(&self.inner.ruta_estado) {
            let _ = archivo.sync_all();
        }
    }
}

/// Deja `archivo` en el disco antes de darlo por bajado. Si está en el mismo que la lista basta con
/// entregárselo: al guardar la lista, que va después, el disco vacía todo lo que tenga pendiente, y así
/// no se le hace vaciar dos veces por archivo.
pub(super) fn asentar(archivo: &std::fs::File, lista: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::fs::MetadataExt as _;
    let en_el_de_la_lista = lista
        .parent()
        .and_then(|carpeta| std::fs::metadata(carpeta).ok())
        .is_some_and(|m| archivo.metadata().is_ok_and(|a| a.dev() == m.dev()));
    if !en_el_de_la_lista {
        return archivo.sync_all();
    }
    // SAFETY: `archivo` está abierto mientras dura la llamada.
    if unsafe { libc::fsync(archivo.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

type Fallo = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn lista_sin_guardar(causa: &Fallo) -> Fallo {
    format!(
        "no se ha podido guardar la lista de descargas: {}",
        crate::fallos::causa(causa)
    )
    .into()
}

/// Lo que se dice al quitar una descarga cuando la lista sin ella no se puede guardar.
pub(crate) fn sigue_en_la_lista(fallo: Fallo, movidas: &[PathBuf]) -> Fallo {
    if movidas.is_empty() {
        return fallo;
    }
    format!(
        "Los archivos ya están en la Papelera, pero la descarga sigue en la lista porque {fallo}. \
         Vuelve a quitarla"
    )
    .into()
}

/// Lo que se espera antes de volver a intentar algo, según las veces que se ha intentado. A un servidor que falla o pide
/// calma se le deja cada vez más rato: insistirle cada medio minuto lo empeora.
pub(crate) fn espera_reintento(causa: Option<CausaFallo>, intento: u32) -> Duration {
    let van = intento.saturating_sub(1);
    if causa == Some(CausaFallo::Servidor) {
        return (Duration::from_secs(5) * (1 << van.min(6))).min(BACKOFF_SERVIDOR_MAX);
    }
    (Duration::from_secs(2) * (1 << van.min(4))).min(BACKOFF_ESPERA_MAX)
}

/// ¿Ha pasado ya lo que lo paró? Si no se sabe cuánto falta por bajar, con el disco lleno se espera a que quede el sitio
/// que se deja siempre.
pub(crate) fn condicion_recuperada(
    causa: CausaFallo,
    carpeta: &Path,
    tamano: Option<u64>,
    descargado: u64,
) -> bool {
    match causa {
        CausaFallo::VolumenDesconectado => {
            volumen_ausente(carpeta).is_none() && carpeta_escribible(carpeta).is_ok()
        }
        CausaFallo::CarpetaSoloLectura | CausaFallo::CarpetaAusente => {
            carpeta_escribible(carpeta).is_ok()
        }
        CausaFallo::DiscoLleno => {
            if volumen_ausente(carpeta).is_some() {
                return false;
            }
            let minimo = tamano
                .map(|t| t.saturating_sub(descargado))
                .filter(|&n| n > 0)
                .unwrap_or(ESPACIO_MINIMO_BYTES)
                .min(ESPACIO_MINIMO_BYTES);
            espacio_libre_bytes(carpeta).is_some_and(|libre| libre >= minimo)
        }
        CausaFallo::RedCaida | CausaFallo::Servidor => true,
        _ => false,
    }
}

pub(super) fn huella(ruta: &Path, publicada: &str) -> crate::Result<String> {
    crate::hash::huella_archivo(ruta, publicada)
}

pub(crate) fn bloquear<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}
