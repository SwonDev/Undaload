//! Leer lo que sale de una carpeta: comprobado y sin el lugar. Todo lo que se da pasa por aquí.

use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use crate::catalogo::Pieza;
use crate::lugar::{self, Parche};
use crate::raiz::{Huella, Raiz, leer};

/// Lo que se espera a saber dónde está la carpeta cuando ya no está donde estaba: moverla y decirlo no es a la vez.
pub(crate) const ESPERA: Duration = Duration::from_secs(3);
/// Cada cuánto se mira mientras tanto.
pub(crate) const PASO: Duration = Duration::from_millis(50);

/// Lee piezas de una carpeta, esté donde esté.
#[derive(Debug)]
pub struct Lector {
    sitio: RwLock<Sitio>,
    /// Con qué se reconoce cada pieza donde está ahora, si llegó allí copiada: por su sello y su sitio en la carpeta.
    copias: Mutex<HashMap<(u64, String), Huella>>,
    /// Lo que hay que quitar de las últimas fotos y vídeos que se han pedido, por su sello.
    parches: Mutex<VecDeque<(u64, Arc<Vec<Parche>>)>>,
}

impl Lector {
    #[must_use]
    pub fn nuevo(raiz: Raiz) -> Self {
        Self {
            sitio: RwLock::new(Sitio {
                raiz,
                mudada: false,
            }),
            copias: Mutex::default(),
            parches: Mutex::default(),
        }
    }

    /// La carpeta es la misma y está en otro sitio. Quien está leyendo sigue por donde iba.
    pub fn mudar(&self, raiz: Raiz) {
        let mut sitio = self.sitio.write().unwrap_or_else(PoisonError::into_inner);
        if sitio.raiz != raiz {
            *sitio = Sitio { raiz, mudada: true };
            // Lo que se copió puede haberse vuelto a copiar.
            self.copias
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
        }
    }

    fn sitio(&self) -> Sitio {
        self.sitio
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// `largo` bytes desde `desde`, como salen. Si la carpeta entera no está donde estaba, espera un momento a que se diga
    /// dónde está; si lo que falta es el archivo, no. Bloquea.
    ///
    /// # Errors
    /// Si ya no es el archivo que se miró, no se puede leer o no se le puede quitar el lugar.
    pub fn leer(&self, pieza: &Pieza, desde: u64, largo: usize) -> io::Result<Vec<u8>> {
        let hasta = Instant::now() + ESPERA;
        loop {
            // Donde se ha buscado, que ya puede no ser donde está.
            let raiz = self.sitio().raiz;
            match self.leer_ya(pieza, desde, largo) {
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound
                        && !raiz.esta()
                        && Instant::now() < hasta =>
                {
                    std::thread::sleep(PASO);
                }
                fin => return fin,
            }
        }
    }

    /// Está la carpeta, aunque le falte algo.
    pub(crate) fn esta(&self) -> bool {
        self.sitio().raiz.esta()
    }

    /// Como [`Self::leer`], sin esperar. Si lo que pasa es que no está, el error es [`io::ErrorKind::NotFound`].
    pub(crate) fn leer_ya(&self, pieza: &Pieza, desde: u64, largo: usize) -> io::Result<Vec<u8>> {
        let sitio = self.sitio();
        let archivo = sitio.raiz.abrir(&pieza.real)?;
        let igual = || -> io::Result<()> {
            if self.es_la_que_era(&sitio, pieza, &archivo)? {
                Ok(())
            } else {
                Err(otro_archivo())
            }
        };
        igual()?;
        let parches = if pieza.sin_lugar {
            self.parches_de(pieza, &archivo)?
        } else {
            Arc::default()
        };
        let mut datos = leer(&archivo, desde, largo)?;
        // Otra vez: puede haberse escrito mientras se leía.
        igual()?;
        lugar::aplicar(&parches, desde, &mut datos);
        Ok(datos)
    }

    /// Pone en `destino` un clon de APFS de la pieza, como sale. No ocupa: lo que cambia son unos bytes.
    ///
    /// # Errors
    /// Como [`Self::leer`], o si `destino` está en otro disco o en uno que no sabe clonar.
    pub fn clonar(&self, pieza: &Pieza, destino: &Path) -> io::Result<()> {
        let sitio = self.sitio();
        let archivo = sitio.raiz.abrir(&pieza.real)?;
        let igual = || self.es_la_que_era(&sitio, pieza, &archivo);
        if !igual()? {
            return Err(otro_archivo());
        }
        let parches = if pieza.sin_lugar {
            self.parches_de(pieza, &archivo)?
        } else {
            Arc::default()
        };
        let ruta = CString::new(destino.as_os_str().as_bytes()).map_err(io::Error::other)?;
        // SAFETY: el descriptor está abierto y la ruta acaba en nulo; los dos viven durante la llamada.
        let fin =
            unsafe { libc::fclonefileat(archivo.as_raw_fd(), libc::AT_FDCWD, ruta.as_ptr(), 0) };
        if fin != 0 {
            return Err(io::Error::last_os_error());
        }
        // Otra vez: puede haberse escrito antes de clonarlo.
        if !igual()? {
            std::fs::remove_file(destino)?;
            return Err(otro_archivo());
        }
        if !parches.is_empty() {
            let puestos = File::options().write(true).open(destino).and_then(|clon| {
                parches
                    .iter()
                    .try_for_each(|p| clon.write_all_at(&p.bytes, p.desde))
            });
            if let Err(e) = puestos {
                // Un clon que aún dice el lugar no se queda.
                std::fs::remove_file(destino)?;
                return Err(e);
            }
        }
        Ok(())
    }

    /// ¿Sigue siendo el que se miró? De lo que se llevó a otro disco lo es su copia, y desde que se reconoce, solo ella.
    fn es_la_que_era(&self, sitio: &Sitio, pieza: &Pieza, archivo: &File) -> io::Result<bool> {
        let huella = Huella::de(archivo)?;
        if huella.es_igual(&pieza.huella) {
            return Ok(true);
        }
        if !sitio.mudada {
            return Ok(false);
        }
        let mut copias = self.copias.lock().unwrap_or_else(PoisonError::into_inner);
        let cual = (pieza.sello, pieza.real.clone());
        if let Some(suya) = copias.get(&cual) {
            return Ok(huella.es_igual(suya));
        }
        let es = huella.es_copia_de(&pieza.huella);
        if es {
            copias.insert(cual, huella);
        }
        Ok(es)
    }

    fn parches_de(&self, pieza: &Pieza, archivo: &File) -> io::Result<Arc<Vec<Parche>>> {
        const RECORDADOS: usize = 64;
        let guardados = || self.parches.lock().unwrap_or_else(PoisonError::into_inner);
        let sabido = guardados()
            .iter()
            .find(|(s, _)| *s == pieza.sello)
            .map(|(_, p)| Arc::clone(p));
        if let Some(sabido) = sabido {
            return Ok(sabido);
        }
        let suyos = Arc::new(lugar::parches(archivo, &pieza.real, pieza.huella.tamano)?);
        let mut parches = guardados();
        parches.truncate(RECORDADOS - 1);
        parches.push_front((pieza.sello, Arc::clone(&suyos)));
        Ok(suyos)
    }
}

#[derive(Clone, Debug)]
struct Sitio {
    raiz: Raiz,
    /// No es donde estaba cuando se empezó a dar.
    mudada: bool,
}

/// Está, pero ya no es el que se miró: esperar no lo arregla.
fn otro_archivo() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogo::{Catalogo, Memoria, Opciones, mirar};
    use crate::pruebas::Taller;

    /// Quien lo pide es cualquiera de Internet: por algo que se ha borrado no se ocupa un hilo.
    #[test]
    fn por_un_archivo_borrado_no_se_espera_y_por_la_carpeta_si() {
        let t = Taller::nuevo("falta");
        t.poner("c/a.txt", b"hola");
        t.poner("c/b.txt", b"adios");
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).unwrap();
        let mut c = Catalogo::nuevo([0; 16]);
        c.poner(&mirada, &Opciones::default(), None);
        let piezas: Vec<_> = c.piezas().values().cloned().collect();
        let lector = Lector::nuevo(raiz);
        std::fs::remove_file(t.ruta("c/b.txt")).unwrap();
        let desde = Instant::now();
        assert!(lector.leer(&piezas[1], 0, 5).is_err());
        assert!(desde.elapsed() < Duration::from_secs(1), "en el acto");

        std::fs::rename(t.ruta("c"), t.ruta("alli")).unwrap();
        std::thread::scope(|s| {
            let leyendo = s.spawn(|| lector.leer(&piezas[0], 0, 4));
            std::thread::sleep(Duration::from_millis(300));
            lector.mudar(Raiz::nueva(&t.ruta("alli")).unwrap());
            assert_eq!(leyendo.join().unwrap().unwrap(), b"hola");
        });
    }

    #[test]
    fn el_clon_sale_sin_el_lugar_y_el_original_no_cambia() {
        let t = Taller::nuevo("clon");
        t.poner("c/playa.jpg", &crate::lugar::ejemplos::jpeg());
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        let mirada = mirar(&raiz, &mut Memoria::default(), &|| true).unwrap();
        let mut c = Catalogo::nuevo([0; 16]);
        let opciones = Opciones {
            sin_lugar: true,
            ..Opciones::default()
        };
        c.poner(&mirada, &opciones, None);
        let (lector, pieza) = (Lector::nuevo(raiz), c.piezas().values().next().unwrap());
        lector.clonar(pieza, &t.ruta("clon.jpg")).unwrap();
        let clon = std::fs::read(t.ruta("clon.jpg")).unwrap();
        assert_eq!(clon, lector.leer(pieza, 0, clon.len()).unwrap());
        let original = std::fs::read(t.ruta("c/playa.jpg")).unwrap();
        assert_eq!(original, crate::lugar::ejemplos::jpeg());
        assert_ne!(clon, original);
        assert!(
            lector.clonar(pieza, &t.ruta("clon.jpg")).is_err(),
            "no pisa nada"
        );
    }
}
