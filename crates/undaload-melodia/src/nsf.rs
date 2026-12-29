//! Música de NES y Famicom: el programa que llevaba el cartucho, sin el juego.

use rp2a03::nsf::{NsfFile, NsfPlayer};
use rp2a03::{OutputFilter, ResampleMode};

use crate::bytes::{le32, nombre, trozo};
use crate::{Cartel, Falla, Maquina, Pista, Res};

const RITMO: u32 = 44_100;

fn leer(b: &[u8]) -> Res<NsfFile<'_>> {
    NsfFile::parse(b).map_err(|_| Falla::Danado)
}

pub fn cartel(b: &[u8]) -> Res<Cartel> {
    let f = leer(b)?;
    let mut c = Cartel {
        formato: "Música de NES".to_owned(),
        album: nombre(f.title),
        autor: nombre(f.artist),
        derechos: nombre(f.copyright),
        pistas: vec![Pista::default(); usize::from(f.total_songs)],
        primera: usize::from(f.starting_song).saturating_sub(1),
        ..Cartel::default()
    };
    // Los nombres y lo que dura cada una van en trozos aparte: desde el principio en un NSFE, y detrás del programa en
    // un NSF de los nuevos.
    let detras = if b.starts_with(b"NSFE") {
        b.get(4..)
    } else {
        let mide = usize::from(b[0x7D]) | usize::from(b[0x7E]) << 8 | usize::from(b[0x7F]) << 16;
        b.get(128 + mide..)
            .filter(|_| b[5] >= 2 && mide > 0 && b[0x7C] & 0x80 == 0)
    };
    if let Some(b) = detras {
        trozos(b, &mut c);
    }
    Ok(c)
}

fn trozos(b: &[u8], c: &mut Cartel) {
    let mut va = 0;
    while let (Ok(mide), Ok(marca)) = (le32(b, va), trozo(b, va + 4, 4)) {
        let Ok(t) = trozo(b, va + 8, mide as usize) else {
            return;
        };
        va += 8 + mide as usize;
        let tiempos = t
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| f64::from(i32::from_le_bytes(*x)) / 1000.0);
        match marca {
            b"NEND" => return,
            b"time" => {
                for (p, s) in c.pistas.iter_mut().zip(tiempos) {
                    p.segundos = Some(s).filter(|s| *s > 0.0);
                }
            }
            b"fade" => {
                for (p, s) in c.pistas.iter_mut().zip(tiempos) {
                    p.fundido = Some(s).filter(|s| *s >= 0.0);
                }
            }
            b"tlbl" => {
                for (p, t) in c.pistas.iter_mut().zip(t.split(|x| *x == 0)) {
                    p.titulo = nombre(t);
                }
            }
            b"auth" => {
                let mut suyos = t.split(|x| *x == 0).map(nombre);
                for donde in [&mut c.album, &mut c.autor, &mut c.derechos] {
                    if let Some(t) = suyos.next().filter(|t| !t.is_empty()) {
                        *donde = t;
                    }
                }
            }
            _ => {}
        }
    }
}

struct Nes<'a>(Box<NsfPlayer<'a>>);

pub fn maquina(b: &[u8], cual: usize) -> Res<Box<dyn Maquina + '_>> {
    let mut suya = Box::new(NsfPlayer::from_file_uninit(leer(b)?));
    suya.apu_mut().set_output_filter(OutputFilter::NesAnalog);
    suya.apu_mut().set_resample_mode(ResampleMode::BandLimited);
    suya.select_track(u8::try_from(cual).map_err(|_| Falla::NoEs)?);
    Ok(Box::new(Nes(suya)))
}

impl Maquina for Nes<'_> {
    fn ritmo(&self) -> u32 {
        RITMO
    }

    fn llenar(&mut self, sale: &mut [[i16; 2]]) {
        self.0.render_stereo_i16(RITMO, sale);
    }
}
