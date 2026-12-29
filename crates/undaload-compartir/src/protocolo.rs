//! Lo que se dicen quien da y quien recibe, por un flujo que ya va cifrado y del que se sabe a quién llega.
//!
//! Al abrir: [`SALUDO`], la ficha y quién la trae; se contesta un byte. Después, peticiones: dos bytes de largo y un JSON. Se
//! contesta en orden: un byte con el [`Codigo`], cuatro de largo y lo pedido. No viaja ninguna ruta de quien da:
//! se pide por número.

use std::io;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::time::timeout;

/// Con lo que empieza cada conexión.
pub const SALUDO: &[u8; 8] = b"UNDACAR1";

/// Lo que ocupa una petición como mucho.
pub const MAX_PETICION: usize = 512;

/// Lo que se pide de un archivo de una vez.
pub const TROZO: u32 = 1 << 20;

/// Archivos por página del catálogo.
pub const POR_PAGINA: usize = 4_000;

/// Una página, comprimida y abierta.
pub const MAX_PAGINA: usize = 2 << 20;
pub const MAX_PAGINA_ABIERTA: usize = 16 << 20;

/// Lo que se puede pedir.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "q", rename_all = "lowercase", deny_unknown_fields)]
pub enum Peticion {
    /// Cómo se llama la carpeta y cuánto hay.
    Hola,
    /// Los archivos con número `desde` o mayor. `version`, la de la primera página; cero, la que haya.
    Catalogo { desde: u32, version: u64 },
    /// Un trozo de un archivo, si sigue siendo el del sello.
    Trozo {
        id: u32,
        sello: u64,
        desde: u64,
        largo: u32,
    },
    /// Ya lo tengo todo y guardado. Una invitación de un solo uso se acaba aquí.
    Hecho,
}

/// Cómo ha ido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Codigo {
    Bien = 0,
    /// La invitación no vale o ya no vale.
    NoEntra = 1,
    /// Lo pedido ya no está o no es igual.
    Cambiado = 2,
    /// La petición no se entiende.
    Mal = 3,
    /// Ahora no: está en pausa o hay demasiadas conexiones.
    AhoraNo = 4,
}

impl Codigo {
    fn de(byte: u8) -> Option<Self> {
        [
            Self::Bien,
            Self::NoEntra,
            Self::Cambiado,
            Self::Mal,
            Self::AhoraNo,
        ]
        .into_iter()
        .find(|c| *c as u8 == byte)
    }
}

/// La carpeta, contada a quien entra.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hola {
    pub nombre: String,
    pub cuantos: u64,
    pub bytes: u64,
    /// Hasta cuándo vale la invitación, en segundos de Unix.
    pub caduca: Option<u64>,
    /// Solo se puede bajar una vez.
    #[serde(default)]
    pub una_vez: bool,
}

/// Número, nombre, tamaño y sello.
pub type Ficha = (u32, String, u64, u64);

/// Un trozo del catálogo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pagina {
    pub version: u64,
    pub piezas: Vec<Ficha>,
    /// Desde dónde pedir la siguiente.
    pub sigue: Option<u32>,
}

fn raro(que: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, que)
}

/// # Errors
/// Si no cabe o no se puede enviar.
pub async fn pedir<F: AsyncWrite + Unpin>(flujo: &mut F, que: &Peticion) -> io::Result<()> {
    let texto = serde_json::to_vec(que)?;
    let largo = u16::try_from(texto.len())
        .ok()
        .filter(|l| usize::from(*l) <= MAX_PETICION)
        .ok_or_else(|| raro("la petición es demasiado larga"))?;
    let mut todo = Vec::with_capacity(2 + texto.len());
    todo.extend(largo.to_be_bytes());
    todo.extend(texto);
    flujo.write_all(&todo).await
}

/// La siguiente petición; `None` si han cerrado.
///
/// # Errors
/// Si no se entiende o se corta a la mitad.
pub async fn leer_peticion<F: AsyncRead + Unpin>(flujo: &mut F) -> io::Result<Option<Peticion>> {
    let mut largo = [0; 2];
    match flujo.read_exact(&mut largo).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let largo = usize::from(u16::from_be_bytes(largo));
    if largo == 0 || largo > MAX_PETICION {
        return Err(raro("una petición de un largo imposible"));
    }
    let mut texto = vec![0; largo];
    flujo.read_exact(&mut texto).await?;
    Ok(Some(serde_json::from_slice(&texto)?))
}

/// La cabecera de una respuesta.
pub(crate) fn cabecera(codigo: Codigo, largo: usize) -> [u8; 5] {
    let l = u32::try_from(largo)
        .expect("ninguna respuesta pasa de 4 GiB")
        .to_be_bytes();
    [codigo as u8, l[0], l[1], l[2], l[3]]
}

/// Lo que se deja callar a quien está contestando. Con un límite muy bajo llega a sorbos, pero llega: un
/// circuito que no da nada en este rato está atascado, y se acaba antes por otro.
const SIN_NADA: Duration = Duration::from_secs(45);

/// Lee una respuesta que no puede pasar de `maximo`.
///
/// # Errors
/// Si no se entiende, mide más, se corta o se queda parada.
pub async fn leer_respuesta<F: AsyncRead + Unpin>(
    flujo: &mut F,
    maximo: usize,
) -> io::Result<(Codigo, Vec<u8>)> {
    let atascado = |_| io::Error::from(io::ErrorKind::TimedOut);
    let mut c = [0; 5];
    timeout(SIN_NADA, flujo.read_exact(&mut c))
        .await
        .map_err(atascado)??;
    let codigo = Codigo::de(c[0]).ok_or_else(|| raro("una respuesta que no se entiende"))?;
    let largo = u32::from_be_bytes([c[1], c[2], c[3], c[4]]) as usize;
    if largo > maximo {
        return Err(raro("una respuesta más larga de lo pedido"));
    }
    let mut datos = vec![0; largo];
    let mut van = 0;
    while van < largo {
        match timeout(SIN_NADA, flujo.read(&mut datos[van..]))
            .await
            .map_err(atascado)??
        {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => van += n,
        }
    }
    Ok((codigo, datos))
}

/// Un byte con el que se contesta al saludo.
///
/// # Errors
/// Si no se entiende o se corta.
pub(crate) async fn leer_entrada<F: AsyncRead + Unpin>(flujo: &mut F) -> io::Result<Codigo> {
    Codigo::de(flujo.read_u8().await?).ok_or_else(|| raro("no es una carpeta de Undaload"))
}

/// Comprime una página.
pub(crate) fn cerrar_pagina(pagina: &Pagina) -> io::Result<Vec<u8>> {
    use flate2::{Compression, write::DeflateEncoder};
    let mut dentro = DeflateEncoder::new(Vec::new(), Compression::fast());
    serde_json::to_writer(&mut dentro, pagina)?;
    dentro.finish()
}

/// Abre una página sin fiarse de lo que ocupará.
pub(crate) fn abrir_pagina(datos: &[u8]) -> io::Result<Pagina> {
    use std::io::Read as _;
    let mut texto = Vec::new();
    flate2::read::DeflateDecoder::new(datos)
        .take(MAX_PAGINA_ABIERTA as u64 + 1)
        .read_to_end(&mut texto)?;
    if texto.len() > MAX_PAGINA_ABIERTA {
        return Err(raro("una página del catálogo demasiado grande"));
    }
    Ok(serde_json::from_slice(&texto)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn las_peticiones_van_y_vuelven_y_las_raras_no_pasan() {
        let una = Peticion::Trozo {
            id: 3,
            sello: 1 << 52,
            desde: 1 << 40,
            largo: TROZO,
        };
        let mut b = Vec::new();
        pedir(&mut b, &una).await.unwrap();
        assert_eq!(leer_peticion(&mut b.as_slice()).await.unwrap(), Some(una));
        assert_eq!(leer_peticion(&mut [].as_slice()).await.unwrap(), None);
        for mala in [
            &b"\0\0"[..],
            b"\xff\xff{}",
            b"\0\x02{}",
            b"\0\x08{\"q\":1}x",
            b"\0\x10{\"q\":\"hola\"",
            br#"
{"q":"trozo","id":-1,"sello":0,"desde":0,"largo":1}"#,
        ] {
            assert!(leer_peticion(&mut &mala[..]).await.is_err(), "{mala:?}");
        }
    }

    #[test]
    fn una_bomba_no_se_abre() {
        use flate2::{Compression, write::DeflateEncoder};
        use std::io::Write as _;
        let mut dentro = DeflateEncoder::new(Vec::new(), Compression::best());
        for _ in 0..64 {
            dentro.write_all(&vec![b' '; 1 << 20]).unwrap();
        }
        let bomba = dentro.finish().unwrap();
        assert!(bomba.len() < 100_000);
        assert!(abrir_pagina(&bomba).is_err());
    }
}
