//! El cuaderno de Undine: lo que sabe de la persona, y lo que le ha contado y aún no se ha mirado. Es de Undaload y manda sobre todo lo demás:
//! [Engram](crate::apuntes) trabaja a partir de él, y si falla se rehace de aquí.
//!
//! Está en tres archivos, y cada cambio se escribe entero o nada, primero en uno y después en los otros: el cuaderno, su copia, que va al
//! revés para que un mismo corte no se lleve lo mismo de los dos, y aparte lo que Engram aún no tiene. En los tres hay una línea por cosa,
//! cada una con su suma delante, así que de un archivo estropeado se saca todo lo que no lo esté. Lo que falte se busca en los otros dos, y
//! después en Engram. Quien cambia algo lo lee antes con el candado echado: dos Undaload a la vez no se pisan.
//!
//! La primera línea es la cabecera: la forma, las veces que se ha escrito y qué tiene que haber. Las demás, `{"v":…,"nota":{…}}` o
//! `{"v":…,"pendiente":{…}}`. Delante de cada una van dieciséis letras de su SHA-256 y un espacio.

use std::fs::File;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Result;
use crate::apuntes::{Apunte, Origen};
use crate::guardado::{self, Disco};

/// La forma más nueva que se entiende. Solo sube si una app de antes no pudiera leerlo bien; lo que se añade sin más se conserva sin
/// entenderlo.
const FORMA: u32 = 1;
const UNO: &str = "cuaderno.json";
const OTRO: &str = "cuaderno.copia.json";
/// Lo que Engram aún no tiene.
const APARTE: &str = "cuaderno.esperando.json";
const CANDADO: &str = "cuaderno.candado";
/// Sitio que se tiene guardado para poder escribir con el disco lleno.
const RESERVA: &str = "cuaderno.reserva";
const RESERVADO: usize = 512 << 10;

/// Lo que ha contado en una conversación y aún no se ha mirado si hay que apuntarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pendiente {
    /// La conversación. De cada una hay uno.
    pub charla: String,
    /// Cuándo lo dijo, en segundos Unix.
    pub cuando: i64,
    /// Cada mensaje, y si lo ha escrito ella.
    pub turnos: Vec<(bool, String)>,
}

/// Un apunte, y si Engram ya lo tiene.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Nota {
    pub id: i64,
    pub tema: String,
    pub dice: String,
    pub cuando: String,
    pub de: Origen,
    /// Se le ha dado a Engram y se ha vuelto a leer de él.
    pub pasado: bool,
    /// Lo que haya puesto una app más nueva.
    #[serde(flatten)]
    otros: Map<String, Value>,
}

impl From<Nota> for Apunte {
    fn from(n: Nota) -> Self {
        Self {
            id: n.id,
            tema: n.tema,
            dice: n.dice,
            cuando: n.cuando,
            de: n.de,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hoja {
    /// Las veces que se ha escrito: manda el último.
    vez: u64,
    siguiente: i64,
    /// Puede faltar algo, y todavía no se ha mirado si Engram lo tiene.
    pub por_recoger: bool,
    pub notas: Vec<Nota>,
    pub pendientes: Vec<Pendiente>,
    /// Lo que se ha vuelto a sacar de las conversaciones guardadas, porque el cuaderno se estropeó, y falta por mirar. De más viejo a más
    /// nuevo.
    pub rescatados: Vec<Pendiente>,
    /// Se ha perdido algo que estará en las conversaciones: hay que mirar en las de después de esa fecha. Vacía, en todas.
    pub por_rescatar: Option<String>,
    /// Los números de lo olvidado que Engram aún no ha borrado. Solo el número: qué era ya no consta.
    pub por_borrar: Vec<i64>,
    otros: Map<String, Value>,
}

/// La primera línea de cada archivo.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Cabecera {
    forma: u32,
    vez: u64,
    siguiente: i64,
    por_recoger: bool,
    por_borrar: Vec<i64>,
    /// Lo que tiene que haber: si falta una línea, se sabe cuál.
    notas: Vec<i64>,
    pendientes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rescatados: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    por_rescatar: Option<String>,
    /// Solo lleva lo que Engram aún no tiene.
    aparte: bool,
    /// Lo que haya puesto una app más nueva.
    #[serde(flatten)]
    otros: Map<String, Value>,
}

/// Cada una de las demás.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Linea {
    /// La vez en la que se escribió.
    v: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    nota: Option<Nota>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pendiente: Option<Pendiente>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rescatado: Option<Pendiente>,
}

impl Default for Hoja {
    fn default() -> Self {
        Self {
            vez: 0,
            siguiente: 1,
            por_recoger: true,
            notas: Vec::new(),
            pendientes: Vec::new(),
            rescatados: Vec::new(),
            por_rescatar: None,
            por_borrar: Vec::new(),
            otros: Map::new(),
        }
    }
}

/// Donde dijo algo, como mucho: lo último.
const SITIOS: usize = 6;

impl Hoja {
    /// Pone un apunte. De cada tema hay uno: sustituye al de antes, y se sigue sabiendo dónde dijo lo anterior, que hace falta para olvidarlo.
    pub fn poner(&mut self, tema: &str, dice: &str, de: Origen, cuando: &str) -> Nota {
        let i = if let Some(i) = self.notas.iter().position(|n| n.tema == tema) {
            i
        } else {
            self.notas.push(Nota {
                id: self.siguiente,
                tema: tema.to_owned(),
                ..Nota::default()
            });
            self.siguiente += 1;
            self.notas.len() - 1
        };
        let nota = &mut self.notas[i];
        let igual = nota.dice == dice && nota.de.delicado == de.delicado;
        let mut donde = std::mem::take(&mut nota.de.donde);
        let nuevos = de.donde.into_iter().filter(|d| !donde.contains(d));
        let nuevos: Vec<_> = nuevos.collect();
        if igual && nuevos.is_empty() && !nota.cuando.is_empty() {
            nota.de.donde = donde;
            return nota.clone();
        }
        donde.extend(nuevos);
        nota.de.donde = donde.split_off(donde.len().saturating_sub(SITIOS));
        nota.de.delicado = de.delicado;
        dice.clone_into(&mut nota.dice);
        cuando.clone_into(&mut nota.cuando);
        nota.pasado = false;
        nota.clone()
    }

    /// Quita uno. Dice si estaba.
    pub fn quitar(&mut self, id: i64) -> bool {
        let habia = self.notas.len();
        self.notas.retain(|n| n.id != id);
        let estaba = self.notas.len() < habia;
        if estaba && !self.por_borrar.contains(&id) {
            self.por_borrar.push(id);
        }
        estaba
    }

    /// Lo que falta por mirar de esa conversación, entero: sustituye a lo que hubiera de ella.
    pub fn dejar(&mut self, suyo: Pendiente) {
        self.pendientes.retain(|p| p.charla != suyo.charla);
        if suyo.turnos.iter().any(|(suya, _)| *suya) {
            self.pendientes.push(suyo);
        }
    }

    /// Ya se han mirado los primeros `vistos` mensajes de lo que faltaba de esa conversación. Lo que se haya añadido después, se queda.
    pub fn mirados(&mut self, charla: &str, vistos: usize) {
        for p in self.pendientes.iter_mut().filter(|p| p.charla == charla) {
            p.turnos.drain(..vistos.min(p.turnos.len()));
        }
        self.pendientes
            .retain(|p| p.turnos.iter().any(|(suya, _)| *suya));
    }

    /// Se estropeó y no se ha podido leer nada, o falta algo.
    fn perdida() -> Self {
        Self {
            por_rescatar: Some(String::new()),
            ..Self::default()
        }
    }

    /// Se han recogido de Engram los apuntes que tuviera. Si los tenía, solo puede faltar lo contado después del último.
    pub fn recogidos(&mut self, antes: usize) {
        if self.por_rescatar.is_some() && self.notas.len() > antes {
            self.por_rescatar = self.notas.iter().map(|n| n.cuando.clone()).max();
        }
    }

    /// Lo que se ha encontrado en las conversaciones. Ya no hay que buscar más.
    pub fn rescatar(&mut self, de: Vec<Pendiente>) {
        self.por_rescatar = None;
        for suyo in de {
            self.rescatados.retain(|p| p.charla != suyo.charla);
            if suyo.turnos.iter().any(|(suya, _)| *suya) {
                self.rescatados.push(suyo);
            }
        }
        self.rescatados.sort_by_key(|p| p.cuando);
    }

    /// ¿Tiene Engram todo lo que hay, y nada más?
    pub fn al_dia(&self) -> bool {
        !self.por_recoger && self.por_borrar.is_empty() && self.notas.iter().all(|n| n.pasado)
    }

    /// Engram se ha quedado sin nada: hay que dárselo todo otra vez.
    pub fn otra_vez(&mut self) {
        self.notas.iter_mut().for_each(|n| n.pasado = false);
        self.por_borrar.clear();
    }
}

/// Lo que se ha podido leer de un archivo.
#[derive(Debug, Default)]
struct Leido {
    cabecera: Option<Cabecera>,
    lineas: Vec<Linea>,
}

impl Leido {
    fn vez(&self) -> u64 {
        let de_la_cabecera = self.cabecera.as_ref().map_or(0, |c| c.vez);
        let de_las_lineas = self.lineas.iter().map(|l| l.v).max();
        de_la_cabecera.max(de_las_lineas.unwrap_or_default())
    }
}

const SUMA: usize = 16;

fn con_su_suma(linea: &impl Serialize, en: &mut Vec<u8>) -> Result<()> {
    let linea = serde_json::to_vec(linea)?;
    en.extend(&crate::hash::sha256_bytes(&linea).as_bytes()[..SUMA]);
    en.push(b' ');
    en.extend(linea);
    en.push(b'\n');
    Ok(())
}

/// Lee lo que no esté estropeado. Nada, si el archivo no está.
fn mirar(ruta: &Path) -> std::io::Result<Option<Leido>> {
    let datos = match std::fs::read(ruta) {
        Ok(datos) => datos,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut leido = Leido::default();
    let mut rotas = 0;
    for linea in datos.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        // Un disco que devuelve otra cosa no siempre lo dice.
        let bien = linea.split_at_checked(SUMA).and_then(|(suma, resto)| {
            let resto = resto.strip_prefix(b" ")?;
            (crate::hash::sha256_bytes(resto).as_bytes()[..SUMA] == *suma).then_some(resto)
        });
        let Some(bien) = bien else {
            rotas += 1;
            continue;
        };
        if let Ok(l) = serde_json::from_slice::<Linea>(bien)
            && (l.nota.is_some() || l.pendiente.is_some() || l.rescatado.is_some())
        {
            leido.lineas.push(l);
        } else if let Ok(c) = serde_json::from_slice::<Cabecera>(bien)
            && c.forma > 0
        {
            leido.cabecera = Some(c);
        }
    }
    if rotas > 0 || leido.cabecera.is_none() {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let dice = format_args!("{nombre}: {rotas} líneas estropeadas");
        undaload_sistema::diario::anotar("apuntes", dice);
    }
    Ok(Some(leido))
}

/// Junta lo que se ha podido leer. Con una cabecera buena se sabe qué tiene que haber: ni falta nada sin que conste, ni vuelve lo olvidado.
fn juntar(leidos: &[Leido]) -> Option<Hoja> {
    let nota = |id: i64| {
        let suyas = leidos.iter().flat_map(|l| &l.lineas);
        let suyas = suyas.filter(|l| l.nota.as_ref().is_some_and(|n| n.id == id));
        suyas.max_by_key(|l| l.v)?.nota.clone()
    };
    // De una conversación puede haber lo que falta por mirar y lo rescatado: son cosas distintas.
    let de_una = |charla: &str, cual: fn(&Linea) -> Option<&Pendiente>| {
        let suyos = leidos.iter().flat_map(|l| &l.lineas);
        let suyos = suyos.filter(|l| cual(l).is_some_and(|p| p.charla == charla));
        cual(suyos.max_by_key(|l| l.v)?).cloned()
    };
    let pendiente = |charla: &str| de_una(charla, |l| l.pendiente.as_ref());
    let rescatado = |charla: &str| de_una(charla, |l| l.rescatado.as_ref());
    let enteras = leidos.iter().filter_map(|l| l.cabecera.as_ref());
    let manda = enteras.filter(|c| !c.aparte).max_by_key(|c| c.vez);
    if let Some(c) = manda {
        let notas: Vec<Nota> = c.notas.iter().filter_map(|id| nota(*id)).collect();
        let suyos = c.pendientes.iter();
        let pendientes: Vec<Pendiente> = suyos.filter_map(|p| pendiente(p)).collect();
        let suyos = c.rescatados.iter();
        let rescatados: Vec<Pendiente> = suyos.filter_map(|p| rescatado(p)).collect();
        let falta = notas.len() < c.notas.len()
            || pendientes.len() < c.pendientes.len()
            || rescatados.len() < c.rescatados.len();
        return Some(Hoja {
            vez: c.vez,
            siguiente: c.siguiente,
            por_recoger: c.por_recoger || falta,
            notas,
            pendientes,
            rescatados,
            por_rescatar: if falta {
                Some(String::new())
            } else {
                c.por_rescatar.clone()
            },
            por_borrar: c.por_borrar.clone(),
            otros: c.otros.clone(),
        });
    }
    // Ninguna dice qué había: vale todo lo que se lea, y lo demás lo tendrá Engram.
    let lineas = leidos.iter().flat_map(|l| &l.lineas);
    let mut ids: Vec<i64> = lineas
        .clone()
        .filter_map(|l| Some(l.nota.as_ref()?.id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let charlas = |cual: fn(&Linea) -> Option<&Pendiente>| {
        let suyas = lineas.clone().filter_map(|l| Some(&cual(l)?.charla));
        let mut suyas: Vec<&String> = suyas.collect();
        suyas.sort_unstable();
        suyas.dedup();
        suyas
    };
    let pendientes = charlas(|l| l.pendiente.as_ref());
    let rescatados = charlas(|l| l.rescatado.as_ref());
    if ids.is_empty() && pendientes.is_empty() && rescatados.is_empty() {
        return None;
    }
    let sueltas = leidos.iter().filter_map(|l| l.cabecera.as_ref());
    let siguiente = sueltas.map(|c| c.siguiente).max().unwrap_or(1);
    Some(Hoja {
        vez: leidos.iter().map(Leido::vez).max().unwrap_or_default(),
        siguiente: siguiente.max(ids.last().map_or(1, |id| id + 1)),
        notas: ids.iter().filter_map(|id| nota(*id)).collect(),
        pendientes: pendientes.iter().filter_map(|c| pendiente(c)).collect(),
        rescatados: rescatados.iter().filter_map(|c| rescatado(c)).collect(),
        ..Hoja::perdida()
    })
}

/// Dónde está.
#[derive(Clone, Debug)]
pub(crate) struct Cuaderno {
    carpeta: PathBuf,
}

impl Cuaderno {
    pub fn en(carpeta: PathBuf) -> Self {
        Self { carpeta }
    }

    /// ¿Hay alguno? Sin él no se ha apuntado nada nunca.
    pub fn hay(&self) -> bool {
        [UNO, OTRO, APARTE]
            .iter()
            .any(|n| self.carpeta.join(n).exists())
    }

    /// Lo que hay escrito. Nada, si no hay o no se puede sacar nada de ninguno.
    ///
    /// # Errors
    /// Si no se deja leer, o lo ha escrito una app más nueva: entonces no se toca.
    pub fn leer(&self) -> Result<Option<Hoja>> {
        // Con el candado echado no hay ninguna escritura a medias: lo que quede es de una que se cortó.
        if !self.restos().is_empty() {
            let _candado = self.candado()?;
            self.recoger_restos()?;
        }
        self.lo_escrito()
    }

    fn lo_escrito(&self) -> Result<Option<Hoja>> {
        let mut leidos = Vec::new();
        let mut fallo = None;
        for nombre in [UNO, OTRO, APARTE] {
            match mirar(&self.carpeta.join(nombre)) {
                Ok(leido) => leidos.extend(leido),
                Err(e) => fallo = Some(e),
            }
        }
        let mut formas = leidos.iter().filter_map(|l| l.cabecera.as_ref());
        if formas.any(|c| c.forma > FORMA) {
            return Err("los apuntes son de una versión más nueva de Undaload".into());
        }
        match (juntar(&leidos), fallo) {
            // Que un disco no conteste no es que no haya nada: escribir encima lo perdería.
            (Some(h), Some(e)) if h.por_recoger => Err(e.into()),
            (Some(h), _) => Ok(Some(h)),
            (None, Some(e)) => Err(e.into()),
            // Está, y no se entiende nada de lo que pone.
            (None, None) if self.hay() => Ok(Some(Hoja::perdida())),
            (None, None) => Ok(None),
        }
    }

    /// Lo que dejó a medio escribir una app que se cerró de golpe.
    fn restos(&self) -> Vec<PathBuf> {
        let hay = std::fs::read_dir(&self.carpeta).into_iter().flatten();
        let hay = hay.flatten().map(|e| e.path());
        hay.filter(|r| {
            let nombre = r.file_name().unwrap_or_default().to_string_lossy();
            nombre.starts_with("cuaderno.") && nombre.ends_with(".tmp")
        })
        .collect()
    }

    /// Lo que se llegara a escribir en ellos y sea de después de lo último, se queda; y ellos se borran, que llevan dentro lo que ha contado.
    fn recoger_restos(&self) -> Result<()> {
        let restos = self.restos();
        if restos.is_empty() {
            return Ok(());
        }
        let hay = self.lo_escrito()?;
        let vez = hay.as_ref().map_or(0, |h| h.vez);
        let mut leidos = Vec::new();
        for ruta in &restos {
            leidos.extend(mirar(ruta)?);
        }
        leidos.retain(|l| l.vez() > vez);
        if !leidos.is_empty() {
            // Primero lo que se cortó, entero; si no lo estaba, lo de antes con lo que añada.
            let nuevo = juntar(&leidos).filter(|h| !h.por_recoger);
            let hoja = nuevo.unwrap_or_else(|| {
                let mut hoja = hay.unwrap_or_default();
                for l in leidos.into_iter().flat_map(|l| l.lineas) {
                    if let Some(n) = l.nota
                        && hoja.notas.iter().all(|m| m.id != n.id && m.tema != n.tema)
                    {
                        hoja.siguiente = hoja.siguiente.max(n.id + 1);
                        hoja.notas.push(n);
                    }
                    if let Some(p) = l.rescatado
                        && hoja.rescatados.iter().all(|q| q.charla != p.charla)
                    {
                        hoja.rescatados.push(p);
                    }
                    if let Some(p) = l.pendiente
                        && hoja.pendientes.iter().all(|q| q.charla != p.charla)
                    {
                        hoja.pendientes.push(p);
                    }
                }
                hoja
            });
            self.escribir(&Hoja {
                vez: hoja.vez.max(vez) + 1,
                ..hoja
            })?;
        }
        for ruta in restos {
            std::fs::remove_file(ruta)?;
        }
        Ok(())
    }

    /// Nadie más lo cambia mientras se tenga.
    fn candado(&self) -> Result<File> {
        crear_carpeta(&self.carpeta)?;
        let candado = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.carpeta.join(CANDADO))?;
        candado.lock()?;
        Ok(candado)
    }

    /// Lee, cambia y escribe, sin que nadie más lo toque entre medias. Si no se puede escribir, se queda como estaba.
    ///
    /// # Errors
    /// Si no se puede leer o escribir.
    pub fn cambiar<R>(&self, cambio: impl FnOnce(&mut Hoja) -> R) -> Result<R> {
        let _candado = self.candado()?;
        self.recoger_restos()?;
        let antes = self.lo_escrito()?;
        let mut hoja = antes.clone().unwrap_or_default();
        let sale = cambio(&mut hoja);
        if antes.as_ref() != Some(&hoja) {
            hoja.vez += 1;
            self.escribir(&hoja)?;
        }
        Ok(sale)
    }

    /// Un archivo con esas notas y esos pendientes. `al_reves`, con la cabecera al final.
    fn archivo<'a>(
        hoja: &Hoja,
        notas: impl Iterator<Item = &'a Nota>,
        aparte: bool,
        al_reves: bool,
    ) -> Result<Vec<u8>> {
        let notas: Vec<&Nota> = notas.collect();
        let mut lineas = vec![Vec::new()];
        con_su_suma(
            &Cabecera {
                forma: FORMA,
                vez: hoja.vez,
                siguiente: hoja.siguiente,
                por_recoger: hoja.por_recoger,
                por_borrar: hoja.por_borrar.clone(),
                notas: notas.iter().map(|n| n.id).collect(),
                pendientes: hoja.pendientes.iter().map(|p| p.charla.clone()).collect(),
                rescatados: hoja.rescatados.iter().map(|p| p.charla.clone()).collect(),
                por_rescatar: hoja.por_rescatar.clone(),
                aparte,
                otros: hoja.otros.clone(),
            },
            &mut lineas[0],
        )?;
        let nada = || Linea {
            v: hoja.vez,
            ..Linea::default()
        };
        let suyas = notas.into_iter().map(|n| Linea {
            nota: Some(n.clone()),
            ..nada()
        });
        let suyos = hoja.pendientes.iter().map(|p| Linea {
            pendiente: Some(p.clone()),
            ..nada()
        });
        let de_antes = hoja.rescatados.iter().map(|p| Linea {
            rescatado: Some(p.clone()),
            ..nada()
        });
        for una in suyas.chain(suyos).chain(de_antes) {
            let mut linea = Vec::new();
            con_su_suma(&una, &mut linea)?;
            lineas.push(linea);
        }
        if al_reves {
            lineas.reverse();
        }
        Ok(lineas.concat())
    }

    fn escribir(&self, hoja: &Hoja) -> Result<()> {
        let datos = Self::archivo(hoja, hoja.notas.iter(), false, false)?;
        let reserva = self.carpeta.join(RESERVA);
        let uno = self.carpeta.join(UNO);
        if let Err(e) = guardado::guardar(&uno, &datos) {
            // Con el disco lleno se suelta lo reservado, que es para esto.
            if std::fs::remove_file(&reserva).is_err() {
                return Err(e);
            }
            guardado::guardar(&uno, &datos)?;
        }
        // Desde aquí está guardado. Lo demás es por si acaso, y la próxima vez se intenta de nuevo.
        let por_si_acaso = || -> Result<()> {
            let datos = Self::archivo(hoja, hoja.notas.iter(), false, true)?;
            guardado::guardar_con(&self.carpeta.join(OTRO), &datos, Disco::EnOrden)?;
            let esperan = || hoja.notas.iter().filter(|n| !n.pasado);
            let aparte = self.carpeta.join(APARTE);
            let nada = hoja.pendientes.is_empty() && hoja.rescatados.is_empty();
            if nada && esperan().next().is_none() {
                return match std::fs::remove_file(aparte) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                    _ => Ok(()),
                };
            }
            let datos = Self::archivo(hoja, esperan(), true, false)?;
            guardado::guardar_con(&aparte, &datos, Disco::EnOrden)
        };
        if let Err(e) = por_si_acaso() {
            undaload_sistema::diario::anotar("apuntes", crate::fallos::en_frase(e));
        } else if !reserva.exists() {
            // Da igual si no se puede: es sitio para otro día, lo apuntado ya está escrito y la próxima vez se vuelve a intentar.
            let _ = guardado::guardar(&reserva, &vec![0x55; RESERVADO]);
        }
        Ok(())
    }

    /// Lo borra entero, también su copia.
    ///
    /// # Errors
    /// Si no se puede quitar.
    pub fn borrar(&self) -> Result<()> {
        // Antes se vacía: si no se dejara quitar, que al menos no diga nada.
        if self.hay() {
            let _ = self.cambiar(|h| {
                (h.notas, h.pendientes, h.por_borrar) = Default::default();
                (h.rescatados, h.por_rescatar) = Default::default();
            });
        }
        match std::fs::remove_dir_all(&self.carpeta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Solo para la persona: ni otro usuario de este Mac la abre.
pub(crate) fn crear_carpeta(carpeta: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(carpeta)?;
    Ok(())
}

/// «2026-12-29 04:49:42», en hora universal.
pub(crate) fn ahora() -> String {
    let desde = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    fecha_de(desde.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or_default()))
}

/// Lo mismo, de unos segundos Unix.
pub(crate) fn fecha_de(unix: i64) -> String {
    let (año, mes, dia) = undaload_sistema::calendario::fecha(unix.div_euclid(86_400));
    let resto = unix.rem_euclid(86_400);
    let (hora, minuto, segundo) = (resto / 3_600, resto / 60 % 60, resto % 60);
    format!("{año}-{mes:02}-{dia:02} {hora:02}:{minuto:02}:{segundo:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apuntes::Sitio;

    fn nuevo(caso: &str) -> Cuaderno {
        let dir =
            std::env::temp_dir().join(format!("undaload-cuaderno-{caso}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Cuaderno::en(dir)
    }

    fn pon(c: &Cuaderno, tema: &str, dice: &str) -> Nota {
        c.cambiar(|h| h.poner(tema, dice, Origen::default(), "2026-12-29 10:00:00"))
            .expect("se escribe")
    }

    fn temas(c: &Cuaderno) -> Vec<String> {
        let h = c.leer().expect("se lee").unwrap_or_default();
        h.notas.into_iter().map(|n| n.tema).collect()
    }

    #[test]
    fn de_cada_tema_hay_uno_y_conserva_donde_lo_dijo() {
        let c = nuevo("temas");
        let en = |charla: &str| Origen {
            donde: vec![Sitio {
                charla: charla.to_owned(),
                cuando: 7,
                dicho: "soy del Betis".to_owned(),
            }],
            delicado: false,
        };
        let uno = c.cambiar(|h| h.poner("equipo", "Es del Betis", en("a"), "x"));
        let otro = c.cambiar(|h| h.poner("equipo", "Es del Cádiz", en("b"), "y"));
        let (uno, otro) = (uno.expect("escribe"), otro.expect("escribe"));
        assert_eq!((uno.id, otro.dice.as_str()), (otro.id, "Es del Cádiz"));
        assert_eq!(otro.de.donde.len(), 2);
        assert_eq!(temas(&c).len(), 1);
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    /// Lo contado y sus apuntes cambian a la vez: nunca hay un momento en que no esté en ninguno, ni en los dos.
    #[test]
    fn lo_contado_pasa_a_apunte_de_una_vez() {
        let c = nuevo("pasa");
        let dicho = |t: &str| (true, t.to_owned());
        let suyo = |turnos| Pendiente {
            charla: "17-1".to_owned(),
            cuando: 7,
            turnos,
        };
        c.cambiar(|h| h.dejar(suyo(vec![dicho("soy del Racing")])))
            .expect("deja");
        // Mientras se miraba ha contado otra cosa.
        c.cambiar(|h| h.dejar(suyo(vec![dicho("soy del Racing"), dicho("tengo fiebre")])))
            .expect("deja");
        c.cambiar(|h| {
            h.poner("equipo", "Es del Racing", Origen::default(), "x");
            h.mirados("17-1", 1);
        })
        .expect("pasa");
        let h = c.leer().expect("se lee").expect("hay");
        assert_eq!(h.notas.len(), 1);
        assert_eq!(h.pendientes, [suyo(vec![dicho("tengo fiebre")])]);
        c.cambiar(|h| h.mirados("17-1", 5)).expect("pasa");
        assert!(
            c.leer()
                .expect("se lee")
                .expect("hay")
                .pendientes
                .is_empty()
        );
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    fn estropear(ruta: &Path, como: &str) {
        let entero = std::fs::read(ruta).expect("está");
        let medio = entero.len() / 2;
        let malo = match como {
            "cortado" => entero[..medio].to_vec(),
            "vacío" => Vec::new(),
            "un bit" => {
                let mut cambiado = entero;
                cambiado[medio] ^= 1;
                cambiado
            }
            "ceros" => vec![0; entero.len()],
            _ => return std::fs::remove_file(ruta).expect("quita"),
        };
        std::fs::write(ruta, malo).expect("estropea");
    }

    const DANOS: [&str; 5] = ["cortado", "vacío", "un bit", "ceros", "quitado"];

    /// Con cualquiera de los tres archivos estropeado no falta nada, y al escribir otra vez vuelve a estar bien.
    #[test]
    fn con_un_archivo_estropeado_no_falta_nada() {
        for (n, roto) in [UNO, OTRO, APARTE].into_iter().enumerate() {
            for dano in DANOS {
                let c = nuevo(&format!("roto-{n}"));
                pon(&c, "equipo", "Es del Betis");
                pon(&c, "lectura", "Lee en un Kobo");
                estropear(&c.carpeta.join(roto), dano);
                assert_eq!(temas(&c), ["equipo", "lectura"], "{roto} {dano}");
                pon(&c, "trabajo", "Es de noche");
                let bien = mirar(&c.carpeta.join(roto)).expect("se lee").expect("está");
                assert_eq!(bien.lineas.len(), 3, "{roto} {dano}");
                std::fs::remove_dir_all(c.carpeta).expect("limpio");
            }
        }
    }

    /// Con los dos cuadernos estropeados a la vez, lo que Engram no tenía sigue estando, y se sabe que hay que mirar en él.
    #[test]
    fn con_los_dos_estropeados_no_falta_lo_que_esperaba() {
        for uno in DANOS {
            for otro in DANOS {
                let c = nuevo("los-dos");
                for n in 0..20 {
                    pon(&c, &format!("tema {n}"), "algo");
                }
                c.cambiar(|h| h.notas.iter_mut().take(18).for_each(|n| n.pasado = true))
                    .expect("los tiene Engram");
                let suyo = Pendiente {
                    charla: "17-1".to_owned(),
                    cuando: 7,
                    turnos: vec![(true, "soy del Racing".to_owned())],
                };
                c.cambiar(|h| h.dejar(suyo.clone())).expect("deja");
                estropear(&c.carpeta.join(UNO), uno);
                estropear(&c.carpeta.join(OTRO), otro);
                let h = c.leer().expect("se lee").expect("queda algo");
                let sabe = |t: &str| h.notas.iter().any(|n| n.tema == t);
                assert!(sabe("tema 18") && sabe("tema 19"), "{uno}, {otro}");
                assert_eq!(h.pendientes, [suyo], "{uno}, {otro}");
                assert!(h.por_recoger || h.notas.len() == 20, "{uno}, {otro}");
                // Lo cortado por la mitad en uno está en la otra mitad del otro, menos la línea por donde se cortan los dos.
                if (uno, otro) == ("cortado", "cortado") {
                    assert!(h.notas.len() >= 18, "{}", h.notas.len());
                }
                // Los números de antes no se repiten.
                let nueva = pon(&c, "otra", "algo");
                assert!(nueva.id > 20, "{uno}, {otro}: {}", nueva.id);
                std::fs::remove_dir_all(c.carpeta).expect("limpio");
            }
        }
    }

    /// Con los tres estropeados se sabe que falta algo, y lo que se saque de las conversaciones se guarda como lo demás.
    #[test]
    fn si_no_se_entiende_nada_consta_que_falta() {
        let c = nuevo("perdido");
        assert!(
            c.leer().expect("se lee").is_none(),
            "no hay nada que rescatar"
        );
        pon(&c, "equipo", "Es del Betis");
        for dano in ["ceros", "vacío"] {
            for nombre in [UNO, OTRO, APARTE] {
                let ruta = c.carpeta.join(nombre);
                if ruta.exists() {
                    estropear(&ruta, dano);
                }
            }
            let h = c.leer().expect("se lee").expect("consta");
            assert_eq!(h.por_rescatar.as_deref(), Some(""), "{dano}");
        }
        let suyo = |charla: &str, cuando| Pendiente {
            charla: charla.to_owned(),
            cuando,
            turnos: vec![(true, "soy del Betis".to_owned())],
        };
        c.cambiar(|h| {
            h.dejar(suyo("a", 30));
            h.rescatar(vec![suyo("a", 20), suyo("b", 10)]);
        })
        .expect("escribe");
        estropear(&c.carpeta.join(UNO), "ceros");
        let h = c.leer().expect("se lee").expect("hay");
        assert_eq!(h.por_rescatar, None);
        assert_eq!(h.pendientes, [suyo("a", 30)]);
        assert_eq!(h.rescatados, [suyo("b", 10), suyo("a", 20)]);
        c.borrar().expect("borra");
        assert!(c.leer().expect("se lee").is_none(), "lo borrado no falta");
    }

    /// Lo que queda de una escritura cortada se recoge si es de después, y nunca se queda ahí: lleva dentro lo que ha contado.
    #[test]
    fn de_una_escritura_cortada_no_queda_nada_suelto() {
        let c = nuevo("restos");
        pon(&c, "equipo", "Es del Betis");
        let vieja = std::fs::read(c.carpeta.join(UNO)).expect("está");
        let suya = pon(&c, "su madre", "La operan de la cadera");
        let con_ella = std::fs::read(c.carpeta.join(UNO)).expect("está");
        c.cambiar(|h| h.quitar(suya.id)).expect("olvida");
        // Lo de antes de olvidarlo no vuelve.
        std::fs::write(c.carpeta.join("cuaderno.json.1.1.tmp"), &con_ella).expect("resto");
        std::fs::write(c.carpeta.join("cuaderno.copia.json.1.2.tmp"), &vieja).expect("resto");
        assert_eq!(temas(&c), ["equipo"]);
        assert!(c.restos().is_empty());
        // Una que se cortó después de escribirla entera, sí.
        let antes = std::fs::read(c.carpeta.join(UNO)).expect("está");
        pon(&c, "lectura", "Lee en un Kobo");
        let nueva = std::fs::read(c.carpeta.join(UNO)).expect("está");
        for nombre in [UNO, OTRO] {
            std::fs::write(c.carpeta.join(nombre), &antes).expect("como antes");
        }
        std::fs::remove_file(c.carpeta.join(APARTE)).expect("como antes");
        std::fs::write(c.carpeta.join("cuaderno.json.1.3.tmp"), &nueva).expect("resto");
        assert_eq!(temas(&c), ["equipo", "lectura"]);
        assert!(c.restos().is_empty());
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    /// Lo que añada una app más nueva se conserva; si lo guarda de otra manera, no se toca.
    #[test]
    fn volver_a_una_version_anterior_no_estropea_nada() {
        let c = nuevo("version");
        pon(&c, "equipo", "Es del Betis");
        let en_todos = |cambio: &dyn Fn(&mut Value)| {
            for nombre in [UNO, OTRO, APARTE] {
                let ruta = c.carpeta.join(nombre);
                let datos = std::fs::read_to_string(&ruta).expect("está");
                let mut nuevos = Vec::new();
                for linea in datos.lines() {
                    let mut v: Value = serde_json::from_str(&linea[SUMA + 1..]).expect("json");
                    cambio(&mut v);
                    con_su_suma(&v, &mut nuevos).expect("escribe");
                }
                std::fs::write(ruta, nuevos).expect("escribe");
            }
        };
        en_todos(&|v| {
            if v["forma"].is_number() {
                v["mas"] = serde_json::json!(3);
            } else {
                v["nota"]["humor"] = serde_json::json!("bueno");
            }
        });
        pon(&c, "lectura", "Lee en un Kobo");
        let dice = std::fs::read_to_string(c.carpeta.join(UNO)).expect("está");
        assert!(dice.contains("\"mas\":3") && dice.contains("\"humor\":\"bueno\""));
        en_todos(&|v| {
            if v["forma"].is_number() {
                v["forma"] = serde_json::json!(FORMA + 1);
            }
        });
        let antes = std::fs::read(c.carpeta.join(UNO)).expect("está");
        assert!(c.leer().is_err());
        assert!(c.cambiar(|h| h.notas.clear()).is_err());
        assert_eq!(std::fs::read(c.carpeta.join(UNO)).expect("está"), antes);
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    /// Dos Undaload abiertas a la vez, cada una con lo suyo.
    #[test]
    fn dos_a_la_vez_no_se_pisan() {
        let c = nuevo("dos");
        std::thread::scope(|en| {
            for quien in 0..4 {
                let c = c.clone();
                en.spawn(move || {
                    for n in 0..25 {
                        pon(&c, &format!("tema {quien}-{n}"), "algo");
                    }
                });
            }
        });
        let h = c.leer().expect("se lee").expect("hay");
        assert_eq!(h.notas.len(), 100);
        let mut ids: Vec<i64> = h.notas.iter().map(|n| n.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 100, "cada uno con su número");
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    /// Lo que se olvida no queda en ninguno de los dos, y de ello solo consta un número.
    #[test]
    fn lo_olvidado_no_queda_escrito() {
        let c = nuevo("olvida");
        let suya = pon(&c, "su madre", "La operan de la cadera");
        pon(&c, "equipo", "Es del Betis");
        assert!(c.cambiar(|h| h.quitar(suya.id)).expect("quita"));
        for archivo in std::fs::read_dir(&c.carpeta).expect("carpeta").flatten() {
            let dice = std::fs::read(archivo.path()).expect("se lee");
            let dice = String::from_utf8_lossy(&dice);
            assert!(
                !dice.contains("cadera") && !dice.contains("madre"),
                "{dice}"
            );
        }
        let h = c.leer().expect("se lee").expect("hay");
        assert_eq!((h.por_borrar, h.notas.len()), (vec![suya.id], 1));
        std::fs::remove_dir_all(c.carpeta).expect("limpio");
    }

    /// Con el disco lleno de verdad, en una imagen de 2 MB: lo reservado deja sitio para lo último que se cuenta.
    #[test]
    #[ignore = "monta un disco pequeño; lo pasa la batería de fallos"]
    fn con_el_disco_lleno_cabe_lo_que_se_cuenta() {
        let raiz = std::env::var_os("UNDALOAD_DISCO_PEQUENO").expect("UNDALOAD_DISCO_PEQUENO");
        let c = Cuaderno::en(Path::new(&raiz).join("cuaderno"));
        pon(&c, "equipo", "Es del Betis");
        let relleno = Path::new(&raiz).join("relleno");
        let mut lleno = File::create(&relleno).expect("relleno");
        while std::io::Write::write_all(&mut lleno, &[7; 4096]).is_ok() {}
        let _ = lleno.sync_all();
        pon(&c, "lectura", "Lee en un Kobo");
        assert_eq!(temas(&c), ["equipo", "lectura"]);
        std::fs::remove_file(relleno).expect("limpio");
        pon(&c, "trabajo", "Es de noche");
        assert!(c.carpeta.join(RESERVA).exists(), "vuelve a reservar");
    }

    /// Lo que hace [`matando_la_app_no_se_pierde_ni_se_repite`] desde fuera: escribe sin parar y dice lo que ya consta.
    #[test]
    #[ignore = "lo lanza la otra prueba"]
    fn escribe_hasta_que_la_maten() {
        use std::io::Write as _;
        let Some(carpeta) = std::env::var_os("UNDALOAD_CUADERNO") else {
            return;
        };
        let c = Cuaderno::en(carpeta.into());
        let desde: u64 = std::env::var("UNDALOAD_DESDE")
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or_default();
        let mut consta = File::options()
            .append(true)
            .open(std::env::var_os("UNDALOAD_CONSTA").expect("dónde"))
            .expect("abre");
        for n in desde.. {
            pon(&c, &format!("tema {n}"), &format!("dice {n}"));
            writeln!(consta, "{n}").expect("consta");
        }
    }

    /// Mil escrituras con la app muerta de golpe en momentos al azar: todo lo que constaba está, una vez y con lo suyo.
    #[test]
    fn matando_la_app_no_se_pierde_ni_se_repite() {
        let c = nuevo("mata");
        let consta = c.carpeta.with_extension("consta");
        std::fs::write(&consta, "").expect("empieza");
        let constan = || {
            let dice = std::fs::read_to_string(&consta).expect("se lee");
            dice.lines()
                .filter_map(|l| l.parse::<u64>().ok())
                .collect::<Vec<_>>()
        };
        let mut azar = std::process::id();
        let empieza = std::time::Instant::now();
        while constan().len() < 1_000 {
            assert!(empieza.elapsed().as_secs() < 300, "van {}", constan().len());
            let desde = constan().last().map_or(0, |n| n + 1);
            let mut hijo = std::process::Command::new(std::env::current_exe().expect("esta"))
                .args([
                    "--ignored",
                    "--exact",
                    "cuaderno::tests::escribe_hasta_que_la_maten",
                ])
                .env("UNDALOAD_CUADERNO", &c.carpeta)
                .env("UNDALOAD_CONSTA", &consta)
                .env("UNDALOAD_DESDE", desde.to_string())
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("arranca");
            azar = azar.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            std::thread::sleep(std::time::Duration::from_millis(
                60 + u64::from(azar >> 16) % 900,
            ));
            hijo.kill().expect("mata");
            hijo.wait().expect("acaba");
            let h = c.leer().expect("se lee").unwrap_or_default();
            for n in constan() {
                let suyas = h.notas.iter().filter(|x| x.tema == format!("tema {n}"));
                let suyas: Vec<_> = suyas.map(|x| x.dice.clone()).collect();
                assert_eq!(suyas, [format!("dice {n}")], "tema {n}");
            }
        }
        std::fs::remove_dir_all(&c.carpeta).expect("limpio");
        std::fs::remove_file(consta).expect("limpio");
    }
}
