//! El único sitio por el que se abre un comprimido, para analizarlo, para ver lo que trae y para sacarlo. Así
//! lo que se mira y lo que sale es lo mismo: si cada uno lo abriera a su manera, un archivo preparado podría
//! enseñarle una cosa al análisis y otra a la persona.
//!
//! Lo leen programas encerrados: `tar` de macOS, 7-Zip y, para lo que ninguno entiende, el taller. Cuál, lo
//! dice lo que hay dentro y no el nombre.

use std::fs::{self, File};
use std::io::{Read as _, Write};
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use undaload_sistema::caja::{Caja, Permisos};
use undaload_taller::{Envoltura, Lanzador, Limites, Taller};

use crate::claves::{self, Clave};
use crate::contenido::Entrada;
use crate::escaneo_local::{
    CarpetaTemporal, EstadoExtraccion, LimitesExtraccion, NOTA_CLAVE, TEMPORAL_MIEMBROS,
    leer_listado, leer_listado_con, no_lo_arregla_otro, vigilar,
};
use crate::nombre_de;
use crate::presupuesto::Reserva;
use crate::trozos::{self, Conjunto};

type Fin<T> = std::result::Result<T, String>;

/// Lo que se dice cuando la persona para algo.
pub(crate) const PARADO: &str = "se ha dejado a medias";
/// Va delante de los trozos que faltan.
pub(crate) const FALTAN: &str = "Falta";
/// Lo que se lee para saber qué es.
const PRINCIPIO: usize = 512;
/// Lo más que se guarda de lo que se queja un programa. El resto se lee y se tira: si no, se pararía.
const QUEJAS: usize = 1 << 20;
/// Comprobar una contraseña es descomprimir lo más pequeño que lleve.
const PLAZO_CLAVE: Duration = Duration::from_secs(60);

/// El 7-Zip que se usa al ver lo que trae algo y al sacarlo.
static SIETE_ZIP: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Desde ahora se abre con este 7-Zip.
pub fn usar_7zz(programa: Option<PathBuf>) {
    *SIETE_ZIP.write().unwrap_or_else(PoisonError::into_inner) = programa;
}

/// El que hay puesto.
#[must_use]
pub fn siete_zip() -> Option<PathBuf> {
    SIETE_ZIP
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Cómo va algo que tarda, y cómo se le pide que espere o que lo deje. La comparten quien lo hace y quien lo
/// enseña.
#[derive(Debug, Default)]
pub struct Marcha {
    hecho: AtomicU64,
    total: AtomicU64,
    en_pausa: AtomicBool,
    parada: AtomicBool,
    rematando: AtomicBool,
}

impl Marcha {
    /// Cuánto va, de cero a uno. Nada si aún no se sabe cuánto es.
    #[must_use]
    pub fn parte(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| {
            let hecho = self.hecho.load(Ordering::Relaxed);
            (hecho as f64 / total as f64).min(1.0) as f32
        })
    }

    /// Que espere, o que siga.
    pub fn pausar(&self, si: bool) {
        self.en_pausa.store(si, Ordering::Relaxed);
    }

    #[must_use]
    pub fn en_pausa(&self) -> bool {
        self.en_pausa.load(Ordering::Relaxed)
    }

    /// Que lo deje: no queda nada de lo hecho.
    pub fn parar(&self) {
        self.parada.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn parada(&self) -> bool {
        self.parada.load(Ordering::Relaxed)
    }

    /// ¿Se puede dejar ahora y que todo quede como estaba?
    #[must_use]
    pub fn se_puede_dejar(&self) -> bool {
        self.total.load(Ordering::Relaxed) > 0 && !self.rematando() && !self.parada()
    }

    /// ¿Está ya todo hecho y solo falta comprobarlo?
    #[must_use]
    pub fn rematando(&self) -> bool {
        self.rematando.load(Ordering::Relaxed)
    }

    /// Desde aquí ya no se puede dejar. Dice que no si se había pedido antes.
    pub(crate) fn rematar(&self) -> bool {
        self.rematando.store(true, Ordering::Relaxed);
        !self.parada()
    }

    /// Empieza a contar otra cosa desde cero.
    pub(crate) fn empezar(&self, bytes: u64) {
        self.hecho.store(0, Ordering::Relaxed);
        self.total.store(bytes, Ordering::Relaxed);
        self.rematando.store(false, Ordering::Relaxed);
    }

    /// Con eso puesto, sin nada detrás: para las escenas.
    pub fn de_muestra(&self, hecho: u64, total: u64) {
        self.total.store(total, Ordering::Relaxed);
        self.hecho.store(hecho, Ordering::Relaxed);
    }

    /// Falta hacer `bytes` más de lo que ya se contaba.
    pub(crate) fn esperar(&self, bytes: u64) {
        self.total.fetch_add(bytes, Ordering::Relaxed);
    }

    pub(crate) fn hecho(&self) -> u64 {
        self.hecho.load(Ordering::Relaxed)
    }

    pub(crate) fn va_por(&self, bytes: u64) {
        self.hecho.store(bytes, Ordering::Relaxed);
    }
}

/// Lo que es algo por dentro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Formato {
    Zip,
    Rar,
    SieteZ,
    Tar,
    Cab,
    Arj,
    Lzh,
    Cpio,
    Xar,
    Deb,
    Rpm,
    Wim,
    /// Una imagen de un disco.
    Imagen,
    /// Un solo archivo comprimido, que puede ser un `.tar`.
    Suelto(Capa),
}

/// Con qué está comprimido un archivo suelto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Capa {
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    Lzma,
    Compress,
    /// Las que solo sabe quitar el taller.
    Taller(Envoltura),
}

impl Formato {
    /// Por lo que hay dentro. Brotli y LZMA no llevan ninguna marca: de esos se cree al nombre.
    pub(crate) fn de(archivo: &Path) -> Option<Self> {
        let mut c = [0; PRINCIPIO];
        let leidos = crate::dentro::abrir_suelto(archivo)
            .ok()?
            .read_at(&mut c, 0)
            .ok()?;
        let extension = archivo
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        Self::de_principio(&c[..leidos], extension.as_deref().unwrap_or_default())
    }

    fn de_principio(c: &[u8], extension: &str) -> Option<Self> {
        let empieza = |marca: &[u8]| c.starts_with(marca);
        let en = |donde: usize, que: &[u8]| c.get(donde..).is_some_and(|r| r.starts_with(que));
        Some(
            if empieza(b"PK\x03\x04") || empieza(b"PK\x05\x06") || empieza(b"PK\x07\x08") {
                Self::Zip
            } else if empieza(b"Rar!\x1a\x07") {
                Self::Rar
            } else if empieza(b"7z\xbc\xaf\x27\x1c") {
                Self::SieteZ
            } else if empieza(b"MSCF\0\0\0\0") {
                Self::Cab
            } else if empieza(b"\x60\xea") {
                Self::Arj
            } else if en(2, b"-lh") || en(2, b"-lz") {
                Self::Lzh
            } else if empieza(b"xar!") {
                Self::Xar
            } else if empieza(b"!<arch>\n") {
                Self::Deb
            } else if empieza(b"\xed\xab\xee\xdb") {
                Self::Rpm
            } else if empieza(b"MSWIM\0\0\0") {
                Self::Wim
            } else if empieza(b"070701") || empieza(b"070702") || empieza(b"070707") {
                Self::Cpio
            } else if en(257, b"ustar") {
                Self::Tar
            } else if empieza(b"\x1f\x8b") {
                Self::Suelto(Capa::Gzip)
            } else if empieza(b"BZh") {
                Self::Suelto(Capa::Bzip2)
            } else if empieza(b"\xfd7zXZ\0") {
                Self::Suelto(Capa::Xz)
            } else if empieza(b"\x28\xb5\x2f\xfd") {
                Self::Suelto(Capa::Zstd)
            } else if empieza(b"\x1f\x9d") {
                Self::Suelto(Capa::Compress)
            } else if empieza(b"\x04\x22\x4d\x18") {
                Self::Suelto(Capa::Taller(Envoltura::Lz4))
            } else if empieza(b"LZIP") {
                Self::Suelto(Capa::Taller(Envoltura::Lzip))
            } else {
                match extension {
                    "br" | "tbr" => Self::Suelto(Capa::Taller(Envoltura::Brotli)),
                    "lzma" | "tlz" => Self::Suelto(Capa::Lzma),
                    "iso" | "dmg" | "img" => Self::Imagen,
                    // Los TAR de antes no llevan marca.
                    "tar" => Self::Tar,
                    _ => return None,
                }
            },
        )
    }
}

/// Lo que ha salido.
#[derive(Debug)]
pub(crate) struct Sacado {
    /// El sitio que ocupa. Al soltarlo deja de contar.
    pub sitio: Reserva,
    /// Lo que ha salido roto o no ha salido, con su ruta dentro.
    pub danados: Vec<String>,
}

/// Cómo se quiere que salga.
#[derive(Clone, Copy, Debug, Default)]
pub struct Como<'a> {
    /// Lo que se pueda, aunque esté dañado.
    pub lo_que_se_pueda: bool,
    /// Para ver cómo va, hacerlo esperar o pararlo.
    pub marcha: Option<&'a Marcha>,
}

/// Con qué se abre algo.
#[derive(Clone, Debug)]
enum Lector {
    /// `tar` de macOS, con los nombres escritos en otra codificación.
    Tar(Option<&'static str>),
    SieteZip(Option<Clave>),
}

/// Un comprimido a punto de abrirse, entero o partido.
pub(crate) struct Abridor<'a> {
    /// El archivo, o el primero de los trozos.
    archivo: PathBuf,
    partido: Option<Conjunto>,
    formato: Option<Formato>,
    siete_zip: Option<&'a Path>,
    /// Enlaces a los trozos con el nombre que se espera de cada uno, si no lo llevan.
    enlaces: Option<CarpetaTemporal>,
}

impl<'a> Abridor<'a> {
    /// # Errors
    /// Si es un enlace, no se puede leer o le faltan trozos.
    pub(crate) fn nuevo(archivo: &Path, siete_zip: Option<&'a Path>) -> Fin<Self> {
        let partido = trozos::de(archivo);
        if let Some(falta) = partido.as_ref().and_then(Conjunto::falta) {
            return Err(falta);
        }
        let archivo = partido
            .as_ref()
            .map_or_else(|| archivo.to_owned(), |c| c.principal.clone());
        let trozos: &[PathBuf] = partido.as_ref().map_or(&[], |c| &c.trozos);
        if trozos.iter().chain([&archivo]).any(|r| en_la_nube(r)) {
            return Err(EN_LA_NUBE.into());
        }
        crate::dentro::abrir_suelto(&archivo).map_err(|e| crate::fallos::causa(&e))?;
        let enlaces = match partido.as_ref().and_then(Conjunto::mal_llamados) {
            Some(suyos) => Some(enlazar(&suyos).map_err(|e| crate::fallos::causa(&e))?),
            None => None,
        };
        Ok(Self {
            enlaces,
            formato: Formato::de(&archivo),
            partido,
            archivo,
            siete_zip,
        })
    }

    /// Los que saben abrirlo, por orden. Lo que falla con uno se intenta con el siguiente.
    fn lectores(&self) -> Vec<Lector> {
        let siete = self.siete_zip.map(|_| Lector::SieteZip(None));
        let tar = Lector::Tar(None);
        // Partido no llega entero a `tar`, que lee uno solo.
        if self.partido.is_some() {
            return siete.into_iter().collect();
        }
        match self.formato {
            // Los que `tar` lee a medias o no lee: antes, el que los conoce.
            Some(
                Formato::Rar
                | Formato::SieteZ
                | Formato::Cab
                | Formato::Arj
                | Formato::Lzh
                | Formato::Wim
                | Formato::Imagen
                | Formato::Deb,
            ) => siete.into_iter().chain([tar]).collect(),
            _ => std::iter::once(tar).chain(siete).collect(),
        }
    }

    /// Hace `que` con el primero que pueda. Si ninguno puede, vale lo que diga el que más sepa.
    fn con_quien_pueda<T>(&self, mut que: impl FnMut(&Lector) -> Fin<T>) -> Fin<T> {
        let mut dicho: Option<String> = None;
        for lector in self.lectores() {
            let lector = match lector {
                Lector::SieteZip(_) => match self.clave() {
                    Ok(clave) => Lector::SieteZip(clave),
                    Err(e) if e == NOTA_CLAVE || no_lo_arregla_otro(&e) => return Err(e),
                    Err(e) => {
                        dicho.get_or_insert(e);
                        continue;
                    }
                },
                Lector::Tar(_) if self.formato == Some(Formato::Zip) => {
                    match self.letras() {
                        Letras::Las(cuales) => Lector::Tar(cuales),
                        // Uno pisaría al otro. 7-Zip le cambia el nombre al segundo.
                        Letras::DosIguales if self.siete_zip.is_some() => continue,
                        Letras::DosIguales => Lector::Tar(None),
                    }
                }
                otro => otro,
            };
            match que(&lector) {
                Ok(fin) => return Ok(fin),
                Err(e) if e == PARADO || no_lo_arregla_otro(&e) => return Err(e),
                Err(e) => {
                    dicho.get_or_insert(e);
                }
            }
        }
        Err(dicho.unwrap_or_else(|| SIN_7ZZ.to_owned()))
    }

    /// Lo que trae, en su orden, sin sacar nada. Los enlaces y lo que no es un archivo no cuentan.
    pub(crate) fn listar(&self, limites: LimitesExtraccion) -> Fin<Vec<Entrada>> {
        if let Some(Formato::Suelto(capa)) = self.formato {
            return self.con_suelto(capa, limites, None, |dentro| match dentro {
                Dentro::Paquete(suyo) => suyo.listar(limites),
                Dentro::Uno(ruta) => Ok(vec![Entrada {
                    nombre: nombre_de(ruta),
                    tamano: fs::metadata(ruta).map_or(0, |m| m.len()),
                    carpeta: false,
                }]),
            });
        }
        let estado = EstadoExtraccion::nuevo(&crate::presupuesto::DE_LA_APP);
        let hay = self.con_quien_pueda(|l| {
            self.indice(l, limites, &estado, Instant::now())
                .map(|i| i.0)
        })?;
        self.con_envoltorio(&hay, limites, |suyo| suyo.listar(limites))
            .unwrap_or(Ok(hay))
    }

    /// Hace `que` con el paquete que lleva dentro un `.deb`, que es donde van sus archivos. Nada si no es uno.
    fn con_envoltorio<T>(
        &self,
        hay: &[Entrada],
        limites: LimitesExtraccion,
        que: impl FnOnce(&Abridor<'_>) -> Fin<T>,
    ) -> Option<Fin<T>> {
        let datos = hay
            .iter()
            .find(|e| self.formato == Some(Formato::Deb) && e.nombre.starts_with("data.tar"))?;
        let abrir = || {
            let aparte =
                CarpetaTemporal::crear(TEMPORAL_MIEMBROS).map_err(|e| crate::fallos::causa(&e))?;
            let ruta = aparte.ruta().join("datos.tar");
            let mut destino = File::create(&ruta).map_err(|e| crate::fallos::causa(&e))?;
            let limites = LimitesExtraccion {
                max_bytes: datos.tamano,
                ..limites
            };
            let _sitio = crate::presupuesto::DE_LA_APP.reservar(
                aparte.ruta(),
                datos.tamano,
                limites.margen(datos.tamano),
            )?;
            self.de_fuera(&datos.nombre, &mut destino, limites)?;
            que(&Self::nuevo(&ruta, self.siete_zip)?)
        };
        Some(abrir())
    }

    /// El índice y los bytes que suman, contando con lo que ya hay en `estado`.
    fn indice(
        &self,
        lector: &Lector,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
    ) -> Fin<(Vec<Entrada>, u64)> {
        let hay = std::sync::Arc::new(Mutex::new(Vec::new()));
        let suyo = std::sync::Arc::clone(&hay);
        let poner = move |e: Entrada| {
            suyo.lock().unwrap_or_else(PoisonError::into_inner).push(e);
        };
        let bytes = match lector {
            Lector::Tar(letras) => {
                let mut orden = self.tar(None, *letras)?;
                orden.args(["-t", "-v", "--numeric-owner"]);
                let hijo = lanzar(&mut orden)?;
                leer_listado(hijo, limites, estado, inicio, move |linea| {
                    if let Some(e) = Entrada::de_tar(linea) {
                        poner(e);
                    }
                })?
            }
            Lector::SieteZip(clave) => {
                let mut orden = self.siete("l", None, clave.as_ref())?;
                orden.args(["-slt", "-ba", "--"]).arg(self.real()?);
                let hijo = con_clave(&mut orden, clave.as_ref(), Stdio::piped())?;
                let mut fichas = Fichas::default();
                leer_listado_con(hijo, limites, estado, inicio, move |linea| {
                    let (acabada, cuenta) = fichas.linea(linea);
                    if let Some(e) = acabada {
                        poner(e);
                    }
                    cuenta
                })?
            }
        };
        let hay = std::mem::take(&mut *hay.lock().unwrap_or_else(PoisonError::into_inner));
        Ok((hay, bytes))
    }

    /// Saca todo a `destino`, que está vacío, si cabe en los límites y en el disco.
    pub(crate) fn sacar(
        &self,
        destino: &Path,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
        como: Como<'_>,
    ) -> Fin<Sacado> {
        if let Some(Formato::Suelto(capa)) = self.formato {
            return self.con_suelto(capa, limites, como.marcha, |dentro| match dentro {
                Dentro::Paquete(suyo) => suyo.sacar(destino, limites, estado, inicio, como),
                Dentro::Uno(ruta) => {
                    let bytes = fs::metadata(ruta).map_or(0, |m| m.len());
                    let sitio =
                        estado
                            .presupuesto
                            .reservar(destino, bytes, limites.margen(bytes))?;
                    let puesto = destino.join(nombre_de(ruta));
                    // Puede ser otro disco: ahí no se puede mover.
                    fs::rename(ruta, &puesto)
                        .or_else(|_| fs::copy(ruta, &puesto).map(drop))
                        .map_err(|e| crate::fallos::causa(&e))?;
                    sitio.escrita();
                    Ok(Sacado {
                        sitio,
                        danados: Vec::new(),
                    })
                }
            });
        }
        let mut sacado = self.con_quien_pueda(|lector| {
            vaciar(destino)?;
            self.sacar_con(lector, destino, limites, estado, inicio, como)
        })?;
        self.quitar_envoltorio(destino, limites, estado, inicio, como, &mut sacado)?;
        Ok(sacado)
    }

    fn sacar_con(
        &self,
        lector: &Lector,
        destino: &Path,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
        como: Como<'_>,
    ) -> Fin<Sacado> {
        let bytes = match self.indice(lector, limites, estado, inicio) {
            Ok((hay, bytes)) => {
                let mayor = hay.iter().map(|e| e.tamano).max().unwrap_or(0);
                if !crate::salud::admite(destino, mayor) {
                    return Err(NO_CABE_EN_FAT.into());
                }
                bytes
            }
            // Sin el final no hay índice; se saca hasta donde llegue y los límites se miran igual.
            Err(e) if como.lo_que_se_pueda && !no_lo_arregla_otro(&e) => 0,
            Err(e) => return Err(e),
        };
        let sitio = estado
            .presupuesto
            .reservar(destino, bytes, limites.margen(bytes))?;
        if let Some(marcha) = como.marcha {
            marcha.esperar(bytes);
        }
        let mut orden = match lector {
            Lector::Tar(letras) => {
                let mut orden = self.tar(Some(destino), *letras)?;
                orden
                    .args(["-x", "--no-same-owner", "--no-same-permissions"])
                    .current_dir(destino);
                orden
            }
            Lector::SieteZip(clave) => {
                let mut orden = self.siete("x", Some(destino), clave.as_ref())?;
                let mut en = std::ffi::OsString::from("-o");
                en.push(
                    destino
                        .canonicalize()
                        .map_err(|e| crate::fallos::causa(&e))?,
                );
                // A dos que se llamen igual les cambia el nombre en vez de pisar uno.
                orden.args(["-aou"]).arg(en).arg("--").arg(self.real()?);
                orden
            }
        };
        let clave = match lector {
            Lector::SieteZip(clave) => clave.as_ref(),
            Lector::Tar(_) => None,
        };
        let hijo = con_clave(&mut orden, clave, Stdio::null())?;
        let (estado_final, quejas) =
            vigilar(hijo, destino, &sitio, limites, estado, inicio, como.marcha)?;
        let danados = danados_de(&quejas);
        let codigo = estado_final.code();
        // En 7-Zip, uno es que hay algo raro y ha salido todo.
        let entero = codigo == Some(0) && danados.is_empty()
            || matches!(lector, Lector::SieteZip(_)) && codigo == Some(1) && danados.is_empty();
        let algo = || fs::read_dir(destino).is_ok_and(|mut d| d.next().is_some());
        if !entero && !(como.lo_que_se_pueda && algo()) {
            let detalle = quejas.trim();
            return Err(match (danados.len(), detalle.is_empty()) {
                (0, true) => format!("no se ha abierto: código {codigo:?}"),
                (0, false) => format!("no se ha abierto: {detalle}"),
                (n, _) => format!("{DANADO} ({n})"),
            });
        }
        let danados = if !entero && danados.is_empty() {
            vec![String::new()]
        } else {
            danados
        };
        sitio.escrita();
        Ok(Sacado { sitio, danados })
    }

    /// Un `.deb` lleva dentro sus datos en otro paquete, y un `.rpm` o un `.tar.zst` también: para la persona
    /// es uno solo.
    fn quitar_envoltorio(
        &self,
        destino: &Path,
        limites: LimitesExtraccion,
        estado: &EstadoExtraccion,
        inicio: Instant,
        como: Como<'_>,
        sacado: &mut Sacado,
    ) -> Fin<()> {
        if !matches!(self.formato, Some(Formato::Deb | Formato::Rpm)) {
            return Ok(());
        }
        let hay: Vec<PathBuf> = fs::read_dir(destino)
            .map_err(|e| crate::fallos::causa(&e))?
            .flatten()
            .map(|e| e.path())
            .collect();
        let datos = hay.iter().find(|r| {
            let nombre = nombre_de(r);
            nombre.starts_with("data.tar") || hay.len() == 1 && nombre.contains(".cpio")
        });
        let Some(datos) = datos else {
            return Ok(());
        };
        let aparte =
            CarpetaTemporal::crear(TEMPORAL_MIEMBROS).map_err(|e| crate::fallos::causa(&e))?;
        let fuera = aparte.ruta().join(nombre_de(datos));
        fs::rename(datos, &fuera)
            .or_else(|_| fs::copy(datos, &fuera).map(drop))
            .map_err(|e| crate::fallos::causa(&e))?;
        let suyo =
            Self::nuevo(&fuera, self.siete_zip)?.sacar(destino, limites, estado, inicio, como)?;
        sacado.danados.extend(suyo.danados);
        sacado.sitio = suyo.sitio;
        Ok(())
    }

    /// Saca un solo archivo a `destino`, sin pasar de `max_bytes`. Da lo que ocupa.
    pub(crate) fn sacar_uno(
        &self,
        nombre: &str,
        destino: &mut impl Write,
        limites: LimitesExtraccion,
    ) -> Fin<u64> {
        if let Some(Formato::Suelto(capa)) = self.formato {
            return self.con_suelto(capa, limites, None, |dentro| match dentro {
                Dentro::Paquete(suyo) => suyo.sacar_uno(nombre, destino, limites),
                Dentro::Uno(ruta) if nombre_de(ruta) == nombre => {
                    let mut suyo = File::open(ruta).map_err(|e| crate::fallos::causa(&e))?;
                    std::io::copy(&mut suyo, destino).map_err(|e| crate::fallos::causa(&e))
                }
                Dentro::Uno(_) => Err("ya no está dentro".into()),
            });
        }
        if self.formato == Some(Formato::Deb) {
            let estado = EstadoExtraccion::nuevo(&crate::presupuesto::DE_LA_APP);
            let hay = self.con_quien_pueda(|l| {
                self.indice(l, limites, &estado, Instant::now())
                    .map(|i| i.0)
            })?;
            let dado = self.con_envoltorio(&hay, limites, |suyo| {
                suyo.sacar_uno(nombre, destino, limites)
            });
            if let Some(dado) = dado {
                return dado;
            }
        }
        self.de_fuera(nombre, destino, limites)
    }

    /// Lo de [`Self::sacar_uno`], sin mirar si hay otro paquete dentro.
    fn de_fuera(
        &self,
        nombre: &str,
        destino: &mut impl Write,
        limites: LimitesExtraccion,
    ) -> Fin<u64> {
        let mut escrito = 0;
        self.con_quien_pueda(|lector| {
            if escrito > 0 {
                // Lo que ya ha salido no se puede deshacer: con otro saldría dos veces.
                return Err("el comprimido está dañado".into());
            }
            let (mut orden, clave) = match lector {
                Lector::Tar(letras) => {
                    let mut orden = self.tar(None, *letras)?;
                    orden.args(["-x", "-O", "--"]).arg(como_patron(nombre));
                    (orden, None)
                }
                Lector::SieteZip(clave) => {
                    let mut orden = self.siete("x", None, clave.as_ref())?;
                    orden
                        .args(["-so", "-spd", "--"])
                        .arg(self.real()?)
                        .arg(nombre);
                    (orden, clave.as_ref())
                }
            };
            let hijo = con_clave(&mut orden, clave, Stdio::piped())?;
            let bytes = verter(hijo, destino, limites, &mut escrito)?;
            if bytes == 0 && matches!(lector, Lector::SieteZip(_)) {
                // 7-Zip no se queja de un nombre que no está.
                let (hay, _) = self.indice(
                    lector,
                    LimitesExtraccion {
                        max_bytes: u64::MAX,
                        ..limites
                    },
                    &EstadoExtraccion::nuevo(&crate::presupuesto::DE_LA_APP),
                    Instant::now(),
                )?;
                if !hay.iter().any(|e| e.nombre == nombre) {
                    return Err("ya no está dentro".into());
                }
            }
            Ok(bytes)
        })
    }

    /// Quita la capa a un archivo suelto y hace `que` con lo que había: un paquete, u otro archivo.
    fn con_suelto<T>(
        &self,
        capa: Capa,
        limites: LimitesExtraccion,
        marcha: Option<&Marcha>,
        que: impl FnOnce(Dentro<'_>) -> Fin<T>,
    ) -> Fin<T> {
        // `tar` quita él mismo las de siempre, sin pasar por el disco.
        let de_tar = matches!(
            capa,
            Capa::Gzip
                | Capa::Bzip2
                | Capa::Xz
                | Capa::Lzma
                | Capa::Compress
                | Capa::Taller(Envoltura::Lzip)
        );
        if de_tar && self.partido.is_none() && self.es_un_tar() {
            return que(Dentro::Paquete(&Abridor {
                archivo: self.archivo.clone(),
                partido: None,
                formato: Some(Formato::Tar),
                siete_zip: None,
                enlaces: None,
            }));
        }
        let aparte =
            CarpetaTemporal::crear(TEMPORAL_MIEMBROS).map_err(|e| crate::fallos::causa(&e))?;
        let entero = self
            .partido
            .as_ref()
            .map_or_else(|| nombre_de(&self.archivo), |c| c.nombre.clone());
        let ruta = aparte.ruta().join(sin_capa(&entero));
        let destino = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&ruta)
            .map_err(|e| crate::fallos::causa(&e))?;
        let presupuesto = &crate::presupuesto::DE_LA_APP;
        let sitio = presupuesto.reservar(aparte.ruta(), 0, limites.margen(0))?;
        match capa {
            Capa::Taller(envoltura) => {
                self.quitar_en_el_taller(
                    envoltura,
                    destino,
                    aparte.ruta(),
                    &sitio,
                    limites,
                    marcha,
                )?;
            }
            _ => {
                self.siete_zip.ok_or(SIN_7ZZ)?;
                let mut orden = self.siete("x", None, None)?;
                orden.args(["-so", "--"]).arg(self.real()?);
                let mut hacia = Medido {
                    destino,
                    escrito: 0,
                    apuntado: 0,
                    sitio: &sitio,
                    carpeta: aparte.ruta(),
                    marcha,
                };
                verter(
                    con_clave(&mut orden, None, Stdio::piped())?,
                    &mut hacia,
                    limites,
                    &mut 0,
                )?;
            }
        }
        sitio.escrita();
        let suyo = Self::nuevo(&ruta, self.siete_zip)?;
        // Un `.gz` dentro de otro no se persigue aquí: el análisis ya lo abre después.
        if matches!(suyo.formato, Some(Formato::Tar | Formato::Cpio)) {
            que(Dentro::Paquete(&suyo))
        } else {
            que(Dentro::Uno(&ruta))
        }
    }

    /// ¿Hay un `.tar` debajo de la capa? Se mira lo primero que lista.
    fn es_un_tar(&self) -> bool {
        let Ok(mut orden) = self.tar(None, None) else {
            return false;
        };
        orden.arg("-t").stdout(Stdio::piped()).stderr(Stdio::null());
        let Ok(mut hijo) = orden.spawn() else {
            return false;
        };
        let algo = hijo
            .stdout
            .take()
            .is_some_and(|mut s| s.read(&mut [0; 1]).is_ok_and(|n| n > 0));
        let _ = hijo.kill();
        let _ = hijo.wait();
        algo
    }

    fn quitar_en_el_taller(
        &self,
        envoltura: Envoltura,
        destino: File,
        carpeta: &Path,
        sitio: &Reserva,
        limites: LimitesExtraccion,
        marcha: Option<&Marcha>,
    ) -> Fin<()> {
        let taller = Taller::nuevo(
            Lanzador::este().map_err(|e| crate::fallos::causa(&e))?,
            Limites {
                plazo: limites.tiempo_max,
                ..Limites::default()
            },
        );
        let suyo =
            crate::dentro::abrir_suelto(&self.archivo).map_err(|e| crate::fallos::causa(&e))?;
        let mide = destino.try_clone().map_err(|e| crate::fallos::causa(&e))?;
        let espera = taller
            .abrir(suyo)
            .desenvolver(envoltura, limites.max_bytes, destino);
        let cancelador = espera.cancelador();
        let (acabado, fin) = std::sync::mpsc::channel::<()>();
        thread::scope(|hilos| {
            let mirando = hilos.spawn(move || {
                // El taller escribe; aquí se mira que quepa.
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    fin.recv_timeout(Duration::from_millis(100))
                {
                    let escrito = mide.metadata().map_or(0, |m| m.len());
                    let parada = marcha.is_some_and(Marcha::parada);
                    let no = if parada {
                        Err(PARADO.to_owned())
                    } else {
                        sitio.cubrir(carpeta, escrito)
                    };
                    if let Err(e) = no {
                        cancelador.cancelar();
                        return Err(e);
                    }
                }
                Ok(())
            });
            let dado = espera.esperar();
            let _ = acabado.send(());
            mirando.join().map_err(|_| "se ha interrumpido")??;
            dado.map(drop).map_err(|e| match e {
                undaload_taller::Fallo::Demasiado => {
                    format!("límite de bytes extraídos superado ({})", limites.max_bytes)
                }
                otro => otro.to_string(),
            })
        })
    }

    /// La ruta que se le da a 7-Zip.
    fn real(&self) -> Fin<PathBuf> {
        if let (Some(carpeta), Some(nombre)) = (&self.enlaces, self.archivo.file_name()) {
            let carpeta = carpeta.ruta().canonicalize();
            return Ok(carpeta.map_err(|e| crate::fallos::causa(&e))?.join(nombre));
        }
        self.archivo
            .canonicalize()
            .map_err(|e| crate::fallos::causa(&e))
    }

    /// `tar`, con el comprimido ya abierto en su entrada: no puede abrir ningún otro archivo de la persona.
    fn tar(&self, destino: Option<&Path>, letras: Option<&str>) -> Fin<Command> {
        let abierto =
            crate::dentro::abrir_suelto(&self.archivo).map_err(|e| crate::fallos::causa(&e))?;
        let mut orden = crate::escaneo_local::tar_encerrado(abierto, destino)?;
        if let Some(letras) = letras {
            orden.arg("--options").arg(format!("hdrcharset={letras}"));
        }
        Ok(orden)
    }

    /// 7-Zip, encerrado: solo lee los archivos que se le dan y solo escribe en `destino`.
    fn siete(&self, que: &str, destino: Option<&Path>, clave: Option<&Clave>) -> Fin<Command> {
        let programa = self.siete_zip.ok_or(SIN_7ZZ)?;
        let suyos: Vec<&Path> = self
            .partido
            .iter()
            .flat_map(|c| &c.trozos)
            .map(PathBuf::as_path)
            .collect();
        for trozo in &suyos {
            // Un enlace llevaría a leer otra cosa.
            crate::dentro::abrir_suelto(trozo).map_err(|e| crate::fallos::causa(&e))?;
        }
        let mut orden = Caja {
            programa,
            lee: Some(&self.archivo),
            escribe: destino,
            puerto: None,
        }
        .orden_con(&Permisos {
            lee: &suyos,
            ..Permisos::default()
        })
        .map_err(|e| {
            undaload_sistema::diario::anotar("antivirus", e);
            "no se pudo preparar la lectura del comprimido".to_owned()
        })?;
        // Sin `-sns-`, de una imagen de Mac sale pegado a cada archivo lo que macOS apunta aparte de él.
        orden
            .args([que, "-y", "-bd", "-snl-", "-sns-"])
            .stdin(Stdio::null());
        if self.formato == Some(Formato::Deb) {
            // Si no se le dice, entra él solo en uno de los que lleva y no cuenta los demás.
            orden.arg("-tAr");
        }
        // Con contraseña, la pide y se le da por su entrada: en los argumentos la vería cualquiera. Sin ella,
        // una que no es, para que no se quede esperando.
        if clave.is_none() {
            orden.arg("-p-");
        }
        Ok(orden)
    }

    /// La contraseña que lo abre, de las que se saben. Nada si no lleva.
    ///
    /// # Errors
    /// [`NOTA_CLAVE`] si lleva una que no se sabe.
    fn clave(&self) -> Fin<Option<Clave>> {
        if !matches!(
            self.formato,
            Some(Formato::Zip | Formato::Rar | Formato::SieteZ | Formato::Arj)
        ) && self.partido.is_none()
        {
            return Ok(None);
        }
        let mas_pequeno = match self.cifrado(None) {
            Ok(None) => return Ok(None),
            Ok(Some(suyo)) => Some(suyo),
            // Hasta la lista de lo que lleva va cifrada.
            Err(e) if es_de_clave(&e) => None,
            Err(e) => return Err(e),
        };
        for clave in claves::candidatas() {
            let suyo = match &mas_pequeno {
                Some(suyo) => Some(suyo.clone()),
                None => match self.cifrado(Some(&clave)) {
                    Ok(suyo) => suyo,
                    Err(_) => continue,
                },
            };
            if suyo.is_none_or(|nombre| self.vale(&clave, &nombre)) {
                return Ok(Some(clave));
            }
        }
        Err(NOTA_CLAVE.to_owned())
    }

    /// El archivo cifrado más pequeño que lleva, si lleva alguno: con él se prueban las contraseñas.
    fn cifrado(&self, clave: Option<&Clave>) -> Fin<Option<String>> {
        let mut orden = self.siete("l", None, clave)?;
        orden.args(["-slt", "-ba", "--"]).arg(self.real()?);
        let hijo = con_clave(&mut orden, clave, Stdio::piped())?;
        let hay = std::sync::Arc::new(Mutex::new(None::<(u64, String)>));
        let (suyo, mut fichas) = (std::sync::Arc::clone(&hay), Fichas::default());
        let limites = LimitesExtraccion {
            max_bytes: u64::MAX,
            max_miembros: usize::MAX,
            tiempo_max: PLAZO_CLAVE,
            ..LimitesExtraccion::por_defecto()
        };
        let estado = EstadoExtraccion::nuevo(&crate::presupuesto::DE_LA_APP);
        leer_listado_con(hijo, limites, &estado, Instant::now(), move |linea| {
            let cuenta = fichas.linea(linea).1;
            if fichas.cifrada
                && let Some((nombre, tamano)) = fichas.va_por()
            {
                let mut hay = suyo.lock().unwrap_or_else(PoisonError::into_inner);
                if tamano > 0 && hay.as_ref().is_none_or(|(menor, _)| tamano < *menor) {
                    *hay = Some((tamano, nombre.to_owned()));
                }
            }
            cuenta
        })?;
        let hay = hay.lock().unwrap_or_else(PoisonError::into_inner).take();
        Ok(hay.map(|(_, nombre)| nombre))
    }

    fn vale(&self, clave: &Clave, nombre: &str) -> bool {
        let mirar = || -> Fin<bool> {
            let mut orden = self.siete("t", None, Some(clave))?;
            orden.args(["-spd", "--"]).arg(self.real()?).arg(nombre);
            let mut hijo = con_clave(&mut orden, Some(clave), Stdio::null())?;
            let hasta = Instant::now() + PLAZO_CLAVE;
            loop {
                match hijo.try_wait().map_err(|e| crate::fallos::causa(&e))? {
                    Some(fin) => return Ok(fin.success()),
                    None if Instant::now() > hasta => {
                        let _ = hijo.kill();
                        let _ = hijo.wait();
                        return Ok(false);
                    }
                    None => thread::sleep(Duration::from_millis(10)),
                }
            }
        };
        mirar().unwrap_or(false)
    }

    /// Prueba una contraseña. Si vale, se recuerda para los demás.
    ///
    /// # Errors
    /// Si no lo abre, o no lleva ninguna.
    pub(crate) fn probar(&self, clave: &Clave) -> Fin<()> {
        self.siete_zip.ok_or(
            "Para abrir lo que lleva contraseña hace falta 7-Zip, que se instala con el antivirus",
        )?;
        let suyo = match self.cifrado(None) {
            Ok(None) => return Err("No lleva contraseña".into()),
            Ok(suyo) => suyo,
            Err(e) if es_de_clave(&e) => match self.cifrado(Some(clave)) {
                Ok(suyo) => suyo,
                Err(e) if es_de_clave(&e) => return Err(NO_ES.into()),
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        };
        if suyo.is_none_or(|nombre| self.vale(clave, &nombre)) {
            claves::recordar(clave.clone());
            Ok(())
        } else {
            Err(NO_ES.into())
        }
    }

    /// Lo lee entero sin sacar nada: cada archivo de dentro lleva su suma, y así se sabe si está bien.
    ///
    /// # Errors
    /// Si algo no cuadra, lleva una contraseña que no se sabe, no hay quien lo lea o se para.
    pub(crate) fn entero(&self, parar: &AtomicBool) -> Fin<()> {
        let con_tar = matches!(
            self.formato,
            Some(Formato::Zip | Formato::Tar | Formato::Cpio | Formato::Xar)
        );
        // Lo que `tar` no conoce no está dañado: solo falta quien lo lea.
        if self.siete_zip.is_none() && (!con_tar || self.partido.is_some()) {
            return Err(SIN_7ZZ.to_owned());
        }
        self.con_quien_pueda(|lector| {
            let (mut orden, clave) = match lector {
                Lector::Tar(letras) => {
                    let mut orden = self.tar(None, *letras)?;
                    orden.args(["-x", "-O"]);
                    (orden, None)
                }
                Lector::SieteZip(clave) => {
                    let mut orden = self.siete("t", None, clave.as_ref())?;
                    orden.arg("--").arg(self.real()?);
                    (orden, clave.as_ref())
                }
            };
            let mut hijo = con_clave(&mut orden, clave, Stdio::null())?;
            let dice = quejas(hijo.stderr.take());
            let fin = loop {
                if parar.load(Ordering::Relaxed) {
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    return Err(PARADO.to_owned());
                }
                match hijo.try_wait().map_err(|e| crate::fallos::causa(&e))? {
                    Some(fin) => break fin,
                    None => thread::sleep(Duration::from_millis(50)),
                }
            };
            // Con un uno, 7-Zip solo avisa de que hay algo detrás.
            if fin.success() || matches!(lector, Lector::SieteZip(_)) && fin.code() == Some(1) {
                return Ok(());
            }
            let dice = dice.join().unwrap_or_default();
            Err(if dice.contains("assphrase") {
                NOTA_CLAVE.to_owned()
            } else {
                format!("la lectura falló: {}", dice.trim())
            })
        })
    }

    /// En qué codificación están los nombres de un ZIP de los de antes, que no lo dicen.
    fn letras(&self) -> Letras {
        let Ok(mut orden) = self.tar(None, None) else {
            return Letras::Las(None);
        };
        orden.arg("-t").stdout(Stdio::piped()).stderr(Stdio::null());
        let Ok(mut hijo) = orden.spawn() else {
            return Letras::Las(None);
        };
        let mut dicho = Vec::new();
        if let Some(salida) = hijo.stdout.take() {
            // Con esto basta: detrás solo hay más nombres del mismo.
            let _ = salida.take(1 << 20).read_to_end(&mut dicho);
        }
        let _ = hijo.kill();
        let _ = hijo.wait();
        let nombres: Vec<Vec<u8>> = dicho.split(|b| *b == b'\n').map(sin_escapar).collect();
        let raros: Vec<&[u8]> = nombres
            .iter()
            .map(Vec::as_slice)
            .filter(|n| std::str::from_utf8(n).is_err())
            .collect();
        if !raros.is_empty() {
            let suya = crate::taller::lectura::nombres::codificacion(&raros);
            return Letras::Las(Some(suya.para_tar));
        }
        let mut llanos: Vec<String> = nombres
            .iter()
            .filter(|n| !n.is_empty() && !n.ends_with(b"/"))
            // «café» se puede escribir de dos maneras, y para el disco de un Mac son el mismo archivo.
            .map(|n| crate::trozos::llano(&String::from_utf8_lossy(n)))
            .collect();
        let cuantos = llanos.len();
        llanos.sort_unstable();
        llanos.dedup();
        if llanos.len() < cuantos {
            Letras::DosIguales
        } else {
            Letras::Las(None)
        }
    }
}

/// Lo que se dice de una contraseña que no abre. Con algún formato no se distingue de que esté dañado.
pub(crate) const NO_ES: &str = "Con esa contraseña no se abre";
/// No está el programa que lo abre.
pub(crate) const SIN_7ZZ: &str = "hace falta 7-Zip, que se instala con el antivirus";
/// Lo que se cuenta al analizar algo de lo que solo ha salido una parte.
pub(crate) const NOTA_DANADO: &str = "Está dañado: solo se ha podido abrir y mirar una parte";
/// Va con cuántos están rotos detrás.
pub(crate) const DANADO: &str = "está dañado";

const EN_LA_NUBE: &str =
    "está en iCloud y no en este Mac: ábrelo en el Finder para que se descargue y vuelve a probar";
const NO_CABE_EN_FAT: &str =
    "lleva un archivo de más de 4 GB y su disco no los admite: llévalo a otro disco y ábrelo ahí";

fn en_la_nube(ruta: &Path) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    ruta.symlink_metadata()
        .is_ok_and(|m| m.st_flags() & crate::biblioteca::SF_DATALESS != 0)
}

fn enlazar(trozos: &[(&Path, String)]) -> crate::Result<CarpetaTemporal> {
    let carpeta = CarpetaTemporal::crear(TEMPORAL_MIEMBROS)?;
    for (trozo, nombre) in trozos {
        std::os::unix::fs::symlink(trozo.canonicalize()?, carpeta.ruta().join(nombre))?;
    }
    Ok(carpeta)
}

/// Lo que se le dice a la persona de por qué no se ha abierto algo. Lo que cuentan los programas, con sus rutas
/// y en inglés, queda en el diario.
pub(crate) fn para_la_persona(motivo: &str) -> String {
    let dice = |que: &[&str]| que.iter().any(|q| motivo.contains(q));
    let nuestro = motivo.starts_with(FALTAN)
        || motivo.starts_with(DANADO)
        || [
            NOTA_CLAVE,
            NO_ES,
            PARADO,
            SIN_7ZZ,
            EN_LA_NUBE,
            NO_CABE_EN_FAT,
            crate::presupuesto::OCUPADO,
        ]
        .contains(&motivo);
    if nuestro {
        return motivo.to_owned();
    }
    let claro = if es_de_clave(motivo) {
        NOTA_CLAVE
    } else if dice(&["límite de"]) {
        "lleva dentro muchísimo más de lo que ocupa: puede estar hecho para llenar el disco"
    } else if dice(&["tiempo máximo"]) {
        "tarda demasiado en abrirse"
    } else if dice(&["espacio insuficiente", "o space left", "ot enough space"]) {
        "no cabe en el disco"
    } else if dice(&["falló", "no se ha abierto", "Unrecognized", "no contesta"]) {
        "está dañado o incompleto, o no es lo que dice su nombre"
    } else {
        // Lo demás ya son frases nuestras.
        return motivo.to_owned();
    };
    undaload_sistema::diario::anotar("comprimidos", motivo);
    claro.to_owned()
}

/// Lo que había debajo de una capa.
enum Dentro<'a> {
    Paquete(&'a Abridor<'a>),
    Uno(&'a Path),
}

/// Cómo están escritos los nombres.
enum Letras {
    Las(Option<&'static str>),
    /// Dos solo se distinguen en las mayúsculas, o se llaman igual.
    DosIguales,
}

fn es_de_clave(motivo: &str) -> bool {
    motivo.contains("assword") || motivo.contains("ncrypted")
}

/// Cómo se llama lo de dentro de un archivo suelto: `x.tar` si es `x.tgz`, y `x` si es `x.gz`.
fn sin_capa(nombre: &str) -> String {
    let (base, extension) = nombre.rsplit_once('.').unwrap_or((nombre, ""));
    let paquete = matches!(
        &*extension.to_ascii_lowercase(),
        "tgz" | "tbz" | "tbz2" | "txz" | "tzst" | "tlz" | "tlz4" | "tbr" | "taz"
    );
    match (paquete, base.is_empty() || extension.is_empty()) {
        (_, true) => format!("{nombre} abierto"),
        (true, _) => format!("{base}.tar"),
        (false, _) => base.to_owned(),
    }
}

/// Deja `carpeta` como si nadie hubiera intentado nada.
fn vaciar(carpeta: &Path) -> Fin<()> {
    crate::escaneo_local::vaciar(carpeta).map_err(|e| crate::fallos::causa(&e))
}

/// Para `tar` un nombre es un patrón: lo que en él tiene otro sentido se escribe tal cual.
fn como_patron(nombre: &str) -> String {
    let mut patron = String::with_capacity(nombre.len());
    for c in nombre.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            patron.push('\\');
        }
        patron.push(c);
    }
    patron
}

fn lanzar(orden: &mut Command) -> Fin<Child> {
    orden
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no se pudo abrir: {}", crate::fallos::causa(&e)))
}

/// Lo arranca y, si pide contraseña, se la da por su entrada.
fn con_clave(orden: &mut Command, clave: Option<&Clave>, salida: Stdio) -> Fin<Child> {
    if clave.is_some() {
        orden.stdin(Stdio::piped());
    }
    let mut hijo = orden
        .stdout(salida)
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no se pudo abrir: {}", crate::fallos::causa(&e)))?;
    if let (Some(clave), Some(mut entrada)) = (clave, hijo.stdin.take()) {
        // Si ya ha acabado, no la quería: lo que diga al salir es lo que cuenta.
        let _ = entrada.write_all(format!("{}\n", clave.en_claro()).as_bytes());
    }
    Ok(hijo)
}

/// Lo que se queja un programa, leído entero para que no se pare y guardado hasta un tope.
pub(crate) fn quejas(de: Option<std::process::ChildStderr>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let Some(mut de) = de else {
            return String::new();
        };
        let mut hay = Vec::new();
        let _ = (&mut de).take(QUEJAS as u64).read_to_end(&mut hay);
        let _ = std::io::copy(&mut de, &mut std::io::sink());
        String::from_utf8_lossy(&hay).into_owned()
    })
}

/// Los que 7-Zip dice que no han salido bien.
fn danados_de(quejas: &str) -> Vec<String> {
    let mut hay: Vec<String> = quejas
        .lines()
        .filter_map(|l| {
            let (que, cual) = l.trim().strip_prefix("ERROR: ")?.split_once(" : ")?;
            // Esto es del archivo entero, no de algo de dentro.
            (!que.contains("open")).then(|| cual.to_owned())
        })
        .collect();
    hay.sort_unstable();
    hay.dedup();
    hay
}

/// Pasa lo que escribe `hijo` a `destino`, con su plazo y su tope. `escrito` lleva la cuenta aunque falle.
fn verter(
    mut hijo: Child,
    destino: &mut impl Write,
    limites: LimitesExtraccion,
    escrito: &mut u64,
) -> Fin<u64> {
    let salida = hijo.stdout.take().ok_or("no contesta")?;
    let quejas = quejas(hijo.stderr.take());
    // Tiene su plazo aunque no escriba nada: al matarlo, la copia de abajo acaba.
    let (acabado, fin) = std::sync::mpsc::channel::<()>();
    let plazo = thread::spawn(move || {
        let vencido = matches!(
            fin.recv_timeout(limites.tiempo_max),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        );
        if vencido {
            let _ = hijo.kill();
        }
        (vencido, hijo)
    });
    let copiado = std::io::copy(
        &mut salida.take(limites.max_bytes.saturating_add(1)),
        destino,
    );
    let _ = acabado.send(());
    let (vencido, mut hijo) = plazo.join().map_err(|_| "no contesta")?;
    let pasa = copiado.as_ref().is_ok_and(|n| *n > limites.max_bytes);
    if pasa || copiado.is_err() {
        let _ = hijo.kill();
    }
    let bien = hijo.wait().is_ok_and(|e| e.success());
    let quejas = quejas.join().unwrap_or_default();
    let copiado = copiado.map_err(|e| crate::fallos::causa(&e))?;
    *escrito = copiado;
    if pasa {
        Err(format!(
            "límite de bytes extraídos superado ({})",
            limites.max_bytes
        ))
    } else if vencido {
        Err("tiempo máximo de extracción superado".into())
    } else if !bien {
        Err(match quejas.trim() {
            "" => "el comprimido está dañado o lleva contraseña".to_owned(),
            detalle => format!("no se ha abierto: {detalle}"),
        })
    } else {
        Ok(copiado)
    }
}

/// Un archivo que va apartando sitio según crece.
struct Medido<'a> {
    destino: File,
    escrito: u64,
    apuntado: u64,
    sitio: &'a Reserva,
    carpeta: &'a Path,
    marcha: Option<&'a Marcha>,
}

impl Write for Medido<'_> {
    fn write(&mut self, que: &[u8]) -> std::io::Result<usize> {
        /// Cada cuánto se mira si cabe.
        const PASO: u64 = 16 << 20;
        if self.marcha.is_some_and(Marcha::parada) {
            return Err(std::io::Error::other(PARADO));
        }
        while self.marcha.is_some_and(|m| m.en_pausa() && !m.parada()) {
            thread::sleep(Duration::from_millis(100));
        }
        let n = self.destino.write(que)?;
        self.escrito += n as u64;
        if self.escrito - self.apuntado > PASO {
            self.sitio
                .cubrir(self.carpeta, self.escrito)
                .map_err(std::io::Error::other)?;
            self.apuntado = self.escrito;
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.destino.flush()
    }
}

/// Lo que va contando `7zz l -slt`: una ficha por archivo, con un dato en cada línea.
#[derive(Debug, Default)]
struct Fichas {
    nombre: Option<String>,
    tamano: u64,
    carpeta: bool,
    enlace: bool,
    cifrada: bool,
}

impl Fichas {
    /// Lee una línea. Da la ficha que acaba con ella y lo que suma a la cuenta.
    fn linea(&mut self, linea: &str) -> (Option<Entrada>, Option<(usize, u64)>) {
        // La ruta va siempre primero, y detrás de cada ficha hay una línea vacía.
        if linea.is_empty() {
            return (self.acabar(), None);
        }
        let Some((que, valor)) = linea.split_once(" = ").or_else(|| linea.split_once(" =")) else {
            return (None, None);
        };
        match que {
            "Path" => {
                let antes = self.acabar();
                self.nombre = Some(valor.to_owned());
                return (antes, Some((1, 0)));
            }
            "Folder" => self.carpeta = valor == "+",
            "Size" => {
                self.tamano = valor.trim().parse().unwrap_or(0);
                return (None, Some((0, self.tamano)));
            }
            "Encrypted" => self.cifrada = valor == "+",
            "Symbolic Link" | "Hard Link" | "Copy Link" => self.enlace |= !valor.trim().is_empty(),
            // En los que no dicen si es carpeta: «D» delante, o la «d» de los permisos.
            "Attributes" => {
                self.carpeta |= valor.starts_with('D') || valor.contains(" d");
                self.enlace |= valor.contains(" l");
            }
            _ => {}
        }
        (None, None)
    }

    /// La que se está leyendo, si es de un archivo.
    fn va_por(&self) -> Option<(&str, u64)> {
        self.nombre
            .as_deref()
            .filter(|_| !self.carpeta)
            .map(|n| (n, self.tamano))
    }

    fn acabar(&mut self) -> Option<Entrada> {
        let suya = std::mem::take(self);
        let nombre = suya.nombre?;
        (!suya.enlace && !nombre.is_empty()).then_some(Entrada {
            nombre,
            tamano: suya.tamano,
            carpeta: suya.carpeta,
        })
    }
}

/// Lo que `tar` escribe como `\303\261` cuando no lo sabe leer, en sus bytes.
fn sin_escapar(nombre: &[u8]) -> Vec<u8> {
    let mut sale = Vec::with_capacity(nombre.len());
    let mut i = 0;
    while i < nombre.len() {
        let octal = nombre
            .get(i + 1..i + 4)
            .filter(|o| nombre[i] == b'\\' && o.iter().all(|b| (b'0'..=b'7').contains(b)))
            .and_then(|o| u8::from_str_radix(std::str::from_utf8(o).ok()?, 8).ok());
        match octal {
            Some(b) => {
                sale.push(b);
                i += 4;
            }
            None => {
                sale.push(nombre[i]);
                i += if nombre[i..].starts_with(b"\\\\") {
                    2
                } else {
                    1
                };
            }
        }
    }
    sale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_sabe_lo_que_es_por_dentro_y_no_por_el_nombre() {
        let de = |c: &[u8], e: &str| Formato::de_principio(c, e);
        let mut tar = vec![b'a'; 300];
        tar[257..262].copy_from_slice(b"ustar");
        for (principio, esperado) in [
            (&b"PK\x03\x04"[..], Formato::Zip),
            (b"Rar!\x1a\x07\x01\0", Formato::Rar),
            (b"7z\xbc\xaf\x27\x1c", Formato::SieteZ),
            (b"MSCF\0\0\0\0", Formato::Cab),
            (b"\x60\xea\x29", Formato::Arj),
            (b"\x20\x10-lh5-", Formato::Lzh),
            (b"xar!\0", Formato::Xar),
            (b"!<arch>\ndebian", Formato::Deb),
            (b"\xed\xab\xee\xdb", Formato::Rpm),
            (b"MSWIM\0\0\0", Formato::Wim),
            (b"070701", Formato::Cpio),
            (&tar, Formato::Tar),
            (b"\x28\xb5\x2f\xfd", Formato::Suelto(Capa::Zstd)),
            (
                b"\x04\x22\x4d\x18",
                Formato::Suelto(Capa::Taller(Envoltura::Lz4)),
            ),
        ] {
            assert_eq!(de(principio, "jpg"), Some(esperado), "{principio:?}");
        }
        assert_eq!(de(b"\xff\xd8\xff", "jpg"), None);
        assert_eq!(de(b"", "zip"), None);
        assert_eq!(
            de(b"\x0b\x02", "br"),
            Some(Formato::Suelto(Capa::Taller(Envoltura::Brotli)))
        );
    }

    #[test]
    fn las_fichas_de_7_zip_se_leen_de_una_en_una() {
        let mut fichas = Fichas::default();
        let mut hay = Vec::new();
        let (mut miembros, mut bytes) = (0, 0);
        for linea in "Path = d\nFolder = +\nSize = 0\n\nPath = d/a = b.txt\nFolder = -\nSize = 7\n\
                      Attributes =  -rw-r--r--\nEncrypted = +\n\nPath = enlace\nSize = 3\n\
                      Symbolic Link = /etc/passwd\n\nPath = z\nSize = \n\n"
            .split('\n')
        {
            let (e, cuenta) = fichas.linea(linea);
            hay.extend(e);
            if let Some((m, b)) = cuenta {
                miembros += m;
                bytes += b;
            }
        }
        let nombres: Vec<_> = hay
            .iter()
            .map(|e| (&*e.nombre, e.tamano, e.carpeta))
            .collect();
        assert_eq!(
            nombres,
            [("d", 0, true), ("d/a = b.txt", 7, false), ("z", 0, false)]
        );
        assert_eq!((miembros, bytes), (4, 10));
    }

    #[test]
    fn en_fat_no_caben_archivos_de_mas_de_4_gb() {
        let disco = crate::salud::fat::Fat::poner("fat");
        let (justo, pasa) = (u64::from(u32::MAX), u64::from(u32::MAX) + 1);
        let dice = [
            crate::salud::admite(&disco.punto(), justo),
            crate::salud::admite(&disco.punto(), pasa),
            crate::salud::admite(&std::env::temp_dir(), pasa),
        ];
        assert_eq!(dice, [true, false, true]);
    }

    #[test]
    fn lo_que_cuentan_los_programas_no_se_ensena() {
        for (motivo, frase) in [
            (
                "tar -t falló: ERROR: /Users/x/a.7z : Is not archive",
                "dañado",
            ),
            (
                "no se ha abierto: ERROR: No space left on device",
                "no cabe",
            ),
            ("límite de bytes extraídos superado (9)", "muchísimo más"),
            ("Falta un trozo: «a.part2.rar»", "a.part2.rar"),
        ] {
            let dicho = para_la_persona(motivo);
            assert!(dicho.contains(frase) && !dicho.contains("ERROR"), "{dicho}");
        }
    }

    #[test]
    fn se_dice_que_ha_salido_roto() {
        let quejas = "ERROR: CRC Failed : a/b : c.txt\n\nERROR: Data Error : z.bin\nERROR: Data Error : z.bin\n\
                      ERROR: x.rar\nCannot open the file as archive\n";
        assert_eq!(danados_de(quejas), ["a/b : c.txt", "z.bin"]);
        assert_eq!(sin_capa("x.tgz"), "x.tar");
        assert_eq!(sin_capa("nota.txt.gz"), "nota.txt");
        assert_eq!(sin_capa("nota"), "nota abierto");
    }

    #[test]
    fn lo_que_tar_escapa_vuelve_a_ser_lo_que_era() {
        assert_eq!(sin_escapar(b"a\\244o\\\\b"), b"a\xa4o\\b");
    }
}
