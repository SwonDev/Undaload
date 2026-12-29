//! La música que va escrita. La de consolas y los módulos los toca `undaload-melodia`; un MIDI necesita instrumentos, y
//! los pone el sintetizador de macOS con su propio banco, que se queda donde está. A él solo le llegan notas ya leídas y
//! comprobadas, nunca el archivo.

use std::ffi::c_void;
use std::fs::File;
use std::io::BufWriter;
use std::ptr;

use undaload_melodia::{self as melodia, Clase, Falla, Maquina, Partitura, Suceso};

use super::Paro;
use crate::mensajes::Fallo;

const RITMO: u32 = 44_100;
/// Lo que se le pide de una vez al sintetizador.
const TANDA: u32 = 512;

pub(super) fn en_claro(f: Falla) -> Fallo {
    match f {
        Falla::NoEs => Fallo::Desconocido,
        Falla::Danado => Fallo::Danado,
        Falla::Demasiado => Fallo::Demasiado,
        Falla::Vacio => Fallo::Mudo,
        Falla::SinChip => Fallo::SinChip,
        Falla::FaltaVecino => Fallo::FaltaOtro,
    }
}

/// Toca la pista `cual`, deja en `destino` lo que suena y dice cuántos segundos dura.
pub(super) fn tocar(
    b: &[u8],
    nombre: &str,
    vecinos: melodia::Vecinos<'_>,
    cual: usize,
    destino: &File,
    paro: &Paro,
) -> Result<f64, Fallo> {
    let seguir = || paro.seguir().is_ok();
    let sale = BufWriter::with_capacity(256 << 10, destino);
    let hecho = if melodia::que_es(&b[..b.len().min(4096)], nombre) == Some(Clase::Midi) {
        let partitura = Partitura::leer(b).map_err(en_claro)?;
        let cartel = partitura.cartel();
        let mut orquesta = Orquesta::nueva(partitura.sucesos).ok_or(Fallo::SinSoporte)?;
        melodia::grabar(&mut orquesta, &cartel, cual, sale, &seguir)
    } else {
        melodia::tocar(b, nombre, vecinos, cual, sale, &seguir)
    };
    hecho.map_err(|f| paro.seguir().err().unwrap_or_else(|| en_claro(f)))
}

type Estado = i32;

#[repr(C)]
struct Descripcion {
    tipo: u32,
    subtipo: u32,
    fabricante: u32,
    marcas: u32,
    mascara: u32,
}

/// `AudioStreamBasicDescription`.
#[repr(C)]
struct FormatoDeAudio {
    ritmo: f64,
    clase: u32,
    marcas: u32,
    bytes_por_paquete: u32,
    cuadros_por_paquete: u32,
    bytes_por_cuadro: u32,
    canales: u32,
    bits: u32,
    reservado: u32,
}

/// `AudioTimeStamp`. Solo se usa la cuenta de muestras.
#[repr(C)]
struct Hora {
    muestra: f64,
    del_mac: u64,
    escala: f64,
    palabra: u64,
    smpte: [u32; 6],
    marcas: u32,
    reservado: u32,
}

#[repr(C)]
struct Bufer {
    canales: u32,
    bytes: u32,
    datos: *mut c_void,
}

/// `AudioBufferList`, con sitio para los dos canales.
#[repr(C)]
struct Buferes {
    cuantos: u32,
    dos: [Bufer; 2],
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioComponentFindNext(tras: *mut c_void, que: *const Descripcion) -> *mut c_void;
    fn AudioComponentInstanceNew(componente: *mut c_void, sale: *mut *mut c_void) -> Estado;
    fn AudioComponentInstanceDispose(unidad: *mut c_void) -> Estado;
    fn AudioUnitInitialize(unidad: *mut c_void) -> Estado;
    fn AudioUnitSetProperty(
        unidad: *mut c_void,
        cual: u32,
        ambito: u32,
        elemento: u32,
        datos: *const c_void,
        mide: u32,
    ) -> Estado;
    fn AudioUnitRender(
        unidad: *mut c_void,
        marcas: *mut u32,
        hora: *const Hora,
        salida: u32,
        cuadros: u32,
        datos: *mut Buferes,
    ) -> Estado;
    fn MusicDeviceMIDIEvent(
        unidad: *mut c_void,
        estado: u32,
        uno: u32,
        dos: u32,
        cuadro: u32,
    ) -> Estado;
}

/// El sintetizador de macOS, sin altavoz: se le pide lo que suena a trozos.
struct Orquesta {
    unidad: *mut c_void,
    sucesos: Vec<Suceso>,
    /// El siguiente que le toca.
    sigue: usize,
    /// Muestras que lleva.
    van: u64,
    lados: [Vec<f32>; 2],
    /// Lo que queda por entregar de lo último que tocó.
    queda: usize,
    /// Cuánto se baja para que no sature.
    techo: f32,
}

impl Orquesta {
    fn nueva(sucesos: Vec<Suceso>) -> Option<Self> {
        let que = Descripcion {
            tipo: u32::from_be_bytes(*b"aumu"),
            subtipo: u32::from_be_bytes(*b"dls "),
            fabricante: u32::from_be_bytes(*b"appl"),
            marcas: 0,
            mascara: 0,
        };
        let mut unidad = ptr::null_mut();
        // SAFETY: la descripción vive durante la llamada, y de un componente nulo no se saca nada.
        let hay = unsafe {
            let c = AudioComponentFindNext(ptr::null_mut(), &raw const que);
            !c.is_null() && AudioComponentInstanceNew(c, &raw mut unidad) == 0
        };
        if !hay || unidad.is_null() {
            return None;
        }
        // Desde aquí, si algo falla la cierra `Drop`.
        let o = Self {
            unidad,
            sucesos,
            sigue: 0,
            van: 0,
            lados: [vec![0.0; TANDA as usize], vec![0.0; TANDA as usize]],
            queda: 0,
            techo: 0.9,
        };
        let formato = FormatoDeAudio {
            ritmo: f64::from(RITMO),
            clase: u32::from_be_bytes(*b"lpcm"),
            // En coma flotante, seguido y cada canal por su lado.
            marcas: 1 | 8 | 32,
            bytes_por_paquete: 4,
            cuadros_por_paquete: 1,
            bytes_por_cuadro: 4,
            canales: 2,
            bits: 32,
            reservado: 0,
        };
        let (sin_prisa, tanda) = (1_u32, TANDA);
        const FORMATO: u32 = 8;
        const CUADROS: u32 = 14;
        const SIN_ALTAVOZ: u32 = 37;
        const SALIDA: u32 = 2;
        // SAFETY: la unidad es nuestra y está viva; cada propiedad recibe un dato de su tipo y de su medida.
        let puesta = unsafe {
            AudioUnitSetProperty(
                o.unidad,
                FORMATO,
                SALIDA,
                0,
                (&raw const formato).cast(),
                size_of::<FormatoDeAudio>() as u32,
            ) == 0
                && AudioUnitSetProperty(o.unidad, CUADROS, 0, 0, (&raw const tanda).cast(), 4) == 0
                && {
                    // Con todas las voces que hagan falta: no hay nadie esperando a oírlo.
                    AudioUnitSetProperty(
                        o.unidad,
                        SIN_ALTAVOZ,
                        0,
                        0,
                        (&raw const sin_prisa).cast(),
                        4,
                    );
                    AudioUnitInitialize(o.unidad) == 0
                }
        };
        puesta.then_some(o)
    }

    /// Le manda lo que cae en la siguiente tanda y la toca.
    fn tanda(&mut self) {
        let hasta = self.van + u64::from(TANDA);
        while let Some(s) = self.sucesos.get(self.sigue) {
            let cuando = (s.cuando * f64::from(RITMO)) as u64;
            if cuando >= hasta {
                break;
            }
            let [que, uno, dos] = s.que.map(u32::from);
            let cuadro = cuando.saturating_sub(self.van) as u32;
            // SAFETY: la unidad está viva y no recibe punteros. Un suceso que no entienda lo rechaza.
            unsafe { MusicDeviceMIDIEvent(self.unidad, que, uno, dos, cuadro) };
            self.sigue += 1;
        }
        let hora = Hora {
            muestra: self.van as f64,
            del_mac: 0,
            escala: 0.0,
            palabra: 0,
            smpte: [0; 6],
            marcas: 1,
            reservado: 0,
        };
        let mut marcas = 0;
        let [izq, der] = &mut self.lados;
        let mut datos = Buferes {
            cuantos: 2,
            dos: [izq, der].map(|v| Bufer {
                canales: 1,
                bytes: TANDA * 4,
                datos: v.as_mut_ptr().cast(),
            }),
        };
        // SAFETY: cada búfer tiene sitio para una tanda entera, que es lo que se pide, y viven durante la llamada.
        let mal = unsafe {
            AudioUnitRender(
                self.unidad,
                &raw mut marcas,
                &raw const hora,
                0,
                TANDA,
                &raw mut datos,
            ) != 0
        };
        // Puede contestar con memoria suya en vez de con la que se le da.
        for (i, b) in datos.dos.iter().enumerate() {
            let nuestro = self.lados[i].as_mut_ptr();
            if mal || b.datos.is_null() {
                self.lados[i].fill(0.0);
            } else if b.datos.cast() != nuestro && b.bytes >= TANDA * 4 {
                // SAFETY: vale hasta la próxima vez que se le pida algo, y trae lo que dice.
                let suyo =
                    unsafe { std::slice::from_raw_parts(b.datos.cast::<f32>(), TANDA as usize) };
                self.lados[i].copy_from_slice(suyo);
            }
        }
        self.van = hasta;
        self.queda = TANDA as usize;
    }
}

impl Drop for Orquesta {
    fn drop(&mut self) {
        // SAFETY: es nuestra, está viva y nadie la usa después.
        unsafe { AudioComponentInstanceDispose(self.unidad) };
    }
}

impl Maquina for Orquesta {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        for s in sale {
            if self.queda == 0 {
                self.tanda();
            }
            let i = TANDA as usize - self.queda;
            self.queda -= 1;
            let v = [self.lados[0][i], self.lados[1][i]];
            // Una orquesta entera pasa del tope: se baja lo justo y ya no se vuelve a subir.
            let pico = v[0].abs().max(v[1].abs());
            if pico * self.techo > 0.98 {
                self.techo = 0.98 / pico;
            }
            *s = v.map(|v| (v * self.techo * 32_767.0) as i16);
        }
    }
}
