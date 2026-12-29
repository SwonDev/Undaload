//! Los archivos `.met` de eMule y aMule: lo que baja, lo que conoce y con quién está en deuda.
//!
//! Vienen de otro programa y pueden estar dañados o hechos a propósito, y lo que sale de aquí lo lee
//! `amuled`, que está en C++. Por eso no se copia nada tal cual: se lee con topes y se vuelve a escribir
//! solo lo que se entiende.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::compartir::{ED2K_TAMANO_BLOQUE, Md4};

/// Lo que ocupa cada trozo con huella propia.
pub(super) const TROZO: u64 = ED2K_TAMANO_BLOQUE as u64;
/// El archivo más grande que admite la red.
const TAMANO_MAXIMO: u64 = 256 << 30;
const MAX_ETIQUETAS: u32 = 100_000;
const MAX_CONOCIDOS: usize = 1_000_000;
const MAX_CLIENTES: usize = 1_000_000;
const MAX_NOMBRE: usize = 240;

const NOMBRE: u8 = 0x01;
const TAMANO: u8 = 0x02;
const HUECO_DESDE: u8 = 0x09;
const HUECO_HASTA: u8 = 0x0A;
const ESTADO: u8 = 0x14;
const HUELLA_AICH: u8 = 0x27;
/// Números que se conservan de una descarga: visto por última vez entero, lo transferido, las prioridades, el
/// tiempo que lleva y lo que se ha subido. La categoría no: allí es otra carpeta. Los trozos dañados tampoco:
/// se comprueban aquí.
const SE_CONSERVAN: [u8; 12] = [
    0x05, 0x08, 0x13, 0x17, 0x18, 0x19, 0x23, 0x50, 0x51, 0x52, 0x54, 0x55,
];

const DE_DESCARGA: u8 = 0xE0;
const DE_DESCARGA_GRANDE: u8 = 0xE2;
const DE_CONOCIDOS: [u8; 2] = [0x0E, 0x0F];
const DE_CLIENTES: u8 = 0x12;
/// Lo que ocupa un cliente en `clients.met`.
const CLIENTE: usize = 119;
const MARCA_UTF8: &[u8] = b"\xEF\xBB\xBF";

pub(super) type Huella = [u8; 16];

/// Un archivo que no se puede leer entero y bien. No hace falta saber por dónde.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mal {
    Danado,
    /// De eDonkey, anterior a eMule.
    Antiguo,
}

type Leido<T> = Result<T, Mal>;

struct Lee<'a> {
    b: &'a [u8],
    va: usize,
}

impl<'a> Lee<'a> {
    fn de(b: &'a [u8]) -> Self {
        Self { b, va: 0 }
    }

    fn coger(&mut self, cuantos: usize) -> Leido<&'a [u8]> {
        let fin = self.va.checked_add(cuantos).ok_or(Mal::Danado)?;
        let suyo = self.b.get(self.va..fin).ok_or(Mal::Danado)?;
        self.va = fin;
        Ok(suyo)
    }

    fn fijo<const N: usize>(&mut self) -> Leido<[u8; N]> {
        self.coger(N)?.try_into().map_err(|_| Mal::Danado)
    }

    fn u8(&mut self) -> Leido<u8> {
        Ok(self.fijo::<1>()?[0])
    }

    fn u16(&mut self) -> Leido<u16> {
        self.fijo().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Leido<u32> {
        self.fijo().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Leido<u64> {
        self.fijo().map(u64::from_le_bytes)
    }

    /// La huella de un archivo y las de sus trozos.
    fn huellas(&mut self) -> Leido<(Huella, Vec<Huella>)> {
        let suya = self.fijo()?;
        let cuantas = usize::from(self.u16()?);
        let b = self.coger(cuantas * 16)?;
        Ok((suya, b.as_chunks::<16>().0.to_vec()))
    }

    fn etiqueta(&mut self) -> Leido<Etiqueta<'a>> {
        let mut tipo = self.u8()?;
        let nombre = if tipo & 0x80 != 0 {
            tipo &= 0x7F;
            self.coger(1)?
        } else {
            let largo = usize::from(self.u16()?);
            self.coger(largo)?
        };
        let valor = match tipo {
            0x02 => {
                let largo = usize::from(self.u16()?);
                Valor::Texto(self.coger(largo)?)
            }
            0x03 => Valor::Numero(self.u32()?.into()),
            0x08 => Valor::Numero(self.u16()?.into()),
            0x09 => Valor::Numero(self.u8()?.into()),
            0x0B => Valor::Numero(self.u64()?),
            0x11..=0x20 => Valor::Texto(self.coger(usize::from(tipo - 0x10))?),
            0x01 => self.salta(16)?,
            0x04 => self.salta(4)?,
            0x05 => self.salta(1)?,
            0x06 => {
                let largo = usize::from(self.u16()?);
                self.salta(largo / 8 + 1)?
            }
            0x07 => {
                let largo = self.u32()?;
                self.salta(largo as usize)?
            }
            0x0A => {
                let largo = self.u8()?;
                self.salta(largo.into())?
            }
            // No se sabe dónde acaba: lo que venga detrás tampoco se puede leer.
            _ => return Err(Mal::Danado),
        };
        Ok(Etiqueta { nombre, valor })
    }

    fn salta(&mut self, cuantos: usize) -> Leido<Valor<'a>> {
        self.coger(cuantos).map(|_| Valor::Otro)
    }
}

enum Valor<'a> {
    Numero(u64),
    Texto(&'a [u8]),
    Otro,
}

struct Etiqueta<'a> {
    nombre: &'a [u8],
    valor: Valor<'a>,
}

fn md4(b: &[u8]) -> Huella {
    let mut suma = Md4::nuevo();
    suma.actualizar(b);
    suma.finalizar()
}

/// El nombre con el que se guarda: sin carpetas ni signos que no se ven. aMule lo usa al terminar.
fn nombre_limpio(crudo: &[u8]) -> String {
    let texto = crudo.strip_prefix(MARCA_UTF8).unwrap_or(crudo);
    let texto = match std::str::from_utf8(texto) {
        Ok(t) => t.to_owned(),
        // De antes de que se escribieran en UTF-8.
        Err(_) => texto.iter().map(|b| char::from(*b)).collect(),
    };
    let mut limpio: String = texto
        .chars()
        .filter(|c| !c.is_control() && !undaload_sistema::letras::cambia_el_sentido(*c))
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect();
    limpio.truncate(limpio.floor_char_boundary(MAX_NOMBRE));
    // Con un punto delante no se vería en el Finder, y «..» es otra carpeta.
    limpio.trim().trim_start_matches('.').trim().to_owned()
}

/// Lo que dice de una descarga su `.part.met`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DePartes {
    /// La del `.part` cuando se escribió, en segundos Unix.
    pub fecha: u32,
    pub huella: Huella,
    /// Las de sus trozos, si las trae y casan con la suya.
    pub trozos: Vec<Huella>,
    pub nombre: String,
    pub tamano: u64,
    pub parada: bool,
    /// Lo que falta, de menor a mayor y sin pisarse; el final no entra.
    pub huecos: Vec<(u64, u64)>,
    numeros: Vec<(u8, u64)>,
    aich: Option<Vec<u8>>,
}

impl DePartes {
    pub(super) fn leer(b: &[u8]) -> Leido<Self> {
        let mut l = Lee::de(b);
        let version = l.u8()?;
        if version == 0xE1 || (version == DE_DESCARGA && b.get(24..28) == Some(&[0, 0, 2, 1])) {
            return Err(Mal::Antiguo);
        }
        if ![DE_DESCARGA, DE_DESCARGA_GRANDE].contains(&version) {
            return Err(Mal::Danado);
        }
        let fecha = l.u32()?;
        let (huella, trozos) = l.huellas()?;
        let cuantas = l.u32()?;
        if cuantas > MAX_ETIQUETAS {
            return Err(Mal::Danado);
        }
        let mut suya = Self {
            fecha,
            huella,
            trozos,
            nombre: String::new(),
            tamano: 0,
            parada: false,
            huecos: Vec::new(),
            numeros: Vec::new(),
            aich: None,
        };
        let mut en_utf8 = false;
        let mut huecos: BTreeMap<u32, (Option<u64>, Option<u64>)> = BTreeMap::new();
        for _ in 0..cuantas {
            let e = l.etiqueta()?;
            match (e.nombre, e.valor) {
                (&[NOMBRE], Valor::Texto(t)) if !en_utf8 => {
                    en_utf8 = t.starts_with(MARCA_UTF8);
                    suya.nombre = nombre_limpio(t);
                }
                (&[TAMANO], Valor::Numero(n)) => suya.tamano = n,
                (&[ESTADO], Valor::Numero(n)) => suya.parada = n == 1,
                (&[HUELLA_AICH], Valor::Texto(t))
                    if t.len() == 32 && t.iter().all(u8::is_ascii_alphanumeric) =>
                {
                    suya.aich = Some(t.to_vec());
                }
                (&[cual], Valor::Numero(n)) if SE_CONSERVAN.contains(&cual) => {
                    suya.numeros.push((cual, n));
                }
                ([cual @ (HUECO_DESDE | HUECO_HASTA), numero @ ..], Valor::Numero(n))
                    if !numero.is_empty() =>
                {
                    let numero = std::str::from_utf8(numero).ok();
                    let numero = numero.and_then(|t| t.parse().ok()).ok_or(Mal::Danado)?;
                    let hueco = huecos.entry(numero).or_default();
                    if *cual == HUECO_DESDE {
                        hueco.0 = Some(n);
                    } else {
                        hueco.1 = Some(n);
                    }
                }
                _ => {}
            }
        }
        if suya.tamano == 0 || suya.tamano > TAMANO_MAXIMO || suya.huella == [0; 16] {
            return Err(Mal::Danado);
        }
        for hueco in huecos.into_values() {
            // Con uno a medias se daría por bajado lo que falta.
            let (Some(de), Some(a)) = hueco else {
                return Err(Mal::Danado);
            };
            suya.huecos.push((de.min(suya.tamano), a.min(suya.tamano)));
        }
        suya.juntar_huecos();
        if !suya.trozos_buenos() {
            suya.trozos.clear();
        }
        Ok(suya)
    }

    /// ¿Son las de este archivo? Un múltiplo exacto lleva una más, la de un trozo vacío.
    fn trozos_buenos(&self) -> bool {
        if self.tamano < TROZO {
            return self.trozos.len() <= 1 && self.trozos.first().is_none_or(|h| *h == self.huella);
        }
        self.trozos.len() as u64 == self.tamano / TROZO + 1
            && md4(self.trozos.as_flattened()) == self.huella
    }

    /// Apunta que de ahí a ahí no está.
    pub(super) fn falta(&mut self, de: u64, a: u64) {
        self.huecos.push((de.min(self.tamano), a.min(self.tamano)));
        self.juntar_huecos();
    }

    /// De una vez: una ficha puede traer decenas de miles, y juntarlos uno a uno llevaría minutos.
    fn juntar_huecos(&mut self) {
        self.huecos.retain(|(de, a)| de < a);
        self.huecos.sort_unstable();
        let mut juntos: Vec<(u64, u64)> = Vec::with_capacity(self.huecos.len());
        for (de, a) in self.huecos.drain(..) {
            match juntos.last_mut() {
                Some(antes) if de <= antes.1 => antes.1 = antes.1.max(a),
                _ => juntos.push((de, a)),
            }
        }
        self.huecos = juntos;
    }

    pub(super) fn en_disco(&self) -> u64 {
        self.tamano - self.huecos.iter().map(|(de, a)| a - de).sum::<u64>()
    }

    /// Los trozos que están enteros, con la huella que han de tener. Nada si no se sabe cuál es.
    pub(super) fn enteros(&self) -> Vec<(u64, u64, Huella)> {
        let huella = |i: usize| {
            if self.tamano < TROZO {
                Some(self.huella)
            } else {
                self.trozos.get(i).copied()
            }
        };
        (0..self.tamano.div_ceil(TROZO))
            .filter_map(|i| {
                let (de, a) = (i * TROZO, ((i + 1) * TROZO).min(self.tamano));
                // Van en orden y sin pisarse: el primero que acaba más allá es el único que puede tocarlo.
                let primero = self.huecos.partition_point(|h| h.1 <= de);
                let esta = self.huecos.get(primero).is_none_or(|h| h.0 >= a);
                Some((de, a, huella(i as usize).filter(|_| esta)?))
            })
            .collect()
    }

    /// Un `.part.met` nuevo con lo que se ha entendido.
    pub(super) fn escribir(&self) -> Vec<u8> {
        let grande = self.tamano > u32::MAX.into();
        let mut b = vec![if grande {
            DE_DESCARGA_GRANDE
        } else {
            DE_DESCARGA
        }];
        b.extend(self.fecha.to_le_bytes());
        b.extend(self.huella);
        b.extend((self.trozos.len() as u16).to_le_bytes());
        b.extend(self.trozos.as_flattened());
        let cuantas = 3 + self.numeros.len() + usize::from(self.aich.is_some());
        b.extend(((cuantas + self.huecos.len() * 2) as u32).to_le_bytes());
        let mut nombre = MARCA_UTF8.to_vec();
        nombre.extend(self.nombre.as_bytes());
        texto(&mut b, NOMBRE, &nombre);
        numero(&mut b, &[TAMANO], self.tamano, grande);
        numero(&mut b, &[ESTADO], self.parada.into(), false);
        for (cual, n) in &self.numeros {
            numero(&mut b, &[*cual], *n, *n > u32::MAX.into());
        }
        if let Some(aich) = &self.aich {
            texto(&mut b, HUELLA_AICH, aich);
        }
        for (i, (de, a)) in self.huecos.iter().enumerate() {
            for (cual, n) in [(HUECO_DESDE, de), (HUECO_HASTA, a)] {
                let mut nombre = vec![cual];
                nombre.extend(i.to_string().bytes());
                numero(&mut b, &nombre, *n, grande);
            }
        }
        b
    }
}

fn texto(b: &mut Vec<u8>, cual: u8, dice: &[u8]) {
    b.extend([0x02, 1, 0, cual]);
    b.extend((dice.len() as u16).to_le_bytes());
    b.extend(dice);
}

fn numero(b: &mut Vec<u8>, nombre: &[u8], n: u64, largo: bool) {
    b.push(if largo { 0x0B } else { 0x03 });
    b.extend((nombre.len() as u16).to_le_bytes());
    b.extend(nombre);
    if largo {
        b.extend(n.to_le_bytes());
    } else {
        b.extend((n as u32).to_le_bytes());
    }
}

/// Lo que recuerda de los archivos que ha tenido. Cada uno, tal cual y comprobado que se entiende.
#[derive(Debug, Default)]
pub(super) struct Conocidos<'a>(Vec<(Huella, &'a [u8])>);

impl<'a> Conocidos<'a> {
    pub(super) fn leer(b: &'a [u8]) -> Leido<Self> {
        let mut l = Lee::de(b);
        if !DE_CONOCIDOS.contains(&l.u8()?) {
            return Err(Mal::Danado);
        }
        let cuantos = l.u32()? as usize;
        if cuantos > MAX_CONOCIDOS {
            return Err(Mal::Danado);
        }
        let mut todos = Vec::new();
        for _ in 0..cuantos {
            let desde = l.va;
            l.u32()?;
            let (huella, _) = l.huellas()?;
            let etiquetas = l.u32()?;
            if etiquetas > MAX_ETIQUETAS {
                return Err(Mal::Danado);
            }
            for _ in 0..etiquetas {
                l.etiqueta()?;
            }
            todos.push((huella, &b[desde..l.va]));
        }
        Ok(Self(todos))
    }

    pub(super) fn cuantos(&self) -> usize {
        self.0.len()
    }

    /// Con los de `otros` que aquí no estén.
    pub(super) fn con(&self, otros: &Self) -> Vec<u8> {
        let propios: HashSet<&Huella> = self.0.iter().map(|(h, _)| h).collect();
        let nuevos = otros.0.iter().filter(|(h, _)| !propios.contains(h));
        let todos: Vec<&[u8]> = self.0.iter().chain(nuevos).map(|(_, b)| *b).collect();
        let mut b = vec![DE_CONOCIDOS[1]];
        b.extend((todos.len() as u32).to_le_bytes());
        b.extend(todos.concat());
        b
    }
}

/// Lo que se ha dado y recibido de cada persona, con la clave que demuestra que es ella.
#[derive(Clone, Debug, PartialEq)]
struct Cliente {
    quien: Huella,
    subido: u64,
    bajado: u64,
    visto: u32,
    /// El hueco reservado, lo que mide su clave y la clave.
    clave: [u8; 83],
}

/// `clients.met`.
#[derive(Debug, Default)]
pub(super) struct Clientes {
    todos: Vec<Cliente>,
    /// Lo que las versiones nuevas escriben detrás.
    cola: Vec<u8>,
}

impl Clientes {
    pub(super) fn leer(b: &[u8]) -> Leido<Self> {
        let mut l = Lee::de(b);
        if l.u8()? != DE_CLIENTES {
            return Err(Mal::Danado);
        }
        let cuantos = l.u32()? as usize;
        if cuantos > MAX_CLIENTES || cuantos * CLIENTE > b.len() {
            return Err(Mal::Danado);
        }
        let mut todos = Vec::with_capacity(cuantos);
        for _ in 0..cuantos {
            let quien = l.fijo()?;
            let (sube, baja, visto) = (l.u32()?, l.u32()?, l.u32()?);
            let (sube_alto, baja_alto) = (l.u32()?, l.u32()?);
            let clave: [u8; 83] = l.fijo()?;
            // Con una clave más larga de lo que cabe, aMule descarta el archivo entero.
            if clave[2] > 80 {
                return Err(Mal::Danado);
            }
            todos.push(Cliente {
                quien,
                subido: u64::from(sube_alto) << 32 | u64::from(sube),
                bajado: u64::from(baja_alto) << 32 | u64::from(baja),
                visto,
                clave,
            });
        }
        Ok(Self {
            todos,
            cola: b[l.va..].to_vec(),
        })
    }

    pub(super) fn cuantos(&self) -> usize {
        self.todos.len()
    }

    /// Junta los de los dos. De quien está en ambos se queda lo mayor, y no la suma: así, traerlo dos veces no
    /// le da a nadie el doble. Si las claves no casan, uno de los dos no era él, y vale el visto más tarde.
    pub(super) fn con(&self, otros: &Self) -> Vec<u8> {
        let mut todos = self.todos.clone();
        let puesto: HashMap<Huella, usize> = todos
            .iter()
            .enumerate()
            .map(|(i, c)| (c.quien, i))
            .collect();
        for otro in &otros.todos {
            let Some(mio) = puesto.get(&otro.quien).map(|i| &mut todos[*i]) else {
                todos.push(otro.clone());
                continue;
            };
            if mio.clave == otro.clave {
                mio.subido = mio.subido.max(otro.subido);
                mio.bajado = mio.bajado.max(otro.bajado);
                mio.visto = mio.visto.max(otro.visto);
            } else if otro.visto > mio.visto {
                *mio = otro.clone();
            }
        }
        let mut b = vec![DE_CLIENTES];
        b.extend((todos.len() as u32).to_le_bytes());
        for c in &todos {
            b.extend(c.quien);
            b.extend((c.subido as u32).to_le_bytes());
            b.extend((c.bajado as u32).to_le_bytes());
            b.extend(c.visto.to_le_bytes());
            b.extend(((c.subido >> 32) as u32).to_le_bytes());
            b.extend(((c.bajado >> 32) as u32).to_le_bytes());
            b.extend(c.clave);
        }
        b.extend(&self.cola);
        b
    }
}
