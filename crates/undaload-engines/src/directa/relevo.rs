//! Cambiar el enlace de una descarga cuando el suyo deja de valer.
//!
//! Lo bajado solo sigue con otro enlace si se demuestra que lleva al mismo archivo. Tiene que medir lo
//! mismo, conservar el validador (`ETag` fuerte o fecha) y repetir, byte a byte, varios tramos de los
//! que ya están en el disco. Eso descarta otro archivo, pero no una versión que cambie poco: con 1 GiB
//! bajado, 400 tramos al azar (25 MiB) dejan pasar un solo bloque distinto el 97,6 % de las veces, y
//! para verlo siempre hay que leerlo todo. Por eso hace falta además una de estas tres cosas:
//!
//! - se sabe su SHA-256, por la fuente o por el enlace nuevo: se comprueba al acabar y, si no es, se
//!   vuelve a lo que había;
//! - el `ETag` fuerte es el mismo y señala ese archivo (ver [`etag_lo_demuestra`]);
//! - lo bajado es tan poco que se compara entero.
//!
//! Si no, se empieza de cero en otro archivo. Comparar todo lo bajado cuesta lo mismo que bajarlo.
//! Mientras se comprueba no se escribe nada, y el cambio se guarda de una vez: un cierre a mitad deja la
//! descarga como estaba.
//!
//! Al seguir con el enlace de siempre no se pide tanto. Si el servidor dice que es la misma versión, basta;
//! y si no lo dice de ninguna manera, [`Directas::cotejar`] compara unos tramos de lo bajado.

use std::fs::File;
use std::hash::{BuildHasher, RandomState};
use std::pin::Pin;

use reqwest::Url;

use super::respuesta::etag_fuerte;
use super::rutas::nombre_desde_url;
use super::*;
use crate::salud::se_arregla_esperando;

/// Lo que se compara de una vez.
const TRAMO: u64 = 64 * 1024;

/// Tramos que se comparan si se bajó de seguido, y los de cada parte si fue por partes.
const TRAMOS_SEGUIDOS: u64 = 8;
const TRAMOS_POR_PARTE: u64 = 3;

/// Tramos que se comparan, como mucho, al seguir con el mismo enlace: cada uno es una petición.
const TRAMOS_AL_SEGUIR: usize = 12;

/// Hasta aquí, lo bajado se compara entero, en trozos de este otro tamaño.
const ENTERO_HASTA: u64 = 8 * 1024 * 1024;
const TROZO_ENTERO: u64 = 1024 * 1024;

/// Lo que puede tardar la página de origen en dar otro enlace, y la comprobación entera.
const PLAZO_RENOVAR: Duration = Duration::from_secs(60);
const PLAZO_COMPROBAR: Duration = Duration::from_secs(180);

pub(super) const OTRO_ARCHIVO: &str = "El enlace ya no vale: ahora lleva a otro archivo";
pub(super) const NO_ERA: &str = "Con el enlace nuevo no ha salido el archivo que publicó su autor; lo de antes sigue en su sitio";
pub(super) const NO_SIGUE: &str =
    "El enlace nuevo ha dejado de dar el mismo archivo; lo descargado sigue en su sitio";
const CAMBIADA: &str = "Esa descarga ha cambiado mientras se comprobaba el enlace. Prueba otra vez";

pub(super) fn motivo_perdido(status: StatusCode) -> String {
    let codigo = status.as_u16();
    // Lo que se sabe: si no deja o si no está. Que haya caducado sería suponerlo.
    if matches!(codigo, 401 | 403) {
        format!("El servidor no deja descargar con ese enlace (error {codigo})")
    } else {
        format!("El archivo no está en ese enlace (error {codigo})")
    }
}

/// Lo que se dice de una respuesta que no se arregla ni esperando ni con otro enlace.
pub(super) fn rechazo(status: StatusCode) -> String {
    match status.as_u16() {
        451 => "El servidor no puede darlo por motivos legales (error 451)".to_owned(),
        codigo => format!("El servidor ha contestado con un error {codigo}"),
    }
}

/// De dónde salió un enlace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origen {
    /// La fuente, con el nombre que le da quien sabe preguntarle.
    pub fuente: Option<String>,
    /// Su página pública.
    pub pagina: String,
}

impl Origen {
    pub(super) fn a_json(&self) -> Value {
        json!({ "fuente": self.fuente, "pagina": self.pagina })
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        Some(Self {
            fuente: v.get("fuente").and_then(Value::as_str).map(str::to_owned),
            pagina: v.get("pagina")?.as_str()?.to_owned(),
        })
    }
}

/// Lo que había bajado al cambiar de enlace, para poder volver a ello.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Anterior {
    descargado: u64,
    partes: Vec<ParteDirecta>,
    etag: Option<String>,
    last_modified: Option<String>,
    /// La huella que se espera la dio el enlace nuevo.
    huella_nueva: bool,
}

impl Anterior {
    pub(super) fn a_json(&self) -> Value {
        json!({
            "descargado": self.descargado,
            "partes": self.partes.iter().map(ParteDirecta::a_json).collect::<Vec<_>>(),
            "etag": self.etag,
            "last_modified": self.last_modified,
            "huella_nueva": self.huella_nueva,
        })
    }

    pub(super) fn desde_json(v: &Value, tamano: Option<u64>) -> Option<Self> {
        let texto = |clave: &str| v.get(clave).and_then(Value::as_str).map(str::to_owned);
        let partes = v.get("partes")?.as_array()?;
        Some(Self {
            descargado: v.get("descargado")?.as_u64()?,
            partes: if partes.is_empty() {
                Vec::new()
            } else {
                validar_partes_cargadas(partes, tamano)?
            },
            etag: texto("etag"),
            last_modified: texto("last_modified"),
            huella_nueva: v.get("huella_nueva").and_then(Value::as_bool) == Some(true),
        })
    }
}

type EnlaceFuturo = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

/// Pide otro enlace a la página de origen. Recibe también el que ha dejado de valer.
pub type Renovador = Arc<dyn Fn(Origen, String) -> EnlaceFuturo + Send + Sync>;

/// Cómo acaba un cambio de enlace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Relevo {
    /// Es el mismo archivo, o no había nada bajado: sigue con el enlace nuevo.
    Sigue,
    /// No se ha demostrado que sea el mismo, y esto es lo que falla. No se ha tocado nada.
    Distinto(String),
}

/// Lo que se ha averiguado de un enlace nuevo.
enum Prueba {
    /// Vale, con estos validadores. `sigue`: los bytes que hay bajados, que son del mismo archivo.
    Vale {
        etag: Option<String>,
        last_modified: Option<String>,
        sigue: Option<u64>,
        /// La huella que publica el enlace nuevo, si la da.
        sha256: Option<String>,
    },
    Distinto(&'static str),
}

/// Lo que sale de comparar lo bajado con lo que da ahora el mismo enlace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cotejo {
    Igual,
    /// Ahí hay ahora otra versión.
    Otra,
    /// No da trozos pequeños, mide otra cosa o lo comparado no dice nada.
    NoSeSabe,
}

/// Por qué un tramo no vale.
enum Negativa {
    Distinto(&'static str),
    Fallo(ErrorIntento),
}

impl From<ErrorIntento> for Negativa {
    fn from(e: ErrorIntento) -> Self {
        Self::Fallo(e)
    }
}

const NO_CONTESTA: &str = "El servidor de ese enlace no contesta. Prueba otra vez en un rato";
const ES_UNA_PAGINA: &str =
    "Esa dirección es de una página, no del archivo. Copia el enlace de su botón de descarga";
const SIN_TRAMOS: &str = "Su servidor no deja comprobar que sea el mismo archivo";
const OTRO_TAMANO: &str = "Lleva a un archivo de otro tamaño";
const OTRA_VERSION: &str = "Su servidor no confirma que sea la misma versión del archivo";
const OTROS_BYTES: &str = "Lo ya descargado no coincide con lo que da ese enlace";
const SIN_PRUEBA: &str =
    "Parece el mismo archivo, pero no publica con qué comprobarlo y podría ser otra versión";
const SIN_REFERENCIA: &str = "De lo ya descargado no se sabe lo bastante para compararlo";

/// Tramos `(inicio, longitud)` que se comparan de lo bajado entre `desde` y `hasta` (sin incluir):
/// el principio, el final y otros al azar repartidos por el medio. Si es poco, todo.
fn elegir_tramos(desde: u64, hasta: u64, cuantos: u64) -> Vec<(u64, u64)> {
    let largo = hasta - desde;
    if largo <= cuantos * TRAMO {
        return (0..largo.div_ceil(TRAMO))
            .map(|i| (desde + i * TRAMO, TRAMO.min(largo - i * TRAMO)))
            .collect();
    }
    let hueco = (largo - 2 * TRAMO) / (cuantos - 2);
    let mut tramos = vec![(desde, TRAMO), (hasta - TRAMO, TRAMO)];
    tramos.extend((0..cuantos - 2).map(|i| {
        let azar = RandomState::new().hash_one(i) % (hueco - TRAMO + 1);
        (desde + TRAMO + i * hueco + azar, TRAMO)
    }));
    tramos
}

/// Los que se comparan al seguir con el mismo enlace. El principio y el final van siempre: el final es lo
/// último que se escribió.
fn tramos_al_seguir(regiones: &[(u64, u64)]) -> Vec<(u64, u64)> {
    // Las partes acabadas que se tocan son una sola región.
    let mut juntas: Vec<(u64, u64)> = Vec::new();
    for &(desde, hasta) in regiones {
        match juntas.last_mut() {
            Some(ultima) if ultima.1 == desde => ultima.1 = hasta,
            _ => juntas.push((desde, hasta)),
        }
    }
    let bajado: u64 = juntas.iter().map(|(desde, hasta)| hasta - desde).sum();
    if bajado <= TROZO_ENTERO {
        return todos_los_trozos(&juntas);
    }
    let por_region = if juntas.len() == 1 {
        TRAMOS_SEGUIDOS
    } else {
        TRAMOS_POR_PARTE
    };
    let mut tramos: Vec<_> = juntas
        .iter()
        .flat_map(|&(desde, hasta)| elegir_tramos(desde, hasta, por_region))
        .collect();
    tramos.sort_unstable();
    let sobran = tramos.len() > TRAMOS_AL_SEGUIR;
    if sobran {
        let ultimo = tramos.len() - 1;
        tramos = (0..TRAMOS_AL_SEGUIR)
            .map(|i| tramos[i * ultimo / (TRAMOS_AL_SEGUIR - 1)])
            .collect();
    }
    tramos
}

/// Lo bajado, entero y a trozos.
fn todos_los_trozos(regiones: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let trozos = regiones.iter().flat_map(|&(desde, hasta)| {
        (desde..hasta)
            .step_by(TROZO_ENTERO as usize)
            .map(move |inicio| (inicio, TROZO_ENTERO.min(hasta - inicio)))
    });
    trozos.collect()
}

/// ¿Basta con que `etag`, fuerte y el mismo de antes, siga ahí? Un `ETag` solo promete los mismos bytes
/// en la misma dirección, y muchos servidores lo hacen con la fecha y el tamaño, que otra versión puede
/// repetir. Vale en dos casos:
///
/// - lleva 128 bits o más seguidos (una huella o un número de versión): no coincide por azar;
/// - es el mismo archivo del mismo servidor y solo cambia la firma, que va tras el `?`.
fn etag_lo_demuestra(etag: &str, antes: &str, ahora: &str, nombre: &str) -> bool {
    let largo = etag
        .split(|c: char| !c.is_ascii_hexdigit())
        .any(|trozo| trozo.len() >= 32);
    let mismo_sitio = || {
        let (antes, ahora) = (Url::parse(antes).ok()?, Url::parse(ahora).ok()?);
        // En `bajar.php?id=7` lo que dice qué archivo es va tras el `?`.
        let extension = |n: &str| dividir_extension(n).1.map(str::to_ascii_lowercase);
        let ruta = nombre_desde_url(ahora.as_str())?;
        let lo_nombra = extension(&ruta).is_some_and(|e| Some(e) == extension(nombre));
        Some(antes.origin() == ahora.origin() && antes.path() == ahora.path() && lo_nombra)
    };
    largo || mismo_sitio() == Some(true)
}

impl EntradaDirecta {
    /// Lo que hay de verdad en el disco, en regiones `[desde, hasta)`. `None` si no cuadra con lo
    /// apuntado.
    fn regiones_bajadas(&self) -> Option<Vec<(u64, u64)>> {
        let largo = self
            .ruta_parcial()
            .and_then(|p| std::fs::metadata(p).ok())
            .map_or(0, |m| m.len());
        if largo == 0 {
            return Some(Vec::new());
        }
        if self.partes.is_empty() {
            return self
                .tamano
                .is_none_or(|t| largo <= t)
                .then(|| vec![(0, largo)]);
        }
        (self.tamano == Some(largo)).then(|| {
            self.partes
                .iter()
                .filter(|p| p.descargado > 0)
                .map(|p| (p.inicio, p.siguiente_byte()))
                .collect()
        })
    }
}

/// La que se va a relevar y el identificador de la nueva. Sale del enlace y puede ser el que tuvo la
/// vieja; si otra ya baja de ese enlace, es el de esa.
fn id_de_cero(st: &EstadoCompartido, id: &str, url: &str) -> Result<(String, EntradaDirecta)> {
    let vieja = st.entradas.iter().find(|e| e.id == id);
    let vieja = vieja.cloned().ok_or("Esa descarga ya no está")?;
    if let Some(otra) = st.entradas.iter().find(|e| e.url == url && e.id != id) {
        return Ok((otra.id.clone(), vieja));
    }
    let sha256 = vieja
        .huella_publicada
        .as_deref()
        .filter(|_| vieja.huella_pedida);
    let nueva = std::iter::once(id_con_huella(url, sha256))
        .chain((2..).map(|n: u32| id_para_url(&format!("{url}\n{n}"))))
        .find(|nuevo| !st.entradas.iter().any(|e| e.id == *nuevo))
        .ok_or("No se pudo dar de alta")?;
    Ok((nueva, vieja))
}

impl Directas {
    /// Quién pide otro enlace a la página de origen de una descarga.
    pub fn con_renovador(&self, renovador: Renovador) {
        *bloquear(&self.inner.renovador) = Some(renovador);
    }

    /// Las cuentas que ha conectado la persona: lo que se ponga ahí vale desde la petición siguiente.
    #[must_use]
    pub fn cuentas(&self) -> Cuentas {
        self.inner.cuentas.clone()
    }

    /// Lo que pide el sitio de una descarga parada para darla, y la página donde se arregla.
    #[must_use]
    pub fn falta_de_cuenta(&self, id: &str) -> Option<(Falta, Option<String>)> {
        let e = self.entrada(id)?;
        let falta = e.cuenta?;
        Some((falta, falta.pagina(&e.url)))
    }

    /// Los usuarios y contraseñas de los servidores que los piden: valen desde la petición siguiente.
    #[must_use]
    pub fn accesos(&self) -> Accesos {
        self.inner.accesos.clone()
    }

    /// El servidor que pide usuario y contraseña para dar una descarga parada.
    #[must_use]
    pub fn puerta(&self, id: &str) -> Option<Puerta> {
        self.entrada(id)?.puerta
    }

    /// Prueba unos con la misma dirección que se paró. Si valen, quedan puestos para su servidor.
    ///
    /// # Errors
    /// Con lo que hay que decirle a la persona: que no los reconoce o que no contesta.
    pub async fn llamar(&self, id: &str, suya: Credencial) -> std::result::Result<(), String> {
        let e = self
            .entrada(id)
            .ok_or_else(|| t!("Esa descarga ya no está en la lista").to_owned())?;
        let puerta = e.puerta.ok_or_else(|| t!("Ya no hace falta").to_owned())?;
        // Hasta saber que valen no se las lleva ninguna otra: cada una sería otro intento fallido.
        let a_prueba = Self {
            a_prueba: Some((puerta.origen.clone(), suya.clone())),
            ..self.para(id)
        };
        let (mut no, mut contesta) = (None, false);
        // Los pudo pedir un espejo.
        for url in std::iter::once(&e.url).chain(&e.espejos) {
            let pedida = a_prueba.abrir_respuesta_segura(url, 0, None, None, None);
            match self.por_esta_red(async { Ok(pedida.await) }).await {
                Ok(Ok(resp)) if resp.status().is_success() => {
                    (no, contesta) = (None, true);
                    break;
                }
                // Ahí no está, o no hoy, pero de quién pregunta no se queja.
                Ok(Ok(resp)) => contesta |= !resp.status().is_server_error(),
                Ok(Err(ErrorIntento::Puerta(suyo))) => no = Some(suyo),
                Ok(Err(_)) => {}
                Err(corte) => return Err(crate::fallos::en_frase(corte)),
            }
        }
        match no {
            None if contesta => {
                self.inner.accesos.poner(&puerta.origen, suya);
                Ok(())
            }
            None => Err(t!("Su servidor no contesta. Prueba otra vez en un momento").to_owned()),
            Some(no) if no.que == Pega::NoValen => {
                Err(t!("No los reconoce. Míralos y prueba otra vez").to_owned())
            }
            Some(no) => Err(no.frase()),
        }
    }

    /// La página de una que ha fallado y ni sigue sola ni la arregla otro enlace o la cuenta.
    #[must_use]
    pub(crate) fn pagina_del_fallo(&self, id: &str) -> Option<String> {
        let e = self.entrada(id)?;
        let suyo = e.fallo.is_some()
            && e.espera_auto.is_none()
            && e.cuenta.is_none()
            && e.puerta.is_none();
        let pagina = e.origen.as_ref().map_or(&e.url, |o| &o.pagina);
        (suyo && !self.perdido(id)).then(|| pagina.clone())
    }

    /// ¿Se paró porque su enlace ya no vale?
    #[must_use]
    pub fn perdido(&self, id: &str) -> bool {
        self.entrada(id).is_some_and(|e| e.perdido)
    }

    /// La huella con la que se pidió: la que publica su autor en el catálogo, y no una que haya dicho el servidor.
    pub(crate) fn huella_pedida(&self, id: &str) -> Option<String> {
        let e = self.entrada(id)?;
        e.huella_publicada.filter(|_| e.huella_pedida)
    }

    pub(crate) fn carpeta(&self, id: &str) -> Option<PathBuf> {
        self.entrada(id).map(|e| e.carpeta)
    }

    fn entrada(&self, id: &str) -> Option<EntradaDirecta> {
        let st = bloquear(&self.inner.estado);
        st.entradas.iter().find(|e| e.id == id).cloned()
    }

    pub(super) fn bajado(&self, id: &str) -> u64 {
        self.entrada(id).map_or(0, |e| e.descargado)
    }

    /// Con cuál se pide el enlace nuevo de una: por Tor si nació por él, o si se pega con la búsqueda privada puesta.
    fn para_otro_enlace(&self, id: &str, url: &str) -> Self {
        self.por_tor(self.hacia(url).por_tor || self.nacio_por_tor(id))
    }

    /// Pone otro enlace a una descarga que no está bajando. Si hay algo bajado, antes demuestra que
    /// es el mismo archivo.
    ///
    /// # Errors
    /// Si el enlace no vale, no contesta o no se puede guardar el cambio. La descarga queda como
    /// estaba.
    pub async fn cambiar_enlace(&self, id: &str, url: &str) -> Result<Relevo> {
        let url = url.trim();
        let suyo = self.para_otro_enlace(id, url);
        validar_url_inicial(url, suyo.politica_para(url))?;
        crate::veto::admitir_enlace(url, None)?;
        let antes = self.entrada(id).ok_or("Esa descarga ya no está")?;
        match antes.estado {
            EstadoDescarga::Completada => return Err("Esa descarga ya ha terminado".into()),
            EstadoDescarga::Descargando => {
                return Err("Esa descarga va bien con su enlace. Páusala para cambiarlo".into());
            }
            _ => {}
        }
        match suyo.por_esta_red(suyo.comprobar(&antes, url)).await? {
            Prueba::Distinto(motivo) => Ok(Relevo::Distinto(motivo.to_owned())),
            vale => {
                suyo.sustituir(&antes, url, vale, EstadoDescarga::EnCola)?;
                self.hay_otra();
                Ok(Relevo::Sigue)
            }
        }
    }

    /// El identificador que tendrá [`Self::empezar_de_cero`], para apuntarla antes de empezarla.
    ///
    /// # Errors
    /// Si `id` ya no está.
    pub fn id_de_cero(&self, id: &str, url: &str) -> Result<String> {
        id_de_cero(&bloquear(&self.inner.estado), id, url.trim()).map(|(nueva, _)| nueva)
    }

    /// Baja `url` en otro archivo, con el nombre y la carpeta de `id`, que se queda como está con lo
    /// que tuviera bajado. Devuelve el identificador de la nueva.
    ///
    /// # Errors
    /// Si el enlace no se admite, `id` ya no está o no se puede guardar.
    pub fn empezar_de_cero(&self, id: &str, url: &str) -> Result<String> {
        let url = url.trim();
        let suyo = self.para_otro_enlace(id, url);
        validar_url_inicial(url, suyo.politica_para(url))?;
        crate::veto::admitir_enlace(url, None)?;
        let nueva = {
            let mut st = bloquear(&self.inner.estado);
            let (nueva, vieja) = id_de_cero(&st, id, url)?;
            if st.entradas.iter().any(|e| e.id == nueva) {
                return Ok(nueva);
            }
            let sha256 = vieja.huella_publicada.filter(|_| vieja.huella_pedida);
            st.entradas.push(EntradaDirecta {
                comprimida: false,
                id: nueva.clone(),
                url: url.to_owned(),
                espejos: Vec::new(),
                nombre_solicitado: Some(vieja.nombre.clone()),
                nombre: vieja.nombre,
                carpeta: vieja.carpeta,
                ruta_final: None,
                limite: vieja.limite,
                // Se aceptó ese servidor, no cualquiera.
                sin_cifrar: vieja.sin_cifrar
                    && va_en_claro(url)
                    && servidor_de(&vieja.url) == servidor_de(url),
                por_tor: suyo.por_tor,
                continua: false,
                estado: self.al_entrar(),
                tamano: None,
                descargado: 0,
                velocidad: None,
                restante: None,
                etag: None,
                last_modified: None,
                fallo: None,
                espera_auto: None,
                espera_del_sitio: false,
                proximo_reintento: None,
                reintentos_espera: 0,
                reintentar_despues: None,
                huella_publicada: sha256,
                partes: Vec::new(),
                origen: vieja.origen,
                perdido: false,
                cuenta: None,
                puerta: None,
                relevado: None,
                huella_pedida: vieja.huella_pedida,
            });
            if let Err(e) = self.guardar(&serializar_estado(&st)) {
                st.entradas.retain(|e| e.id != nueva);
                return Err(e);
            }
            nueva
        };
        self.hay_otra();
        Ok(nueva)
    }

    /// Pide otro enlace a la página de la que salió `id`, que está bajando, y lo pone si es del mismo
    /// archivo. `false` si no hay a quién pedírselo o no da otro que valga.
    ///
    /// # Errors
    /// Con el motivo, si lo que da ahora es otro archivo.
    pub(super) async fn renovar_enlace(&self, id: &str) -> std::result::Result<bool, String> {
        let Some(antes) = self.entrada(id) else {
            return Ok(false);
        };
        let Some(origen) = antes.origen.clone() else {
            return Ok(false);
        };
        let mut candidatos = Vec::new();
        if enlaces::reconocer(&origen.pagina).is_some() {
            candidatos.push(origen.pagina.clone());
        }
        // Esta consulta no la ha pedido nadie: con una VPN o un proxy elegidos, no se hace.
        let renovador = bloquear(&self.inner.renovador)
            .clone()
            .filter(|_| !self.por_tor && self.interfaz().is_none());
        if let Some(pedir) = renovador
            && let Ok(Some(url)) =
                tokio::time::timeout(PLAZO_RENOVAR, pedir(origen, antes.url.clone())).await
        {
            candidatos.push(url);
        }
        let mut distinto = None;
        for url in candidatos {
            if url == antes.url || validar_url_inicial(&url, self.politica_para(&url)).is_err() {
                continue;
            }
            match self.comprobar(&antes, &url).await {
                Ok(Prueba::Distinto(motivo)) => distinto = Some(motivo),
                Ok(vale) => {
                    return Ok(self
                        .sustituir(&antes, &url, vale, EstadoDescarga::Descargando)
                        .is_ok());
                }
                Err(_) => {}
            }
        }
        match distinto {
            Some(SIN_PRUEBA) => Err(
                "El enlace ya no vale. En su página hay otro, pero no se puede comprobar que sea la \
                 misma versión"
                    .to_owned(),
            ),
            Some(_) => Err("El enlace ya no vale y en su página hay ahora otro archivo".to_owned()),
            None => Ok(false),
        }
    }

    /// Escribe el cambio de una vez, si la descarga sigue como cuando se empezó a comprobar.
    fn sustituir(
        &self,
        antes: &EntradaDirecta,
        url: &str,
        prueba: Prueba,
        estado: EstadoDescarga,
    ) -> Result<()> {
        let Prueba::Vale {
            etag,
            last_modified,
            sigue,
            sha256,
        } = prueba
        else {
            return Err(CAMBIADA.into());
        };
        let mut st = bloquear(&self.inner.estado);
        if st.entradas.iter().any(|e| e.url == url && e.id != antes.id) {
            return Err("Ese enlace ya es de otra descarga de la lista".into());
        }
        let e = st
            .entradas
            .iter_mut()
            .find(|e| e.id == antes.id)
            .ok_or("Esa descarga ya no está")?;
        if e.url != antes.url
            || e.estado != antes.estado
            || e.descargado != antes.descargado
            || e.ruta_final != antes.ruta_final
            || e.partes != antes.partes
        {
            return Err(CAMBIADA.into());
        }
        let previa = e.clone();
        e.url = url.to_owned();
        e.espejos.clear();
        if self.por_tor {
            (e.por_tor, e.sin_cifrar) = (true, false);
        }
        e.etag = etag;
        e.last_modified = last_modified;
        e.estado = estado;
        e.fallo = None;
        e.espera_auto = None;
        e.proximo_reintento = None;
        e.reintentos_espera = 0;
        e.perdido = false;
        e.cuenta = None;
        e.puerta = None;
        let huella_nueva = sigue.is_some() && e.huella_publicada.is_none() && sha256.is_some();
        if huella_nueva {
            e.huella_publicada = sha256;
        }
        // De dos cambios seguidos cuenta el último: lo de ahora ya se ha demostrado.
        e.relevado = sigue.map(|descargado| Anterior {
            descargado,
            partes: previa.partes.clone(),
            etag: previa.etag.clone(),
            last_modified: previa.last_modified.clone(),
            huella_nueva,
        });
        if sigue.is_none() {
            e.tamano = None;
            e.descargado = 0;
            e.partes.clear();
            // La que dio el sitio anterior era de su archivo.
            if !e.huella_pedida {
                e.huella_publicada = None;
            }
        }
        if let Err(fallo) = self.guardar(&serializar_estado(&st)) {
            if let Some(e) = st.entradas.iter_mut().find(|e| e.id == antes.id) {
                *e = previa;
            }
            return Err(fallo);
        }
        Ok(())
    }

    /// Lo que ha bajado con el enlace nuevo no es lo publicado: quita solo eso y vuelve a lo que
    /// había. `false` si la descarga no había cambiado de enlace.
    pub(super) async fn volver_a_lo_anterior(&self, id: &str, parcial: &Path) -> bool {
        let Some(anterior) = self.entrada(id).and_then(|e| e.relevado) else {
            return false;
        };
        // Por partes, lo de antes sigue en su sitio: basta con olvidar lo demás.
        if anterior.partes.is_empty() && recortar(parcial, anterior.descargado).await.is_err() {
            // Lo de más no se puede quitar, pero tampoco se borra lo bueno.
            return true;
        }
        let mut st = bloquear(&self.inner.estado);
        if let Some(e) = st.entradas.iter_mut().find(|e| e.id == id) {
            e.descargado = anterior.descargado;
            e.partes = anterior.partes;
            e.etag = anterior.etag;
            e.last_modified = anterior.last_modified;
            if anterior.huella_nueva {
                e.huella_publicada = None;
            }
        }
        self.apuntar(&serializar_estado(&st));
        true
    }

    /// ¿Da `url` lo mismo que ya hay bajado? Para seguir una descarga de la que el servidor no dice qué versión
    /// es. No escribe nada. `total`: lo que mide, si se sabe.
    pub(super) async fn cotejar(
        &self,
        id: &str,
        url: &str,
        regiones: &[(u64, u64)],
        total: u64,
    ) -> std::result::Result<Cotejo, ErrorIntento> {
        let Some(e) = self.entrada(id) else {
            return Ok(Cotejo::NoSeSabe);
        };
        let Some(parcial) = e.ruta_parcial() else {
            return Ok(Cotejo::NoSeSabe);
        };
        let archivo = File::open(&parcial).map_err(|err| error_io_directa(&err, &e.carpeta))?;
        let archivo = Arc::new(archivo);
        let tramos = tramos_al_seguir(regiones);
        let comparado: u64 = tramos.iter().map(|(_, largo)| largo).sum();
        let bajado: u64 = regiones.iter().map(|(desde, hasta)| hasta - desde).sum();
        let mut dicen_algo = 0;
        for &(inicio, largo) in &tramos {
            let remoto = match self.pedir_tramo(&e, url, inicio, largo, total).await {
                Ok((_, remoto)) => remoto,
                // Si es que el enlace ya no vale, lo dirá quien lo pida entero.
                Err(Negativa::Distinto(_) | Negativa::Fallo(ErrorIntento::Perdido(_))) => {
                    return Ok(Cotejo::NoSeSabe);
                }
                Err(Negativa::Fallo(fallo)) => return Err(fallo),
            };
            let de_aqui = Arc::clone(&archivo);
            let local = tokio::task::spawn_blocking(move || leer_en(&de_aqui, inicio, largo))
                .await
                .map_err(|err| ErrorIntento::NoRecuperable(crate::fallos::frase(&err)))?
                .map_err(|err| error_io_directa(&err, &e.carpeta))?;
            if local != remoto {
                return Ok(Cotejo::Otra);
            }
            dicen_algo += usize::from(local.iter().any(|b| *b != local[0]));
        }
        // Un tramo de ceros lo tienen muchas versiones. Si se ha comparado todo, da igual qué lleve.
        Ok(
            if comparado == bajado || dicen_algo >= tramos.len().min(2) {
                Cotejo::Igual
            } else {
                Cotejo::NoSeSabe
            },
        )
    }

    /// Mira qué hay detrás de `url` sin escribir nada.
    async fn comprobar(&self, e: &EntradaDirecta, url: &str) -> Result<Prueba> {
        if let Err(causa) = carpeta_escribible(&e.carpeta) {
            return Err(causa.mensaje_usuario(Some(&e.carpeta)).into());
        }
        let mirar = async {
            let mut intento = 0;
            loop {
                match self.probar(e, url).await {
                    Err(Negativa::Fallo(ErrorIntento::Transitorio { .. }))
                        if intento < MAX_REINTENTOS =>
                    {
                        intento += 1;
                        tokio::time::sleep(BACKOFF_BASE * intento).await;
                    }
                    fin => break fin,
                }
            }
        };
        match tokio::time::timeout(PLAZO_COMPROBAR, mirar).await {
            Ok(Ok(prueba)) => Ok(prueba),
            Ok(Err(Negativa::Distinto(motivo))) => Ok(Prueba::Distinto(motivo)),
            Ok(Err(Negativa::Fallo(ErrorIntento::Transitorio { .. }))) | Err(_) => {
                Err(NO_CONTESTA.into())
            }
            Ok(Err(Negativa::Fallo(otro))) => Err(otro.into_motivo().into()),
        }
    }

    async fn probar(&self, e: &EntradaDirecta, url: &str) -> std::result::Result<Prueba, Negativa> {
        let resuelto = match enlaces::reconocer(url) {
            Some(_) => Some(self.resolver_enlace_para_descargar(url).await?),
            None => None,
        };
        let url_archivo = resuelto.as_ref().map_or(url, |r| r.url.as_str());
        let Some(regiones) = e.regiones_bajadas() else {
            self.mirar_entero(e, url_archivo).await?;
            return Err(Negativa::Distinto(SIN_REFERENCIA));
        };
        if regiones.is_empty() {
            self.mirar_entero(e, url_archivo).await?;
            return Ok(Prueba::Vale {
                etag: None,
                last_modified: None,
                sigue: None,
                sha256: None,
            });
        }
        let (Some(total), Some(parcial)) = (e.tamano, e.ruta_parcial()) else {
            self.mirar_entero(e, url_archivo).await?;
            return Err(Negativa::Distinto(SIN_REFERENCIA));
        };
        let publicada = resuelto.as_ref().and_then(|r| r.sha256.clone());
        if let (Some(suya), Some(nueva)) = (&e.huella_publicada, &publicada)
            && suya != nueva
        {
            return Err(Negativa::Distinto(OTROS_BYTES));
        }
        let bajado: u64 = regiones.iter().map(|(desde, hasta)| hasta - desde).sum();
        let entero = bajado <= ENTERO_HASTA;

        let por_region = if e.partes.is_empty() {
            TRAMOS_SEGUIDOS
        } else {
            TRAMOS_POR_PARTE
        };
        let tramos: Vec<_> = if entero {
            todos_los_trozos(&regiones)
        } else {
            regiones
                .iter()
                .flat_map(|&(desde, hasta)| elegir_tramos(desde, hasta, por_region))
                .collect()
        };
        let archivo = File::open(&parcial).map_err(|err| error_io_directa(&err, &e.carpeta))?;
        let archivo = Arc::new(archivo);
        let mut validadores: Option<(Option<String>, Option<String>)> = None;
        // Un tramo de ceros lo tiene cualquier archivo a medias: no dice de cuál es.
        let mut dicen_algo = 0;
        for &(inicio, largo) in &tramos {
            let (meta, remoto) = self
                .pedir_tramo(e, url_archivo, inicio, largo, total)
                .await?;
            let de_esta = (meta.etag, meta.last_modified);
            match &validadores {
                None if es_la_misma_version(e, &de_esta) => validadores = Some(de_esta),
                Some(primera) if *primera == de_esta => {}
                _ => return Err(Negativa::Distinto(OTRA_VERSION)),
            }
            let de_aqui = Arc::clone(&archivo);
            let local = tokio::task::spawn_blocking(move || leer_en(&de_aqui, inicio, largo))
                .await
                .map_err(|err| ErrorIntento::NoRecuperable(crate::fallos::frase(&err)))?
                .map_err(|err| error_io_directa(&err, &e.carpeta))?;
            if local != remoto {
                return Err(Negativa::Distinto(OTROS_BYTES));
            }
            dicen_algo += usize::from(local.iter().any(|b| *b != local[0]));
        }
        if dicen_algo < tramos.len().min(2) {
            return Err(Negativa::Distinto(SIN_REFERENCIA));
        }
        let (etag, last_modified) = validadores.unwrap_or_default();
        // Que coincida con el de antes ya lo ha mirado `es_la_misma_version`.
        let por_etag = || {
            etag_fuerte(e.etag.as_deref()).is_some()
                && etag_fuerte(etag.as_deref())
                    .is_some_and(|t| etag_lo_demuestra(t, &e.url, url_archivo, &e.nombre))
        };
        if !entero && e.huella_publicada.is_none() && publicada.is_none() && !por_etag() {
            return Err(Negativa::Distinto(SIN_PRUEBA));
        }
        cabe(&e.carpeta, total.saturating_sub(bajado))?;
        Ok(Prueba::Vale {
            etag,
            last_modified,
            sigue: Some(bajado),
            sha256: publicada,
        })
    }

    /// Lo mismo que se le mira a un enlace recién añadido: que sea un archivo, que no pase del
    /// tamaño máximo y que quepa.
    async fn mirar_entero(
        &self,
        e: &EntradaDirecta,
        url: &str,
    ) -> std::result::Result<(), ErrorIntento> {
        let resp = self.preguntar(url, 0, None).await?;
        let meta = MetadatosRespuesta::desde(&resp);
        es_un_archivo(&resp, &meta, &e.nombre)?;
        if !respuesta_completa_valida(resp.status(), &meta) {
            return Err(ErrorIntento::FalloEspejo(NO_CONTESTA.to_owned()));
        }
        let total = meta.total_estimado.unwrap_or(0);
        if total > MAX_TAMANO_BYTES {
            return Err(ErrorIntento::NoRecuperable(demasiado_grande()));
        }
        cabe(&e.carpeta, total)
    }

    /// Mira si lo que se bajó ha cambiado en su servidor, sin bajarlo.
    ///
    /// # Errors
    /// Si no ha terminado, el servidor no contesta o no dice con qué compararlo.
    pub async fn ha_cambiado(&self, id: &str) -> Result<bool> {
        let e = {
            let st = bloquear(&self.inner.estado);
            let suya = st.entradas.iter().find(|e| e.id == id);
            suya.filter(|e| e.estado == EstadoDescarga::Completada)
                .cloned()
                .ok_or("esa descarga aún no ha terminado")?
        };
        // Con huella, lo que se pidió fue justo ese archivo.
        if e.huella_publicada.is_some() {
            return Err("se descargó con su huella: otra versión no sería la que pediste".into());
        }
        if !e.url.starts_with("http") {
            return Err("eso solo se puede saber de lo que viene de una web".into());
        }
        let suyo = self.por_tor(e.por_tor);
        let mirar = async {
            let resuelto = match enlaces::reconocer(&e.url) {
                Some(_) => Some(suyo.resolver_enlace_para_descargar(&e.url).await?),
                None => None,
            };
            let url = resuelto.as_ref().map_or(e.url.as_str(), |r| r.url.as_str());
            let resp = suyo.preguntar(url, 0, Some(0)).await?;
            let meta = MetadatosRespuesta::desde(&resp);
            es_un_archivo(&resp, &meta, &e.nombre)?;
            Ok::<_, ErrorIntento>(meta)
        };
        let meta = tokio::time::timeout(PLAZO_COMPROBAR, mirar)
            .await
            .map_err(|_| NO_CONTESTA)?
            .map_err(ErrorIntento::into_motivo)?;
        let otra = |antes: &Option<String>, ahora: &Option<String>| {
            Some(antes.as_ref()? != ahora.as_ref()?)
        };
        let mide = e.tamano.zip(meta.total_estimado).map(|(a, b)| a != b);
        if mide == Some(true) {
            return Ok(true);
        }
        // La marca es la que manda: una fecha puede cambiar sin que cambie el archivo.
        otra(&e.etag, &meta.etag)
            .or_else(|| otra(&e.last_modified, &meta.last_modified))
            .ok_or_else(|| "esa web no dice si ha cambiado".into())
    }

    async fn preguntar(
        &self,
        url: &str,
        inicio: u64,
        fin: Option<u64>,
    ) -> std::result::Result<reqwest::Response, ErrorIntento> {
        tokio::time::timeout(
            TIMEOUT_LECTURA,
            self.abrir_respuesta_segura(url, inicio, fin, None, None),
        )
        .await
        .map_err(|_| sin_respuesta())?
    }

    async fn pedir_tramo(
        &self,
        e: &EntradaDirecta,
        url: &str,
        inicio: u64,
        largo: u64,
        total: u64,
    ) -> std::result::Result<(MetadatosRespuesta, Vec<u8>), Negativa> {
        let fin = inicio + largo - 1;
        let mut resp = self.preguntar(url, inicio, Some(fin)).await?;
        let meta = MetadatosRespuesta::desde(&resp);
        es_un_archivo(&resp, &meta, &e.nombre)?;
        match (resp.status(), meta.content_range) {
            (StatusCode::PARTIAL_CONTENT, Some(r)) if r.total != total => {
                return Err(Negativa::Distinto(OTRO_TAMANO));
            }
            (StatusCode::PARTIAL_CONTENT, Some(r)) if (r.inicio, r.fin) == (inicio, fin) => {}
            (StatusCode::OK, _) if meta.total_estimado.is_some_and(|t| t != total) => {
                return Err(Negativa::Distinto(OTRO_TAMANO));
            }
            (StatusCode::RANGE_NOT_SATISFIABLE, _) => {
                return Err(Negativa::Distinto(OTRO_TAMANO));
            }
            _ => return Err(Negativa::Distinto(SIN_TRAMOS)),
        }
        let mut leido = Vec::with_capacity(largo as usize);
        while let Some(trozo) = tokio::time::timeout(TIMEOUT_LECTURA, resp.chunk())
            .await
            .map_err(|_| sin_respuesta())?
            .map_err(|_| sin_respuesta())?
        {
            if leido.len() + trozo.len() > largo as usize {
                return Err(Negativa::Distinto(SIN_TRAMOS));
            }
            leido.extend_from_slice(&trozo);
        }
        if (leido.len() as u64) < largo {
            return Err(sin_respuesta().into());
        }
        Ok((meta, leido))
    }
}

/// Deja un archivo en sus primeros `bytes`.
pub(super) async fn recortar(ruta: &Path, bytes: u64) -> std::io::Result<()> {
    tokio::fs::OpenOptions::new()
        .write(true)
        .open(ruta)
        .await?
        .set_len(bytes)
        .await
}

fn sin_respuesta() -> ErrorIntento {
    ErrorIntento::Transitorio {
        motivo: NO_CONTESTA.to_owned(),
        espera_sugerida: None,
    }
}

fn es_un_archivo(
    resp: &reqwest::Response,
    meta: &MetadatosRespuesta,
    nombre: &str,
) -> std::result::Result<(), ErrorIntento> {
    let status = resp.status();
    if se_arregla_esperando(status.as_u16()) {
        return Err(error_http_transitorio(resp));
    }
    if enlace_perdido(status) {
        return Err(ErrorIntento::Perdido(format!(
            "Ese enlace tampoco vale (error {})",
            status.as_u16()
        )));
    }
    if es_pagina_y_no_archivo(meta, nombre, true) {
        return Err(ErrorIntento::Perdido(ES_UNA_PAGINA.to_owned()));
    }
    Ok(())
}

fn cabe(carpeta: &Path, bytes: u64) -> std::result::Result<(), ErrorIntento> {
    if espacio_libre_bytes(carpeta).is_some_and(|libre| bytes > libre) {
        let causa = CausaFallo::DiscoLleno;
        return Err(ErrorIntento::EnEspera {
            causa,
            motivo: causa.mensaje_usuario(Some(carpeta)),
        });
    }
    Ok(())
}

/// El `ETag` fuerte o la fecha tienen que ser los de antes. Uno débil no promete los mismos bytes, y con
/// dos fuertes que no coinciden da igual lo que diga la fecha: es otra versión.
fn es_la_misma_version(e: &EntradaDirecta, nueva: &(Option<String>, Option<String>)) -> bool {
    if let (Some(antes), Some(ahora)) = (
        etag_fuerte(e.etag.as_deref()),
        etag_fuerte(nueva.0.as_deref()),
    ) {
        return antes == ahora;
    }
    let fecha = |f: &Option<String>| {
        let f = f.as_deref().map(str::trim).filter(|f| !f.is_empty())?;
        Some(f.to_owned())
    };
    fecha(&e.last_modified).is_some_and(|f| fecha(&nueva.1) == Some(f))
}

#[cfg(unix)]
fn leer_en(archivo: &File, inicio: u64, largo: u64) -> std::io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let mut leido = vec![0; largo as usize];
    archivo.read_exact_at(&mut leido, inicio)?;
    Ok(leido)
}

#[cfg(not(unix))]
fn leer_en(mut archivo: &File, inicio: u64, largo: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut leido = vec![0; largo as usize];
    archivo.seek(SeekFrom::Start(inicio))?;
    archivo.read_exact(&mut leido)?;
    Ok(leido)
}

#[cfg(test)]
mod pruebas;
