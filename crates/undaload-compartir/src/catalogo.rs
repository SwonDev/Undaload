//! Lo que hay en una carpeta que se comparte, y cómo se llama fuera. No guarda nada en el disco ni copia nada.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest as _, Sha256};

use undaload_sources::veto::{Donde, vetado};

use crate::filtro::{self, Motivo, Persona};
use crate::lugar;
use crate::raiz::{EN_LA_NUBE, ESCONDIDO, Huella, Raiz, leer_hasta};

/// Más archivos que estos no se comparten de una vez.
pub const MAX_ARCHIVOS: usize = 250_000;

/// Lo que ocupan sus rutas, para quien las recibe: con las de sus carpetas, y [`POR_CARPETA`] de cada una.
pub(crate) const MAX_LETRAS: usize = 64 << 20;
pub(crate) const POR_CARPETA: usize = 64;

/// Carpetas dentro de carpetas.
const MAX_HONDO: usize = 40;

/// De lo que se queda se enseñan unos cuantos de cada clase; de los demás, cuántos son.
const EJEMPLOS: usize = 40;

/// Cómo se mira una carpeta.
#[derive(Clone, Debug, Default)]
pub struct Opciones {
    /// Las fotos y los vídeos salen sin decir dónde se hicieron.
    pub sin_lugar: bool,
    /// A quién no nombra ningún archivo.
    pub persona: Persona,
}

/// Un archivo que sale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visto {
    /// Dónde está, desde la carpeta y con `/`.
    pub real: String,
    pub huella: Huella,
    /// Dice dónde se hizo.
    pub con_lugar: bool,
}

/// Lo que se queda, y por qué.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apartados {
    por_motivo: BTreeMap<Motivo, (usize, Vec<String>)>,
}

impl Apartados {
    fn anotar(&mut self, motivo: Motivo, que: &str) {
        let (cuantos, ejemplos) = self.por_motivo.entry(motivo).or_default();
        *cuantos += 1;
        if ejemplos.len() < EJEMPLOS {
            ejemplos.push(que.to_owned());
        }
    }

    /// Cuántos y unos ejemplos, por motivo y en el orden de [`Motivo::TODOS`].
    pub fn por_motivo(&self) -> impl Iterator<Item = (Motivo, usize, &[String])> {
        Motivo::TODOS.into_iter().filter_map(|m| {
            let (cuantos, ejemplos) = self.por_motivo.get(&m)?;
            Some((m, *cuantos, ejemplos.as_slice()))
        })
    }

    #[must_use]
    pub fn cuantos(&self) -> usize {
        self.por_motivo.values().map(|(n, _)| n).sum()
    }
}

/// Cuántos hay de lo que lleva algo de la persona por dentro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clases {
    /// Fotos y vídeos, que se pueden limpiar.
    pub fotos: usize,
    /// De ellas, las que salen del sensor: [`lugar::es_cruda`].
    pub crudas: usize,
    /// Salen como están.
    pub documentos: usize,
}

impl Clases {
    /// Las de un archivo suelto.
    #[must_use]
    pub fn de(nombre: &str) -> Self {
        let mut suyas = Self::default();
        suyas.contar(nombre);
        suyas
    }

    fn contar(&mut self, nombre: &str) {
        self.fotos += usize::from(lugar::puede_tenerlo(nombre));
        self.crudas += usize::from(lugar::es_cruda(nombre));
        self.documentos += usize::from(filtro::es_documento(nombre));
    }
}

/// Lo que se ha visto en una vuelta por la carpeta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mirada {
    pub salen: Vec<Visto>,
    pub clases: Clases,
    pub apartados: Apartados,
    /// Había más de [`MAX_ARCHIVOS`], o con rutas larguísimas: los demás no salen.
    pub no_cabe: bool,
}

/// Recuerda qué fotos dicen dónde se hicieron: abrirlas todas en cada vuelta sí se notaría.
#[derive(Clone, Debug, Default)]
pub struct Memoria {
    /// Por disco, número y extensión: el mismo archivo puede tener dos nombres, y según el nombre se mira.
    vistos: HashMap<(u64, u64, String), (Huella, Dentro)>,
}

#[derive(Clone, Copy, Debug)]
struct Dentro {
    se_queda: Option<Motivo>,
    con_lugar: bool,
}

/// Da una vuelta por la carpeta. Bloquea: fuera del hilo de la interfaz.
///
/// # Errors
/// Si la carpeta no está. Lo que falle dentro se aparta y se dice.
pub fn mirar(raiz: &Raiz, memoria: &mut Memoria, seguir: &dyn Fn() -> bool) -> io::Result<Mirada> {
    recorrer(raiz, None, memoria, seguir)
}

/// Mira un solo archivo de la carpeta, con las mismas reglas. Lo demás ni sale ni consta.
///
/// # Errors
/// Si la carpeta no está.
pub fn mirar_uno(raiz: &Raiz, nombre: &str, memoria: &mut Memoria) -> io::Result<Mirada> {
    recorrer(raiz, Some(nombre), memoria, &|| true)
}

fn recorrer(
    raiz: &Raiz,
    solo: Option<&str>,
    memoria: &mut Memoria,
    seguir: &dyn Fn() -> bool,
) -> io::Result<Mirada> {
    let mut mirada = Mirada::default();
    let mut nueva = HashMap::new();
    let mut letras = 0;
    let datos = std::fs::symlink_metadata(raiz.ruta())?;
    if !datos.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let disco = datos.dev();
    let suya = raiz
        .ruta()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let mut pendientes = vec![(String::new(), 0usize)];
    while let Some((carpeta, hondo)) = pendientes.pop() {
        let listado = match std::fs::read_dir(raiz.ruta().join(&carpeta)) {
            Ok(listado) => listado,
            Err(e) if carpeta.is_empty() => return Err(e),
            Err(_) => {
                mirada.apartados.anotar(Motivo::SinPermiso, &carpeta);
                continue;
            }
        };
        for entrada in listado {
            if !seguir() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let Ok(entrada) = entrada else {
                mirada.apartados.anotar(Motivo::SinPermiso, &carpeta);
                continue;
            };
            let nombre = entrada.file_name();
            let Some(nombre) = nombre.to_str() else {
                let dicho = unir(&carpeta, &nombre.to_string_lossy());
                mirada.apartados.anotar(Motivo::NombreRaro, &dicho);
                continue;
            };
            if solo.is_some_and(|solo| nombre != solo) {
                continue;
            }
            let real = unir(&carpeta, nombre);
            // Se queda sin decirlo: ni entre lo apartado.
            if vetado(&format!("{suya}/{real}"), Donde::Corriente) {
                continue;
            }
            // `metadata` de una entrada no sigue enlaces.
            let Ok(datos) = entrada.metadata() else {
                mirada.apartados.anotar(Motivo::SinPermiso, &real);
                continue;
            };
            let clase = datos.file_type();
            let motivo = if clase.is_symlink() {
                Some(Motivo::Enlace)
            } else if datos.st_flags() & ESCONDIDO != 0 {
                Some(Motivo::Oculto)
            } else if clase.is_dir() && solo.is_some() {
                // Era un archivo cuando se eligió.
                Some(Motivo::NoEsArchivo)
            } else if clase.is_dir() {
                filtro::carpeta_que_se_queda(nombre)
            } else if clase.is_file() {
                filtro::archivo_que_se_queda(nombre)
            } else {
                Some(Motivo::NoEsArchivo)
            };
            if let Some(motivo) = motivo {
                mirada.apartados.anotar(motivo, &real);
                continue;
            }
            if datos.dev() != disco {
                mirada.apartados.anotar(Motivo::OtroDisco, &real);
                continue;
            }
            if clase.is_dir() {
                if hondo < MAX_HONDO {
                    letras += real.len() + POR_CARPETA;
                    pendientes.push((real, hondo + 1));
                } else {
                    mirada.apartados.anotar(Motivo::NombreRaro, &real);
                }
                continue;
            }
            if datos.st_flags() & EN_LA_NUBE != 0 {
                mirada.apartados.anotar(Motivo::EnLaNube, &real);
                continue;
            }
            let huella = Huella::en(&entrada.path(), &datos);
            let extension = nombre.rsplit_once('.').map_or("", |(_, e)| e);
            let clave = (huella.dispositivo, huella.nodo, extension.to_lowercase());
            let sabido = memoria.vistos.get(&clave);
            let (huella, dentro) = match sabido.filter(|(era, _)| era.es_igual(&huella)) {
                // Con la huella de entonces: así el sello no cambia porque alguien lo tenga abierto.
                Some(sabido) => *sabido,
                None => match por_dentro(raiz, &real, nombre, huella.tamano) {
                    Ok(dentro) => (huella, dentro),
                    Err(_) => {
                        mirada.apartados.anotar(Motivo::SinPermiso, &real);
                        continue;
                    }
                },
            };
            nueva.insert(clave, (huella, dentro));
            if let Some(motivo) = dentro.se_queda {
                mirada.apartados.anotar(motivo, &real);
                continue;
            }
            letras += real.len();
            // La mitad de lo que se admite al recibir: fuera los nombres pueden ser algo más largos.
            if mirada.salen.len() == MAX_ARCHIVOS || letras > MAX_LETRAS / 2 {
                mirada.no_cabe = true;
                memoria.vistos = nueva;
                return Ok(ordenada(mirada));
            }
            mirada.clases.contar(nombre);
            mirada.salen.push(Visto {
                real,
                huella,
                con_lugar: dentro.con_lugar,
            });
        }
    }
    memoria.vistos = nueva;
    Ok(ordenada(mirada))
}

fn ordenada(mut mirada: Mirada) -> Mirada {
    mirada.salen.sort_unstable_by(|a, b| a.real.cmp(&b.real));
    mirada
}

fn unir(carpeta: &str, nombre: &str) -> String {
    if carpeta.is_empty() {
        nombre.to_owned()
    } else {
        format!("{carpeta}/{nombre}")
    }
}

fn por_dentro(raiz: &Raiz, real: &str, nombre: &str, tamano: u64) -> io::Result<Dentro> {
    let mut dentro = Dentro {
        se_queda: None,
        con_lugar: false,
    };
    let mira_claves = filtro::hay_que_mirar_dentro(nombre, tamano);
    let mira_lugar = lugar::puede_tenerlo(nombre);
    // Los alias del Finder no tienen extensión propia, pero casi todos dicen que lo son.
    if !mira_claves && !mira_lugar && !nombre.to_lowercase().contains("alias") {
        return Ok(dentro);
    }
    let archivo = raiz.abrir(real)?;
    if mira_lugar {
        // Una foto que no se entiende no dice nada; si aun así lo dijera, se quita al darla.
        dentro.con_lugar = lugar::lo_dice(&archivo, nombre, tamano).unwrap_or(false);
    } else {
        let cuanto = tamano.min(filtro::TEXTO) as usize;
        let texto = leer_hasta(&archivo, 0, cuanto)?;
        if texto.len() < cuanto {
            // Lo que no se ha podido mirar entero no sale.
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        dentro.se_queda = filtro::por_dentro(nombre, &texto);
    }
    Ok(dentro)
}

/// Un archivo tal como sale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieza {
    pub id: u32,
    /// Dónde está de verdad. No sale.
    pub real: String,
    /// Cómo se llama fuera.
    pub fuera: String,
    pub huella: Huella,
    /// Cambia si cambia el archivo o cómo sale. No dice nada de él: depende de la sal de la carpeta.
    pub sello: u64,
    pub con_lugar: bool,
    /// Sale sin el lugar.
    pub sin_lugar: bool,
}

/// Lo que se da ahora. Quien comparte lo cambia; los que están bajando siguen con el que tenían.
#[derive(Clone, Debug)]
pub struct Catalogo {
    piezas: Arc<BTreeMap<u32, Arc<Pieza>>>,
    version: u64,
    siguiente: u32,
    sal: [u8; 16],
    /// La carpeta está en otro sitio desde la última mirada.
    mudada: bool,
}

impl Catalogo {
    /// Vacío. La `sal` es de la carpeta y se guarda con sus claves: con ella los sellos son los mismos al
    /// volver a abrir la app, y se puede seguir una bajada a medias.
    #[must_use]
    pub fn nuevo(sal: [u8; 16]) -> Self {
        Self {
            piezas: Arc::default(),
            version: 0,
            siguiente: 1,
            sal,
            mudada: false,
        }
    }

    /// La carpeta es la misma y está en otro sitio. Lo que se vea en la próxima mirada es lo de antes aunque haya llegado
    /// copiado: conserva su número y su sello, y quien lo estaba bajando sigue por donde iba.
    pub fn mudar(&mut self) {
        self.mudada = true;
    }

    /// Lo pone como dice la mirada. `admitidos`, si la persona no deja que lo nuevo entre solo: los que ya
    /// aceptó. Dice si ha cambiado algo.
    pub fn poner(
        &mut self,
        mirada: &Mirada,
        opciones: &Opciones,
        admitidos: Option<&BTreeSet<String>>,
    ) -> bool {
        let antes: HashMap<&str, &Arc<Pieza>> =
            self.piezas.values().map(|p| (p.real.as_str(), p)).collect();
        let mut ocupados: HashSet<String> = HashSet::with_capacity(mirada.salen.len());
        let mut carpetas: HashMap<String, String> = HashMap::new();
        let mut siguiente = self.siguiente;
        let mut nuevas = BTreeMap::new();
        for visto in &mirada.salen {
            if admitidos.is_some_and(|a| !a.contains(&visto.real)) {
                continue;
            }
            let fuera = nombre_fuera(&visto.real, &opciones.persona, &mut carpetas, &mut ocupados);
            let sin_lugar = opciones.sin_lugar && lugar::puede_tenerlo(&visto.real);
            let sello = sellar(&self.sal, &visto.huella, sin_lugar);
            let el_mismo = |p: &Pieza| {
                p.sello == sello
                    || p.sin_lugar == sin_lugar
                        && (p.huella.es_igual(&visto.huella)
                            || self.mudada && visto.huella.es_copia_de(&p.huella))
            };
            let pieza = match antes.get(visto.real.as_str()) {
                Some(p) if p.fuera == fuera && el_mismo(p) => {
                    if p.huella == visto.huella {
                        Arc::clone(p)
                    } else {
                        Arc::new(Pieza {
                            huella: visto.huella,
                            ..Pieza::clone(p)
                        })
                    }
                }
                _ => {
                    // Otro contenido es otro archivo: quien pida el de antes sabrá que ha cambiado.
                    let id = siguiente;
                    siguiente += 1;
                    Arc::new(Pieza {
                        id,
                        real: visto.real.clone(),
                        fuera,
                        huella: visto.huella,
                        sello,
                        con_lugar: visto.con_lugar,
                        sin_lugar,
                    })
                }
            };
            nuevas.insert(pieza.id, pieza);
        }
        let igual = nuevas.len() == self.piezas.len()
            && nuevas.keys().zip(self.piezas.keys()).all(|(a, b)| a == b);
        drop(antes);
        self.piezas = Arc::new(nuevas);
        self.mudada = false;
        if igual {
            return false;
        }
        self.siguiente = siguiente;
        self.version += 1;
        true
    }

    #[must_use]
    pub fn piezas(&self) -> &Arc<BTreeMap<u32, Arc<Pieza>>> {
        &self.piezas
    }

    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    #[must_use]
    pub fn cuantas(&self) -> usize {
        self.piezas.len()
    }

    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.piezas.values().map(|p| p.huella.tamano).sum()
    }
}

fn sellar(sal: &[u8; 16], huella: &Huella, sin_lugar: bool) -> u64 {
    let mut h = Sha256::new();
    h.update(sal);
    h.update(huella.dispositivo.to_le_bytes());
    h.update(huella.nodo.to_le_bytes());
    h.update(huella.tamano.to_le_bytes());
    h.update(huella.cambiado.to_le_bytes());
    if huella.escrito == 0 {
        h.update(huella.tocado.to_le_bytes());
    } else {
        h.update(huella.escrito.to_le_bytes());
    }
    // Un número por cada manera de limpiarlas: lo que sale cambia con ella.
    h.update([if sin_lugar { 2 } else { 0 }]);
    let suma = h.finalize();
    let mut corto = [0; 8];
    corto.copy_from_slice(&suma[..8]);
    // Viaja en JSON, donde los números enteros llegan bien hasta 2^53.
    u64::from_le_bytes(corto) >> 11
}

/// El nombre de fuera, sin el de la persona y sin repetir. `carpetas` recuerda el de cada carpeta, para que
/// lo de una siga junto.
fn nombre_fuera(
    real: &str,
    persona: &Persona,
    carpetas: &mut HashMap<String, String>,
    ocupados: &mut HashSet<String>,
) -> String {
    let (carpeta, nombre) = real.rsplit_once('/').unwrap_or(("", real));
    let dentro_de = if carpeta.is_empty() {
        String::new()
    } else if let Some(ya) = carpetas.get(carpeta) {
        ya.clone()
    } else {
        let limpia: Vec<String> = carpeta
            .split('/')
            .map(|p| persona.sin_ella(p).unwrap_or_else(|| p.to_owned()))
            .collect();
        let limpia = limpia.join("/");
        carpetas.insert(carpeta.to_owned(), limpia.clone());
        limpia
    };
    let nombre = persona
        .sin_ella(nombre)
        .unwrap_or_else(|| nombre.to_owned());
    let mut fuera = unir(&dentro_de, &nombre);
    let mut n = 2;
    // Sin mirar mayúsculas: en casi todos los Mac «A.txt» y «a.txt» son el mismo.
    while !ocupados.insert(filtro::comparable(&fuera)) {
        let (tronco, extension) = match nombre.rsplit_once('.') {
            Some((t, ext)) if !t.is_empty() => (t, format!(".{ext}")),
            _ => (nombre.as_str(), String::new()),
        };
        fuera = unir(&dentro_de, &format!("{tronco} ({n}){extension}"));
        n += 1;
    }
    fuera
}

/// Los que han aparecido y esperan a que la persona los deje salir.
#[must_use]
pub fn en_espera<'m>(mirada: &'m Mirada, admitidos: &BTreeSet<String>) -> Vec<&'m str> {
    mirada
        .salen
        .iter()
        .map(|v| v.real.as_str())
        .filter(|r| !admitidos.contains(*r))
        .collect()
}

/// El nombre con el que se ofrece una carpeta: el suyo, sin el de la persona.
#[must_use]
pub fn nombre_de_carpeta(ruta: &Path, persona: &Persona) -> String {
    let suyo = ruta
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match persona.sin_ella(&suyo) {
        Some(limpio) if limpio == "archivo" => "Carpeta compartida".to_owned(),
        Some(limpio) => limpio,
        None if suyo.is_empty() => "Carpeta compartida".to_owned(),
        None => suyo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pruebas::Taller;
    use std::os::unix::fs::symlink;

    fn vuelta(t: &Taller) -> Mirada {
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        mirar(&raiz, &mut Memoria::default(), &|| true).unwrap()
    }

    fn salen(m: &Mirada) -> Vec<&str> {
        m.salen.iter().map(|v| v.real.as_str()).collect()
    }

    #[test]
    fn solo_sale_lo_que_puede_salir() {
        let t = Taller::nuevo("catalogo");
        t.poner("fuera/secreto.txt", b"no");
        t.poner("c/a.txt", b"a");
        t.poner("c/sub/b.jpg", &crate::lugar::ejemplos::jpeg());
        t.poner("c/.env", b"CLAVE=1");
        t.poner("c/.git/config", b"x");
        t.poner("c/copia/id_rsa", b"x");
        t.poner("c/notas.txt", b"-----BEGIN OPENSSH PRIVATE KEY-----");
        t.poner("c/Electrum/wallets/uno", b"x");
        t.poner("c/Fotos.photoslibrary/originals/1.heic", b"x");
        symlink(t.ruta("fuera"), t.ruta("c/atajo")).unwrap();
        symlink(t.ruta("c/a.txt"), t.ruta("c/mismo.txt")).unwrap();
        let m = vuelta(&t);
        assert_eq!(salen(&m), ["a.txt", "sub/b.jpg"]);
        assert!(m.salen[1].con_lugar);
        t.poner("c/informe.PDF", b"x");
        t.poner("c/toma.nef", b"x");
        let clases = Clases {
            fotos: 2,
            crudas: 1,
            documentos: 1,
        };
        assert_eq!(vuelta(&t).clases, clases);
        let motivos: Vec<_> = m.apartados.por_motivo().map(|(m, n, _)| (m, n)).collect();
        assert_eq!(
            motivos,
            [
                (Motivo::Clave, 2),
                (Motivo::Cartera, 1),
                (Motivo::Biblioteca, 1),
                (Motivo::Enlace, 2),
                (Motivo::Oculto, 2)
            ]
        );
    }

    #[test]
    fn una_clave_al_final_de_un_texto_tampoco_sale() {
        const CLAVE: &[u8] = b"-----BEGIN PRIVATE KEY-----\nMII";
        let t = Taller::nuevo("al-final");
        let con_relleno = |n: usize| [vec![b'a'; n], CLAVE.to_vec()].concat();
        t.poner("c/pasado.txt", &con_relleno(16 * 1024 + 1));
        t.poner("c/partida.txt", &con_relleno(16 * 1024 - 10));
        t.poner("c/apuntes.md", &con_relleno(64 * 1024));
        t.poner("c/justo.txt", &con_relleno((1 << 20) - CLAVE.len()));
        t.poner("c/limpio.txt", &vec![b'a'; 200 * 1024]);
        let m = vuelta(&t);
        assert_eq!(salen(&m), ["limpio.txt"]);
        let motivos: Vec<_> = m.apartados.por_motivo().map(|(m, n, _)| (m, n)).collect();
        assert_eq!(motivos, [(Motivo::Clave, 4)]);
    }

    #[test]
    fn de_un_archivo_suelto_no_sale_nada_de_al_lado() {
        let t = Taller::nuevo("suelto");
        t.poner("c/foto.jpg", b"f");
        t.poner("c/privado.txt", b"p");
        t.poner("c/.env", b"CLAVE=1");
        t.poner("c/sub/foto.jpg", b"otra");
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        let mira = |n: &str| mirar_uno(&raiz, n, &mut Memoria::default()).unwrap();
        assert_eq!(salen(&mira("foto.jpg")), ["foto.jpg"]);
        assert_eq!(
            mira("foto.jpg").apartados.cuantos(),
            0,
            "ni consta lo demás"
        );
        assert_eq!(
            (mira(".env").salen.len(), mira(".env").apartados.cuantos()),
            (0, 1)
        );
        // Una carpeta que se llame igual no se da entera.
        std::fs::remove_file(t.ruta("c/foto.jpg")).unwrap();
        t.poner("c/foto.jpg/dentro.txt", b"x");
        assert!(mira("foto.jpg").salen.is_empty() && mira("no-esta").salen.is_empty());
    }

    #[test]
    fn lo_que_cambia_estrena_numero_y_lo_demas_conserva_el_suyo() {
        let t = Taller::nuevo("cambios");
        t.poner("c/a.txt", b"a");
        t.poner("c/b.txt", b"b");
        let opciones = Opciones::default();
        let mut c = Catalogo::nuevo([7; 16]);
        assert!(c.poner(&vuelta(&t), &opciones, None));
        assert!(
            !c.poner(&vuelta(&t), &opciones, None),
            "sin cambios, el mismo"
        );
        let antes: Vec<_> = c.piezas().values().cloned().collect();
        t.poner("c/a.txt", b"otra cosa");
        t.poner("c/nuevo.txt", b"n");
        std::fs::remove_file(t.ruta("c/b.txt")).unwrap();
        assert!(c.poner(&vuelta(&t), &opciones, None));
        let ahora: Vec<_> = c
            .piezas()
            .values()
            .map(|p| (p.id, p.real.as_str()))
            .collect();
        assert_eq!(ahora, [(3, "a.txt"), (4, "nuevo.txt")]);
        // Con la misma sal, el mismo sello al volver a abrir; con otra, otro.
        let mut otra_vez = Catalogo::nuevo([7; 16]);
        otra_vez.poner(&vuelta(&t), &opciones, None);
        let sello = |c: &Catalogo| c.piezas().values().next().unwrap().sello;
        assert_eq!(sello(&otra_vez), sello(&c));
        let mut distinta = Catalogo::nuevo([8; 16]);
        distinta.poner(&vuelta(&t), &opciones, None);
        assert_ne!(sello(&distinta), sello(&c));
        assert_eq!(antes.len(), 2);
    }

    #[test]
    fn si_lo_nuevo_no_entra_solo_espera() {
        let t = Taller::nuevo("espera");
        t.poner("c/a.txt", b"a");
        let admitidos: BTreeSet<String> = salen(&vuelta(&t)).into_iter().map(Into::into).collect();
        t.poner("c/b.txt", b"b");
        let mirada = vuelta(&t);
        let mut c = Catalogo::nuevo([0; 16]);
        c.poner(&mirada, &Opciones::default(), Some(&admitidos));
        assert_eq!(c.cuantas(), 1);
        assert_eq!(en_espera(&mirada, &admitidos), ["b.txt"]);
    }

    #[test]
    fn fuera_no_se_ve_el_nombre_ni_se_repite_ninguno() {
        let t = Taller::nuevo("nombres");
        t.poner("c/Ana Núñez/CV Ana Núñez.pdf", b"1");
        t.poner("c/Ana Núñez/CV.pdf", b"2");
        let opciones = Opciones {
            persona: Persona::nueva("Ana Núñez", "anunez"),
            ..Opciones::default()
        };
        let mut c = Catalogo::nuevo([0; 16]);
        c.poner(&vuelta(&t), &opciones, None);
        let fuera: Vec<_> = c.piezas().values().map(|p| p.fuera.as_str()).collect();
        assert_eq!(fuera, ["archivo/CV.pdf", "archivo/CV (2).pdf"]);
        let nombre = |r: &str| nombre_de_carpeta(Path::new(r), &opciones.persona);
        assert_eq!(nombre("/x/Fotos de Ana Núñez"), "Fotos");
        assert_eq!(nombre("/Users/anunez"), "Carpeta compartida");
    }

    /// Con decenas de miles de archivos una vuelta no se nota.
    #[test]
    #[ignore = "crea 40.000 archivos: a mano y en release"]
    fn cuarenta_mil() {
        let t = Taller::nuevo("muchos");
        for d in 0..200 {
            let carpeta = t.ruta(format!("c/{d}"));
            std::fs::create_dir_all(&carpeta).unwrap();
            for n in 0..200 {
                let extension = if n % 4 == 0 { "jpg" } else { "bin" };
                std::fs::write(carpeta.join(format!("{n}.{extension}")), b"x").unwrap();
            }
        }
        let raiz = Raiz::nueva(&t.ruta("c")).unwrap();
        let mut memoria = Memoria::default();
        let mut c = Catalogo::nuevo([0; 16]);
        for vez in ["primera", "segunda"] {
            let antes = std::time::Instant::now();
            let m = mirar(&raiz, &mut memoria, &|| true).unwrap();
            let mirado = antes.elapsed();
            c.poner(&m, &Opciones::default(), None);
            println!(
                "{vez}: {mirado:?} mirar, {:?} con el catálogo",
                antes.elapsed()
            );
            assert_eq!(c.cuantas(), 40_000);
        }
    }
}
