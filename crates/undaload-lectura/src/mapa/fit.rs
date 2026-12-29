//! FIT, lo que apuntan los relojes y los cuentakilómetros de las bicis: una fila de registros, cada uno con la forma que
//! dijo otro antes. Aquí interesa por dónde se ha ido y a qué altura; y si no se apuntó el sitio, qué se hizo y cuánto duró.

use super::{Dibujo, Punto, largo};
use crate::fichas::{Ficha, miles};
use crate::{Falla, Res};

/// Los registros que interesan: dónde se está en cada momento, y el resumen de cada parte.
const DONDE: u16 = 20;
const RESUMEN: u16 = 18;
/// Sus días empiezan el 31 de diciembre de 1989, que en los de una hoja de cálculo es este.
const DIA_CERO: f64 = 32_873.0;

pub(crate) fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.first().is_some_and(|n| *n >= 12) && cabeza.get(8..12) == Some(b".FIT")
}

/// La forma de un registro.
#[derive(Clone, Default)]
struct Forma {
    numero: u16,
    mide: usize,
    del_reves: bool,
    /// Los campos que interesan: su número, dónde están y lo que miden.
    campos: Vec<(u8, usize, usize)>,
}

impl Forma {
    /// Lo que lleva un campo sin signo. Nada si no está o si dice que no lo sabe, que es con todo a unos.
    fn campo(&self, d: &[u8], cual: u8) -> Option<u32> {
        let (_, en, mide) = *self.campos.iter().find(|c| c.0 == cual)?;
        let b = d.get(en..en + mide)?;
        let suma = |v: u32, b: &u8| v << 8 | u32::from(*b);
        let v = if self.del_reves {
            b.iter().fold(0, suma)
        } else {
            b.iter().rev().fold(0, suma)
        };
        (v != u32::MAX >> (32 - 8 * mide)).then_some(v)
    }

    fn punto(&self, d: &[u8]) -> Option<Punto> {
        // Una vuelta entera son dos elevado a treinta y dos.
        let grados = |cual| {
            let v = self.campo(d, cual)? as i32;
            (v != i32::MAX).then(|| f64::from(v) * 180.0 / 2_147_483_648.0)
        };
        let alto = self.campo(d, 78).or_else(|| self.campo(d, 2));
        Some((
            grados(1)?,
            grados(0)?,
            alto.map(|v| f64::from(v) / 5.0 - 500.0),
        ))
    }
}

/// Recorre los registros. Puede haber varios archivos pegados, uno por cada parte.
fn recorrer(b: &[u8], cada: &mut dyn FnMut(&Forma, &[u8])) -> Res<()> {
    let mut resto = b;
    while lo_es(resto) {
        let mide = resto
            .get(4..8)
            .and_then(|n| n.first_chunk())
            .ok_or(Falla::Danado)?;
        let (empieza, mide) = (usize::from(resto[0]), u32::from_le_bytes(*mide) as usize);
        let fin = empieza.saturating_add(mide).min(resto.len());
        // De uno cortado vale lo que haya hasta el corte.
        let _ = registros(resto.get(empieza..fin).unwrap_or_default(), cada);
        // Detrás van dos bytes de comprobación.
        resto = resto.get(fin + 2..).unwrap_or_default();
    }
    Ok(())
}

pub(super) fn leer(b: &[u8]) -> Res<Dibujo> {
    let mut d = Dibujo::nuevo(t!("Actividad deportiva"));
    let mut linea = Vec::new();
    recorrer(b, &mut |f, d| {
        if f.numero == DONDE && linea.len() < super::MAX_PUNTOS {
            linea.extend(f.punto(d));
        }
    })?;
    d.trazo(linea, false);
    Ok(d)
}

/// Lo que se sabe de una que no dice por dónde fue: en la piscina o en el gimnasio no hay satélites.
pub(crate) fn ficha(b: &[u8]) -> Res<Ficha> {
    let mut f = Ficha::nueva(t!("Actividad deportiva"));
    recorrer(b, &mut |forma, d| {
        // De un triatlón, el de cada parte; con el primero basta para saber qué es.
        if forma.numero != RESUMEN || !f.datos.is_empty() {
            return;
        }
        let campo = |cual| forma.campo(d, cual);
        let que = match campo(5) {
            Some(1) => t!("Carrera a pie"),
            Some(2) => t!("Bicicleta"),
            Some(4 | 10) => t!("Gimnasio"),
            Some(5) => t!("Natación"),
            Some(11) => t!("Caminata"),
            Some(15) => t!("Remo"),
            Some(17) => t!("Senderismo"),
            _ => "",
        };
        f.dato(t!("Deporte"), que);
        if let Some(cuando) = campo(2)
            .and_then(|s| crate::ofimatica::fecha(DIA_CERO + f64::from(s) / 86_400.0, false))
        {
            f.dato(t!("Fecha"), format!("{cuando} UTC"));
        }
        if let Some(s) = campo(7).map(|ms| ms / 1000).filter(|s| *s > 0) {
            f.dato(
                t!("Dura"),
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
            );
        }
        if let Some(cm) = campo(9).filter(|cm| *cm >= 100) {
            f.dato(t!("Distancia"), largo(f64::from(cm) / 100.0));
        }
        if let Some(n) = campo(16).filter(|n| *n > 0) {
            f.dato(t!("Pulso medio"), tf!("{n} latidos por minuto"));
        }
        if let Some(n) = campo(11).filter(|n| *n > 0) {
            f.dato(t!("Energía"), format!("{} kcal", miles(u64::from(n))));
        }
    })?;
    if f.datos.is_empty() {
        Err(Falla::Vacio)
    } else {
        Ok(f)
    }
}

fn registros(mut b: &[u8], cada: &mut dyn FnMut(&Forma, &[u8])) -> Option<()> {
    let mut formas: [Option<Forma>; 16] = Default::default();
    while let Some((cabeza, resto)) = b.split_first() {
        let corta = cabeza & 0x80 != 0;
        let cual = usize::from(if corta {
            (cabeza >> 5) & 3
        } else {
            cabeza & 0xf
        });
        if !corta && cabeza & 0x40 != 0 {
            let (fijo, campos) = resto.split_first_chunk::<5>()?;
            let del_reves = fijo[1] == 1;
            let numero = [fijo[2], fijo[3]];
            let mut f = Forma {
                numero: if del_reves {
                    u16::from_be_bytes(numero)
                } else {
                    u16::from_le_bytes(numero)
                },
                del_reves,
                ..Forma::default()
            };
            let (campos, mut sigue) = campos.split_at_checked(usize::from(fijo[4]) * 3)?;
            for c in campos.as_chunks::<3>().0 {
                let mide = usize::from(c[1]);
                if matches!(f.numero, DONDE | RESUMEN) && matches!(mide, 1 | 2 | 4) {
                    f.campos.push((c[0], f.mide, mide));
                }
                f.mide += mide;
            }
            // Lo que añade cada fabricante por su cuenta va detrás, y solo hay que saltárselo.
            if cabeza & 0x20 != 0 {
                let (cuantos, propios) = sigue.split_first()?;
                let (propios, otro) = propios.split_at_checked(usize::from(*cuantos) * 3)?;
                f.mide += propios
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| usize::from(c[1]))
                    .sum::<usize>();
                sigue = otro;
            }
            formas[cual] = Some(f);
            b = sigue;
        } else {
            // Sin su forma no se sabe dónde acaba.
            let f = formas[cual].as_ref()?;
            let (d, sigue) = resto.split_at_checked(f.mide)?;
            cada(f, d);
            b = sigue;
        }
    }
    Some(())
}

#[cfg(test)]
mod pruebas {
    use std::io::Cursor;

    use super::super::dibujar;
    use super::*;

    /// Un paseo de tres puntos, con otro sin señal en medio y un registro que no interesa.
    fn paseo(del_reves: bool) -> Vec<u8> {
        let cuatro = |v: i32| {
            if del_reves {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let dos = |v: u16| {
            if del_reves {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let grados = |g: f64| cuatro((g / 180.0 * 2_147_483_648.0) as i32);
        let mut r = vec![0x40, 0, u8::from(del_reves)];
        r.extend(dos(0));
        r.extend([1, 0, 1, 0, 0x00, 4]);
        // Con un campo de los que añade el fabricante.
        r.extend([0x60 | 1, 0, u8::from(del_reves)]);
        r.extend(dos(DONDE));
        r.extend([4, 0, 4, 0x85, 1, 4, 0x85, 2, 2, 0x84, 3, 1, 2, 1, 9, 3, 0]);
        let sitio = |r: &mut Vec<u8>, cabeza: u8, y: [u8; 4], x: [u8; 4], alto: u16| {
            r.push(cabeza);
            r.extend(y);
            r.extend(x);
            r.extend(dos(alto));
            r.extend([120, 1, 2, 3]);
        };
        sitio(&mut r, 1, grados(42.76), grados(-9.07), (500 + 10) * 5);
        sitio(&mut r, 1, cuatro(i32::MAX), cuatro(i32::MAX), u16::MAX);
        // Con la hora metida en la cabeza.
        sitio(
            &mut r,
            0x80 | 1 << 5 | 7,
            grados(42.765),
            grados(-9.075),
            (500 + 60) * 5,
        );
        sitio(&mut r, 1, grados(42.77), grados(-9.08), (500 + 30) * 5);
        let mut b = vec![14, 0x20, 0, 0];
        b.extend((r.len() as u32).to_le_bytes());
        b.extend(b".FIT\0\0");
        b.extend(r);
        b.extend([0, 0]);
        b
    }

    #[test]
    fn un_paseo_se_dibuja_con_su_perfil() {
        for del_reves in [false, true] {
            let b = paseo(del_reves);
            let d = leer(&b).expect("se lee");
            let suyos = &d.trazos[0].puntos;
            assert_eq!(suyos.len(), 3, "el que no tiene señal no cuenta");
            assert!((suyos[0].0 + 9.07).abs() < 1e-6 && (suyos[0].1 - 42.76).abs() < 1e-6);
            assert_eq!(
                suyos.iter().map(|p| p.2).collect::<Vec<_>>(),
                [Some(10.0), Some(60.0), Some(30.0)]
            );
            let svg = dibujar(&mut Cursor::new(&b), "paseo.fit").expect("se dibuja");
            assert!(svg.starts_with("<svg") && svg.contains("Actividad deportiva"));
            // Dos pegados son un paseo más largo.
            assert_eq!(
                leer(&[b.clone(), b].concat()).expect("se lee").trazos[0]
                    .puntos
                    .len(),
                6
            );
        }
    }

    #[test]
    fn los_cortados_y_los_raros_se_paran() {
        let b = paseo(false);
        for corte in 0..b.len() {
            let _ = dibujar(&mut Cursor::new(&b[..corte]), "a.fit");
            let mut raro = b.clone();
            raro[corte] ^= 0xff;
            let _ = dibujar(&mut Cursor::new(raro), "a.fit");
        }
        // En la cinta del gimnasio no hay sitio que dibujar.
        let mut quieto = b[..14].to_vec();
        quieto[4..8].copy_from_slice(&0_u32.to_le_bytes());
        assert_eq!(
            dibujar(&mut Cursor::new(quieto), "a.fit").err(),
            Some(Falla::Vacio)
        );
    }

    /// Sin sitio se dice lo que se hizo, que es lo que apunta el reloj en la piscina.
    #[test]
    fn de_la_piscina_se_sabe_lo_que_se_nado() {
        let mut r = vec![
            0x40, 0, 0, 18, 0, 6, 2, 4, 0x86, 5, 1, 0, 7, 4, 0x86, 9, 4, 0x86, 16, 1, 2, 11, 2,
            0x84,
        ];
        r.push(0);
        // El 24 de diciembre de 2026 a las 9:30, contado desde el 31 de diciembre de 1989.
        r.extend((1_798_104_600_u32 - 631_065_600).to_le_bytes());
        r.push(5);
        r.extend(1_875_400_u32.to_le_bytes());
        r.extend(150_000_u32.to_le_bytes());
        r.push(0xff);
        r.extend(320_u16.to_le_bytes());
        let mut b = vec![14, 0x20, 0, 0];
        b.extend((r.len() as u32).to_le_bytes());
        b.extend(b".FIT\0\0");
        b.extend(r);
        b.extend([0, 0]);
        let crate::Lectura::Ficha(f) = crate::leer(&mut Cursor::new(b), "a.fit").expect("se lee")
        else {
            panic!("no es una ficha")
        };
        let datos: Vec<(&str, &str)> = f.datos.iter().map(|d| (&*d.nombre, &*d.valor)).collect();
        assert_eq!(
            datos,
            [
                ("Deporte", "Natación"),
                ("Fecha", "2026-12-24 09:30 UTC"),
                ("Dura", "0:31:15"),
                ("Distancia", "1,5 km"),
                ("Energía", "320 kcal"),
            ],
            "el pulso, que no lo sabe, no sale"
        );
    }
}
