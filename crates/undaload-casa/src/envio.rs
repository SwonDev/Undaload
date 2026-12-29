//! Mandar algo a otro aparato.

use std::collections::{HashMap, VecDeque};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use bytes::{Bytes, BytesMut};
use http_body_util::{BodyExt as _, StreamBody};
use hyper::StatusCode;
use hyper::body::Frame;
use tokio::io::AsyncReadExt as _;
use tokio_util::sync::CancellationToken;
use undaload_engines::emision::tipo_mime;
use undaload_sistema::diario;

use crate::cliente::{Linea, Sitio};
use crate::escucha::{Cuerpo, lleno};
use crate::mensajes::{Acuerdo, Fechas, Ficha, Oferta, RAIZ};
use crate::vecindad::{Avance, Marcha, Sentido, Traslado, Vecindad, Yo, cogido};
use crate::{Fallo, Huella, MAX_ARCHIVOS};

/// Conexiones a la vez cuando son muchos: con archivos pequeños, lo que tarda es esperar la respuesta de cada
/// uno. Con uno grande basta una.
const A_LA_VEZ: usize = 6;
/// Lo que se lee del disco de una vez.
const TROZO: usize = 1 << 20;
const HONDO: usize = 24;
/// Lo que se espera antes de volver a intentar un archivo que se ha cortado. La wifi puede tardar en volver, y quien
/// recibe guarda el sitio medio minuto.
const OTRA_VEZ: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(6),
    Duration::from_secs(10),
];

/// Lo que sale, mirado una vez.
pub(crate) struct Saliente {
    pub ruta: PathBuf,
    pub nombre: String,
    pub mide: u64,
    cambiado: Option<SystemTime>,
}

impl Vecindad {
    /// Manda archivos y carpetas a un aparato. Da el número con el que se sigue en la foto.
    pub fn enviar(&self, a: Huella, rutas: Vec<PathBuf>, clave: Option<String>) -> u64 {
        let yo = self.0.clone();
        let id = yo.numero();
        let titulo = match rutas.as_slice() {
            [una] => nombre_de(una),
            varias => format!("{} cosas", varias.len()),
        };
        let Some((con, sitio)) = yo.sitio_de(&a) else {
            return id;
        };
        let (avance, corte) = yo.empezar(Traslado {
            id,
            sentido: Sentido::Sale,
            con,
            titulo,
            archivos: rutas.len(),
            hechos: 0,
            bytes: 0,
            total: 0,
            velocidad: 0,
            marcha: Marcha::Esperando,
            ruta: None,
        });
        tokio::spawn(async move {
            let envio = Envio {
                yo: &yo,
                id,
                a,
                sitio,
                avance,
                corte,
            };
            let marcha = match envio.hacer(rutas, clave).await {
                Ok(()) => Marcha::Hecho,
                Err(motivo) => Marcha::Fallo(motivo),
            };
            yo.cambiar(id, |t| t.ficha.marcha = marcha);
        });
        id
    }

    /// Manda un texto o un enlace: el otro lo ve sin que llegue ningún archivo.
    ///
    /// # Errors
    /// Si no contesta o dice que no.
    pub async fn decir(&self, a: Huella, texto: &str) -> Result<(), Fallo> {
        let (_, sitio) = self.0.sitio_de(&a).ok_or(Fallo::NoContesta)?;
        let ficha = Ficha {
            id: "texto".to_owned(),
            file_name: "mensaje.txt".to_owned(),
            size: texto.len() as u64,
            file_type: "text/plain".to_owned(),
            sha256: None,
            preview: Some(texto.to_owned()),
            metadata: None,
        };
        let mut linea = Linea::abrir(&self.0.identidad, &sitio, Some(a)).await?;
        let oferta = Oferta {
            info: self.0.presentacion(),
            files: HashMap::from([(ficha.id.clone(), ficha)]),
        };
        let (r, _) = linea
            .decir(&format!("{RAIZ}/prepare-upload"), &oferta)
            .await?;
        match r {
            StatusCode::NO_CONTENT | StatusCode::OK => Ok(()),
            otro => Err(de_estado(otro, false)),
        }
    }
}

fn nombre_de(ruta: &Path) -> String {
    let nombre = ruta.file_name().unwrap_or_default();
    crate::nombres::limpio(&nombre.to_string_lossy(), 120)
}

struct Envio<'a> {
    yo: &'a Arc<Yo>,
    id: u64,
    a: Huella,
    sitio: Sitio,
    avance: Arc<Avance>,
    corte: CancellationToken,
}

impl Envio<'_> {
    async fn hacer(&self, rutas: Vec<PathBuf>, clave: Option<String>) -> Result<(), Fallo> {
        let mirada = tokio::task::spawn_blocking(move || recoger(&rutas));
        let salen = mirada.await.unwrap_or_else(|e| {
            diario::anotar("casa", e);
            Err(Fallo::Otro("no se pudo leer lo que se manda".to_owned()))
        })?;
        let total = salen.iter().map(|s| s.mide).sum();
        self.yo.cambiar(self.id, |t| {
            (t.ficha.archivos, t.ficha.total) = (salen.len(), total);
        });
        let mut linea = tokio::select! {
            () = self.corte.cancelled() => return Err(Fallo::Parado),
            linea = Linea::abrir(&self.yo.identidad, &self.sitio, Some(self.a)) => linea?,
        };
        let fichas: HashMap<String, Ficha> = salen
            .iter()
            .enumerate()
            .map(|(i, s)| (i.to_string(), ficha(i, s)))
            .collect();
        let oferta = Oferta {
            info: self.yo.presentacion(),
            files: fichas,
        };
        let mut camino = format!("{RAIZ}/prepare-upload");
        if let Some(clave) = &clave {
            camino.push_str("?pin=");
            camino.push_str(&undaload_engines::compartir::codificar_url(clave));
        }
        // Soltar la conexión es como se le dice que ya no se espera su respuesta.
        let (r, dicho) = tokio::select! {
            () = self.corte.cancelled() => return Err(Fallo::Parado),
            r = linea.decir(&camino, &oferta) => r?,
        };
        match r {
            StatusCode::NO_CONTENT => return Ok(()),
            StatusCode::OK => {}
            otro => return Err(de_estado(otro, clave.is_some())),
        }
        let acuerdo: Acuerdo = serde_json::from_slice(&dicho)
            .map_err(|_| Fallo::Otro("contesta algo que no se entiende".to_owned()))?;
        // Puede haber dicho que sí solo a algunos.
        let cola: VecDeque<(usize, String)> = (0..salen.len())
            .filter_map(|i| Some((i, acuerdo.files.get(&i.to_string())?.clone())))
            .collect();
        let quiere: u64 = cola.iter().map(|(i, _)| salen[*i].mide).sum();
        let son = cola.len();
        self.yo.cambiar(self.id, |t| {
            t.sesion = Some(acuerdo.session_id.clone());
            t.ficha.marcha = Marcha::EnMarcha;
            (t.ficha.archivos, t.ficha.total) = (son, quiere);
        });
        let cola = Mutex::new(cola);
        let lineas = std::iter::once(Some(linea)).chain(std::iter::repeat_with(|| None));
        let mandan = lineas
            .take(A_LA_VEZ.min(son.max(1)))
            .map(|linea| self.mandar(linea, &cola, &salen, &acuerdo.session_id));
        let fin = tokio::select! {
            () = self.corte.cancelled() => Err(Fallo::Parado),
            fin = futures_util::future::try_join_all(mandan) => fin.map(|_| ()),
        };
        if fin.is_err() {
            self.despedirse(&acuerdo.session_id).await;
        }
        fin
    }

    /// Manda de la cola hasta que no queda nada.
    async fn mandar(
        &self,
        mut linea: Option<Linea>,
        cola: &Mutex<VecDeque<(usize, String)>>,
        salen: &[Saliente],
        sesion: &str,
    ) -> Result<(), Fallo> {
        loop {
            let Some((i, permiso)) = cogido(cola).pop_front() else {
                return Ok(());
            };
            let s = &salen[i];
            let camino = format!(
                "{RAIZ}/upload?sessionId={}&fileId={i}&token={}",
                undaload_engines::compartir::codificar_url(sesion),
                undaload_engines::compartir::codificar_url(&permiso)
            );
            let mut esperas = OTRA_VEZ.iter();
            let mut cortado = false;
            loop {
                match self.uno(linea.take(), s, &camino).await {
                    Ok(buena) => {
                        linea = Some(buena);
                        break;
                    }
                    // Un corte no tira un envío de mil archivos.
                    Err(e @ (Fallo::Cortado | Fallo::NoContesta)) => {
                        if !s.sigue_igual() {
                            return Err(Fallo::YaNoEsta(s.nombre.clone()));
                        }
                        let Some(espera) = esperas.next() else {
                            return Err(e);
                        };
                        cortado = true;
                        tokio::time::sleep(*espera).await;
                    }
                    // Ha tardado tanto en volver que allí ya no se le esperaba. Nadie ha dicho que no.
                    Err(Fallo::Rechazado) if cortado => return Err(Fallo::Cortado),
                    Err(e) => return Err(e),
                }
            }
        }
    }

    /// Manda un archivo entero. Da la conexión, que sirve para el siguiente.
    async fn uno(&self, linea: Option<Linea>, s: &Saliente, camino: &str) -> Result<Linea, Fallo> {
        let mut linea = match linea.filter(Linea::sirve) {
            Some(linea) => linea,
            None => Linea::abrir(&self.yo.identidad, &self.sitio, Some(self.a)).await?,
        };
        let puesto = Arc::new(Cuenta::nueva(self.avance.clone()));
        let cuerpo = cuerpo_de(s, puesto.clone()).await?;
        let r = linea
            .pedir(camino, "application/octet-stream", s.mide, cuerpo)
            .await?;
        if r.status() != StatusCode::OK {
            return Err(de_estado(r.status(), false));
        }
        let _ = r.into_body().collect().await;
        puesto.vale();
        self.avance.hechos.fetch_add(1, Ordering::Relaxed);
        Ok(linea)
    }

    /// Avisa de que no va a llegar lo demás.
    async fn despedirse(&self, sesion: &str) {
        let avisar = async {
            let mut linea = Linea::abrir(&self.yo.identidad, &self.sitio, Some(self.a)).await?;
            let sesion = undaload_engines::compartir::codificar_url(sesion);
            let camino = format!("{RAIZ}/cancel?sessionId={sesion}");
            linea
                .pedir(&camino, "application/json", 0, lleno(Bytes::new()))
                .await
        };
        // Si no se entera, se dará cuenta solo.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), avisar).await;
    }
}

fn de_estado(r: StatusCode, con_clave: bool) -> Fallo {
    match r {
        StatusCode::UNAUTHORIZED => Fallo::PideClave(con_clave),
        StatusCode::FORBIDDEN => Fallo::Rechazado,
        StatusCode::CONFLICT | StatusCode::TOO_MANY_REQUESTS => Fallo::Ocupado,
        StatusCode::INSUFFICIENT_STORAGE => Fallo::SinSitio,
        otro => Fallo::Otro(format!("no ha podido recibirlo (error {})", otro.as_u16())),
    }
}

fn ficha(i: usize, s: &Saliente) -> Ficha {
    let formato = &time::format_description::well_known::Rfc3339;
    let modified = s
        .cambiado
        .and_then(|c| time::OffsetDateTime::from(c).format(formato).ok());
    Ficha {
        id: i.to_string(),
        file_name: s.nombre.clone(),
        size: s.mide,
        file_type: tipo_mime(&s.nombre)
            .split(';')
            .next()
            .unwrap_or_default()
            .to_owned(),
        sha256: None,
        preview: None,
        metadata: modified.is_some().then_some(Fechas { modified }),
    }
}

impl Saliente {
    fn mirar(ruta: PathBuf, nombre: String) -> Option<Self> {
        let m = ruta.symlink_metadata().ok()?;
        m.is_file().then(|| Self {
            mide: m.len(),
            cambiado: m.modified().ok(),
            ruta,
            nombre,
        })
    }

    fn sigue_igual(&self) -> bool {
        let ahora = Self::mirar(self.ruta.clone(), String::new());
        ahora.is_some_and(|a| a.mide == self.mide && a.cambiado == self.cambiado)
    }
}

/// Dónde está de verdad lo elegido. Si es un enlace, se queda como está, y no se sigue.
fn de_verdad(ruta: &Path) -> std::io::Result<PathBuf> {
    match (ruta.parent(), ruta.file_name()) {
        (Some(donde), Some(nombre)) => Ok(donde.canonicalize()?.join(nombre)),
        _ => ruta.canonicalize(),
    }
}

/// Abre un archivo de lo elegido. Al mirarlo no había enlaces en ningún tramo de su ruta ([`recoger`]): si ahora hay uno,
/// alguien ha cambiado una carpeta por él y llevaría a algo que nadie ha elegido dar.
pub(crate) fn abrir_lo_elegido(ruta: &Path) -> std::io::Result<std::fs::File> {
    let archivo = std::fs::OpenOptions::new()
        .read(true)
        // Sin esperar: una tubería en su sitio dejaría el hilo colgado al abrirla.
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(ruta)?;
    if !archivo.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(archivo)
}

/// Todo lo que hay en lo elegido, con sus carpetas. Los enlaces no se siguen: llevarían a otra parte del disco
/// que nadie ha elegido mandar. Lo oculto tampoco sale.
pub(crate) fn recoger(rutas: &[PathBuf]) -> Result<Vec<Saliente>, Fallo> {
    let mut salen = Vec::new();
    for ruta in rutas {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let Ok(ruta) = de_verdad(ruta) else {
            return Err(Fallo::YaNoEsta(nombre.into_owned()));
        };
        entrar(&ruta, &nombre, 0, &mut salen)?;
    }
    if salen.is_empty() {
        return Err(Fallo::Otro("no hay nada que mandar".to_owned()));
    }
    Ok(salen)
}

fn entrar(ruta: &Path, nombre: &str, hondo: usize, en: &mut Vec<Saliente>) -> Result<(), Fallo> {
    let Ok(m) = ruta.symlink_metadata() else {
        return Err(Fallo::YaNoEsta(nombre.to_owned()));
    };
    if undaload_engines::veto::alguno([nombre]) {
        return Err(Fallo::Otro(undaload_engines::veto::NO.to_owned()));
    }
    if m.is_file() {
        if en.len() >= MAX_ARCHIVOS {
            return Err(Fallo::Otro(format!(
                "son más de {MAX_ARCHIVOS} archivos: comprímelos antes"
            )));
        }
        en.extend(Saliente::mirar(ruta.to_owned(), nombre.to_owned()));
    } else if m.is_dir() && hondo < HONDO {
        let mut dentro: Vec<_> = std::fs::read_dir(ruta)?.filter_map(Result::ok).collect();
        dentro.sort_by_key(std::fs::DirEntry::file_name);
        for d in dentro {
            let suyo = d.file_name();
            let suyo = suyo.to_string_lossy();
            if !suyo.starts_with('.') {
                entrar(&d.path(), &format!("{nombre}/{suyo}"), hondo + 1, en)?;
            }
        }
    }
    Ok(())
}

/// Lo que se lleva mandado de un archivo. Si hay que empezarlo otra vez, se descuenta.
struct Cuenta {
    de: Arc<Avance>,
    van: std::sync::atomic::AtomicU64,
}

impl Cuenta {
    fn nueva(de: Arc<Avance>) -> Self {
        Self { de, van: 0.into() }
    }

    fn mas(&self, n: u64) {
        self.van.fetch_add(n, Ordering::Relaxed);
        self.de.bytes.fetch_add(n, Ordering::Relaxed);
    }

    fn vale(&self) {
        self.van.store(0, Ordering::Relaxed);
    }
}

impl Drop for Cuenta {
    fn drop(&mut self) {
        let van = self.van.load(Ordering::Relaxed);
        self.de.bytes.fetch_sub(van, Ordering::Relaxed);
    }
}

async fn cuerpo_de(s: &Saliente, cuenta: Arc<Cuenta>) -> Result<Cuerpo, Fallo> {
    let no_esta = || Fallo::YaNoEsta(s.nombre.clone());
    let (ruta, mide) = (s.ruta.clone(), s.mide);
    let abrir = tokio::task::spawn_blocking(move || {
        use std::io::Read as _;
        let mut archivo = abrir_lo_elegido(&ruta)?;
        if archivo.metadata()?.len() != mide {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if mide > TROZO as u64 {
            return Ok((Vec::new(), Some(archivo)));
        }
        let mut entero = Vec::with_capacity(mide as usize);
        archivo.read_to_end(&mut entero)?;
        Ok::<_, std::io::Error>((entero, None))
    });
    let abierto = abrir.await.unwrap_or_else(|e| Err(e.into()));
    let (entero, archivo) = abierto.map_err(|e| {
        diario::anotar("casa", e);
        no_esta()
    })?;
    let Some(archivo) = archivo else {
        if entero.len() as u64 != mide {
            return Err(no_esta());
        }
        cuenta.mas(mide);
        return Ok(lleno(entero));
    };
    let mut archivo = tokio::fs::File::from_std(archivo);
    archivo.set_max_buf_size(TROZO);
    let trozos = futures_util::stream::try_unfold(
        (archivo, mide, cuenta),
        |(mut archivo, quedan, cuenta)| async move {
            if quedan == 0 {
                return Ok(None);
            }
            let mut trozo = BytesMut::with_capacity(TROZO.min(quedan as usize));
            if archivo.read_buf(&mut trozo).await? == 0 {
                // Lo han recortado mientras salía.
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            // Si ha crecido, lo de más no va.
            trozo.truncate(usize::try_from(quedan).unwrap_or(usize::MAX));
            let n = trozo.len() as u64;
            cuenta.mas(n);
            Ok(Some((
                Frame::data(trozo.freeze()),
                (archivo, quedan - n, cuenta),
            )))
        },
    );
    Ok(StreamBody::new(trozos).boxed())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cuenta() -> Arc<Cuenta> {
        Arc::new(Cuenta::nueva(Arc::default()))
    }

    /// Una carpeta que se cambia por un enlace entre mirarla y leerla sacaba el archivo de fuera que se llamara y midiera
    /// igual: solo se miraba si era un enlace el propio archivo.
    #[tokio::test]
    async fn una_carpeta_cambiada_por_un_enlace_no_saca_nada_de_fuera() {
        let raiz = std::env::temp_dir().join(format!("casa-enlace-{}", crate::escucha::al_azar()));
        for (donde, dice) in [("disco/Viaje/dia", "elegido"), ("fuera/dia", "secreto")] {
            std::fs::create_dir_all(raiz.join(donde)).unwrap();
            std::fs::write(raiz.join(donde).join("carta.txt"), dice).unwrap();
        }
        // A lo elegido se puede llegar por un enlace de la persona: eso sigue valiendo.
        std::os::unix::fs::symlink(raiz.join("disco"), raiz.join("atajo")).unwrap();
        let elegido = [raiz.join("atajo/Viaje")];
        for (cambia, por) in [("disco/Viaje", "fuera"), ("disco/Viaje/dia", "fuera/dia")] {
            let salen = recoger(&elegido).unwrap_or_else(|_| panic!("{cambia}: no se recoge"));
            assert_eq!(salen.len(), 1);
            assert_eq!(salen[0].nombre, "Viaje/dia/carta.txt");
            assert!(cuerpo_de(&salen[0], cuenta()).await.is_ok(), "{cambia}");
            let (suya, aparte) = (raiz.join(cambia), raiz.join("aparte"));
            std::fs::rename(&suya, &aparte).unwrap();
            std::os::unix::fs::symlink(raiz.join(por), &suya).unwrap();
            // Lo de fuera se alcanza por la misma ruta y mide lo mismo.
            assert_eq!(std::fs::read(&salen[0].ruta).unwrap(), b"secreto");
            let fin = cuerpo_de(&salen[0], cuenta()).await;
            assert!(
                matches!(fin, Err(Fallo::YaNoEsta(_))),
                "{cambia}: ha salido"
            );
            std::fs::remove_file(&suya).unwrap();
            std::fs::rename(&aparte, &suya).unwrap();
        }
        let _ = std::fs::remove_dir_all(raiz);
    }
}
