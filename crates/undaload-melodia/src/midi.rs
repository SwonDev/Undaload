//! Partituras MIDI. Aquí se leen y se ponen en orden y a su hora; las toca el taller con los instrumentos del Mac.

use crate::bytes::{be16, be32, limpio, trozo, u8_en};
use crate::{Cartel, Falla, Pista, Res};

/// Notas y cambios de una partitura: las más llenas que se hacen a mano no llegan a cien mil.
const MAX_SUCESOS: usize = 2_000_000;
const MAX_PISTAS: usize = 1024;
const MAX_LETRA: usize = 256 << 10;
/// Lo que se deja sonar tras la última nota.
const COLA: f64 = 5.0;

/// Algo que le pasa a un instrumento, y cuándo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Suceso {
    /// En segundos desde el principio.
    pub cuando: f64,
    /// Lo que se le manda al sintetizador: qué, a qué canal y con qué dos números.
    pub que: [u8; 3],
}

/// Una partitura ya puesta en orden.
#[derive(Clone, Debug, Default)]
pub struct Partitura {
    pub sucesos: Vec<Suceso>,
    /// Hasta la última nota.
    pub segundos: f64,
    titulo: String,
    derechos: String,
    letra: String,
}

/// Un trozo de la letra, en golpes.
struct Silaba {
    cuando: u64,
    texto: String,
}

#[derive(Default)]
struct Suelto {
    notas: Vec<(u64, [u8; 3])>,
    tempos: Vec<(u64, u32)>,
    /// Lo escrito como letra y lo escrito como texto: los karaokes antiguos usan lo segundo.
    letra: Vec<Silaba>,
    texto: Vec<Silaba>,
    /// El de la primera pista. Vacío si solo dice que es la primera.
    titulo: Option<String>,
    derechos: String,
}

fn escrito(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(t) => t.to_owned(),
        Err(_) => b.iter().map(|c| char::from(*c)).collect(),
    }
}

/// Un número de los que ocupan lo que necesitan.
fn largo(b: &[u8], va: &mut usize) -> Res<u32> {
    let mut n = 0;
    for _ in 0..4 {
        let c = u8_en(b, *va)?;
        *va += 1;
        n = n << 7 | u32::from(c & 0x7F);
        if c & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(Falla::Danado)
}

impl Partitura {
    /// Lee un MIDI, también dentro de un RIFF.
    ///
    /// # Errors
    /// Si no es un MIDI, está dañado antes de la primera nota o no tiene ninguna.
    pub fn leer(b: &[u8]) -> Result<Self, Falla> {
        let b = if b.starts_with(b"RIFF") {
            let i = b
                .windows(4)
                .take(4096)
                .position(|v| v == b"MThd")
                .ok_or(Falla::Danado)?;
            &b[i..]
        } else {
            b
        };
        if !b.starts_with(b"MThd") {
            return Err(Falla::NoEs);
        }
        let mide = be32(b, 4)? as usize;
        let (tipo, division) = (be16(b, 8)?, be16(b, 12)?);
        let mut va = 8_usize.checked_add(mide).ok_or(Falla::Danado)?;
        let mut s = Suelto::default();
        let (mut empieza, mut pistas) = (0, 0);
        while let (Ok(marca), Ok(mide)) = (trozo(b, va, 4), be32(b, va + 4)) {
            let desde = va + 8;
            let hasta = desde.saturating_add(mide as usize).min(b.len());
            va = desde.saturating_add(mide as usize);
            if marca != b"MTrk" {
                continue;
            }
            pistas += 1;
            if pistas > MAX_PISTAS {
                break;
            }
            // De una pista cortada vale lo que haya.
            let (acaba, _) = pista(&b[desde..hasta], empieza, &mut s);
            if tipo == 2 {
                empieza = acaba;
            }
            if s.notas.len() > MAX_SUCESOS {
                return Err(Falla::Demasiado);
            }
        }
        if !s.notas.iter().any(|n| n.1[0] & 0xF0 == 0x90) {
            return Err(Falla::Vacio);
        }
        Ok(s.a_su_hora(division))
    }

    /// Lo que dice de sí.
    #[must_use]
    pub fn cartel(&self) -> Cartel {
        Cartel {
            formato: "Música MIDI".to_owned(),
            derechos: self.derechos.clone(),
            pistas: vec![Pista {
                titulo: self.titulo.clone(),
                segundos: Some(self.segundos + COLA),
                fundido: Some(1.0),
            }],
            letra: self.letra.clone(),
            ..Cartel::default()
        }
    }
}

/// Los nombres que ponen solos los programas que escriben partituras: LilyPond, «control track».
fn no_dice_nada(titulo: &str) -> bool {
    let bajo = titulo.to_lowercase();
    let bajo = bajo.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    [
        "control track",
        "untitled",
        "sin título",
        "track",
        "conductor",
        "conductor track",
        "tempo",
        "tempo track",
        "master track",
        "midi",
    ]
    .contains(&bajo)
}

/// Lee una pista y dice en qué golpe acaba.
fn pista(b: &[u8], empieza: u64, s: &mut Suelto) -> (u64, Res<()>) {
    let mut ahora = empieza;
    let r = sucesos(b, &mut ahora, s);
    (ahora, r)
}

fn sucesos(b: &[u8], ahora: &mut u64, s: &mut Suelto) -> Res<()> {
    let (mut va, mut antes) = (0, 0_u8);
    while va < b.len() && s.notas.len() <= MAX_SUCESOS {
        *ahora += u64::from(largo(b, &mut va)?);
        let c = u8_en(b, va)?;
        let estado = if c & 0x80 != 0 {
            va += 1;
            c
        } else {
            antes
        };
        match estado {
            0xFF => {
                let que = u8_en(b, va)?;
                va += 1;
                let mide = largo(b, &mut va)? as usize;
                let t = trozo(b, va, mide)?;
                va += mide;
                match que {
                    0x2F => return Ok(()),
                    0x51 if t.len() == 3 => {
                        let tempo = u32::from(t[0]) << 16 | u32::from(t[1]) << 8 | u32::from(t[2]);
                        s.tempos.push((*ahora, tempo.max(1)));
                    }
                    0x02 if s.derechos.is_empty() => s.derechos = limpio(&escrito(t)),
                    // El nombre de la primera pista es el de la pieza.
                    0x03 if s.titulo.is_none() && *ahora == 0 && s.notas.is_empty() => {
                        let suyo = limpio(&escrito(t));
                        s.titulo = Some(if no_dice_nada(&suyo) {
                            String::new()
                        } else {
                            suyo
                        });
                    }
                    0x05 | 0x01 => {
                        let donde = if que == 5 { &mut s.letra } else { &mut s.texto };
                        if donde.len() < 20_000 && t.len() < 400 {
                            donde.push(Silaba {
                                cuando: *ahora,
                                texto: escrito(t),
                            });
                        }
                    }
                    _ => {}
                }
            }
            0xF0 | 0xF7 => {
                let mide = largo(b, &mut va)? as usize;
                trozo(b, va, mide)?;
                va += mide;
            }
            0x80..=0xEF => {
                antes = estado;
                let dos = !matches!(estado & 0xF0, 0xC0 | 0xD0);
                let uno = u8_en(b, va)? & 0x7F;
                let otro = if dos { u8_en(b, va + 1)? & 0x7F } else { 0 };
                va += 1 + usize::from(dos);
                s.notas.push((*ahora, [estado, uno, otro]));
            }
            _ => return Err(Falla::Danado),
        }
    }
    Ok(())
}

impl Suelto {
    /// Pasa de golpes a segundos, con los cambios de tempo.
    fn a_su_hora(mut self, division: u16) -> Partitura {
        // Estables: lo que pasa a la vez pasa en el orden en que está escrito.
        self.notas.sort_by_key(|n| n.0);
        self.tempos.sort_by_key(|t| t.0);
        let fijo = (division & 0x8000 != 0).then(|| {
            let cuadros = f64::from((division >> 8) as u8 as i8).abs().max(1.0);
            1.0 / (cuadros * f64::from((division & 0xFF).max(1)))
        });
        let golpe = |tempo: u32| {
            fijo.unwrap_or(f64::from(tempo) / 1e6 / f64::from((division & 0x7FFF).max(1)))
        };
        // Desde qué golpe, a qué segundo cae y lo que dura cada uno.
        let mut tramos = vec![(0_u64, 0.0_f64, golpe(500_000))];
        for (cuando, tempo) in &self.tempos {
            let (desde, segundo, dura) = tramos[tramos.len() - 1];
            tramos.push((
                *cuando,
                segundo + (cuando - desde) as f64 * dura,
                golpe(*tempo),
            ));
        }
        let hora = |g: u64| {
            let i = tramos.partition_point(|t| t.0 <= g).max(1) - 1;
            let (desde, segundo, dura) = tramos[i];
            segundo + (g - desde) as f64 * dura
        };
        let sucesos: Vec<Suceso> = self
            .notas
            .iter()
            .map(|(g, que)| Suceso {
                cuando: hora(*g),
                que: *que,
            })
            .collect();
        let silabas = if self.letra.len() > 8 {
            &self.letra
        } else {
            &self.texto
        };
        let (titulo, letra) = karaoke(silabas, &hora);
        Partitura {
            segundos: sucesos.last().map_or(0.0, |s| s.cuando),
            sucesos,
            titulo: titulo.or(self.titulo).unwrap_or_default(),
            derechos: self.derechos,
            letra,
        }
    }
}

/// Junta las sílabas en líneas con su hora, como en un `.lrc`, y saca el título que digan. Una línea nueva empieza con
/// «/» o con un salto, y una estrofa, con «\».
fn karaoke(silabas: &[Silaba], hora: &dyn Fn(u64) -> f64) -> (Option<String>, String) {
    let (mut titulo, mut lineas) = (None, Vec::<(f64, String)>::new());
    let mut nueva = true;
    for s in silabas {
        if let Some(ficha) = s.texto.strip_prefix('@') {
            if let Some(t) = ficha.strip_prefix('T')
                && titulo.is_none()
            {
                titulo = Some(limpio(t)).filter(|t| !t.is_empty());
            }
            continue;
        }
        let t = s.texto.trim_start_matches(['/', '\\', '\r', '\n']);
        nueva |= t.len() != s.texto.len();
        let texto = t.trim_end_matches(['\r', '\n']);
        if !texto.is_empty() {
            match lineas.last_mut() {
                Some(l) if !nueva => l.1.push_str(texto),
                _ => lineas.push((hora(s.cuando), texto.to_owned())),
            }
            nueva = false;
        }
        nueva |= texto.len() != t.len();
    }
    // Unos pocos textos sueltos son notas de quien la escribió, no una letra.
    if lineas.len() < 4 || silabas.len() < 12 {
        return (titulo, String::new());
    }
    let mut letra = String::new();
    for (cuando, linea) in lineas {
        let linea = limpio(&linea);
        if linea.is_empty() || letra.len() > MAX_LETRA {
            continue;
        }
        let (minutos, segundos) = ((cuando / 60.0) as u32, cuando % 60.0);
        letra.push_str(&format!("[{minutos:02}:{segundos:05.2}]{linea}\n"));
    }
    (titulo, letra)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn midi(pistas: &[&[u8]]) -> Vec<u8> {
        let mut b = b"MThd\0\0\0\x06\0\x01".to_vec();
        b.extend((pistas.len() as u16).to_be_bytes());
        b.extend(96_u16.to_be_bytes());
        for p in pistas {
            b.extend(b"MTrk");
            b.extend((p.len() as u32).to_be_bytes());
            b.extend(*p);
        }
        b
    }

    #[test]
    fn las_notas_van_a_su_hora_y_siguen_los_cambios_de_tempo() {
        // Un tiempo a 120, y otro ya a 60.
        let director = b"\0\xff\x03\x05Mu\xf1ei\x60\xff\x51\x03\x0f\x42\x40\0\xff\x2f\0";
        let notas = b"\0\xc0\x28\0\x90\x3c\x64\x60\x3c\0\x60\x40\x64\0\xff\x2f\0";
        let p = Partitura::leer(&midi(&[director, notas])).expect("se lee");
        let horas: Vec<f64> = p.sucesos.iter().map(|s| s.cuando).collect();
        assert_eq!(horas, [0.0, 0.0, 0.5, 1.5]);
        assert_eq!(p.sucesos[2].que, [0x90, 0x3C, 0], "sin repetir el estado");
        assert_eq!(p.titulo, "Muñei");
        // El de LilyPond no dice nada, y el de otra pista es el de un instrumento.
        let lilypond = b"\0\xff\x03\x0dcontrol track\0\xff\x2f\0";
        let mano = b"\0\xff\x03\x05lower\0\x90\x3c\x64\x60\x3c\0\0\xff\x2f\0";
        let p = Partitura::leer(&midi(&[lilypond, mano])).expect("se lee");
        assert_eq!(p.titulo, "");
        // Cortada, vale lo que haya.
        let mut corta = midi(&[notas]);
        corta.truncate(corta.len() - 6);
        assert_eq!(
            Partitura::leer(&corta).expect("lo que haya").sucesos.len(),
            3
        );
        assert_eq!(
            Partitura::leer(&midi(&[director])).map(|_| ()),
            Err(Falla::Vacio)
        );
    }

    #[test]
    fn un_karaoke_trae_su_letra() {
        let mut p = b"\0\x90\x3c\x64\0\xff\x01\x05@TMar\0\xff\x01\x03@L ".to_vec();
        for t in [
            "\\El ", "fa", "ro ", "/can", "ta ", "/a ", "los ", "bar", "cos", "\\de ", "la ", "ría",
        ] {
            p.extend([0x60, 0xFF, 0x01, t.len() as u8]);
            p.extend(t.as_bytes());
        }
        p.extend(b"\0\xff\x2f\0");
        let s = Partitura::leer(&midi(&[&p])).expect("se lee");
        assert_eq!(s.titulo, "Mar");
        assert_eq!(
            s.letra,
            "[00:00.50]El faro\n[00:02.00]canta\n[00:03.00]a los barcos\n[00:05.00]de la ría\n"
        );
    }
}
