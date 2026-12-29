//! Bases de datos SQLite, leídas página a página. No hay SQL de por medio: ni vistas, ni disparadores, ni
//! extensiones que un archivo preparado pueda hacer correr, y nada se escribe.

use std::collections::HashSet;
use std::io::SeekFrom;

use crate::datos::Tabla;
use crate::modelo::Hoja;
use crate::ofimatica::corto;
use crate::{Falla, Fuente, Lectura, Res};

pub(crate) const MARCA: &[u8] = b"SQLite format 3\0";
/// Filas que se enseñan de cada tabla.
const MAX_FILAS: usize = 20_000;
const MAX_TABLAS: usize = 256;
const MAX_CASILLAS: usize = 2_000_000;
const MAX_LETRAS: usize = 32 << 20;
/// Páginas que se leen en total.
const MAX_PAGINAS: usize = 400_000;
/// De una casilla larga se enseña el principio.
const MAX_CASILLA: usize = 4_000;
/// Lo más que ocupa una fila antes de darla por mala.
const MAX_FILA: usize = 64 << 20;

struct Base<'a> {
    fuente: &'a mut dyn Fuente,
    /// Lo que mide una página, y lo que vale de ella.
    pagina: usize,
    util: usize,
    paginas: u32,
    codificacion: &'static encoding_rs::Encoding,
    leidas: usize,
}

/// Un valor guardado.
enum Valor {
    Nada,
    Entero(i64),
    Real(f64),
    Texto(String),
    Bytes(usize),
}

fn u16_en(b: &[u8], i: usize) -> Res<usize> {
    let suyo = b.get(i..i + 2).ok_or(Falla::Danado)?;
    Ok(usize::from(suyo[0]) << 8 | usize::from(suyo[1]))
}

fn u32_en(b: &[u8], i: usize) -> Res<u32> {
    let suyo = b.get(i..i + 4).ok_or(Falla::Danado)?;
    Ok(u32::from_be_bytes([suyo[0], suyo[1], suyo[2], suyo[3]]))
}

/// Un número de largo variable y cuántos bytes ocupa.
fn variable(b: &[u8], i: usize) -> Res<(u64, usize)> {
    let mut n = 0_u64;
    for v in 0..9 {
        let byte = *b.get(i + v).ok_or(Falla::Danado)?;
        if v == 8 {
            return Ok((n << 8 | u64::from(byte), 9));
        }
        n = n << 7 | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Ok((n, v + 1));
        }
    }
    Err(Falla::Danado)
}

impl<'a> Base<'a> {
    fn abrir(fuente: &'a mut dyn Fuente) -> Res<Self> {
        let tamano = fuente.seek(SeekFrom::End(0))?;
        let mut cabeza = [0; 100];
        fuente.rewind()?;
        fuente.read_exact(&mut cabeza)?;
        let pagina = match u16_en(&cabeza, 16)? {
            1 => 65_536,
            n => n,
        };
        let util = pagina
            .checked_sub(usize::from(cabeza[20]))
            .filter(|u| *u >= 480)
            .ok_or(Falla::Danado)?;
        if !pagina.is_power_of_two() || pagina < 512 {
            return Err(Falla::Danado);
        }
        Ok(Self {
            fuente,
            pagina,
            util,
            paginas: u32::try_from(tamano.div_ceil(pagina as u64)).unwrap_or(u32::MAX),
            codificacion: match cabeza[59] {
                2 => encoding_rs::UTF_16LE,
                3 => encoding_rs::UTF_16BE,
                _ => encoding_rs::UTF_8,
            },
            leidas: 0,
        })
    }

    fn leer(&mut self, cual: u32) -> Res<Vec<u8>> {
        self.leidas += 1;
        if cual == 0 || cual > self.paginas || self.leidas > MAX_PAGINAS {
            return Err(Falla::Danado);
        }
        self.fuente
            .seek(SeekFrom::Start(u64::from(cual - 1) * self.pagina as u64))?;
        let mut b = vec![0; self.pagina];
        self.fuente.read_exact(&mut b)?;
        Ok(b)
    }

    /// Recorre un árbol y da cada fila a `cada`, que dice si quiere más.
    fn recorrer(&mut self, raiz: u32, cada: &mut dyn FnMut(i64, Vec<Valor>) -> bool) -> Res<()> {
        let mut pendientes = vec![raiz];
        let mut vistas = HashSet::new();
        while let Some(cual) = pendientes.pop() {
            // Una página que se llama a sí misma no acabaría nunca.
            if !vistas.insert(cual) {
                return Err(Falla::Danado);
            }
            let p = self.leer(cual)?;
            let base = if cual == 1 { 100 } else { 0 };
            let tipo = p[base];
            let cuantas = u16_en(&p, base + 3)?;
            let rama = matches!(tipo, 2 | 5);
            let punteros = base + if rama { 12 } else { 8 };
            if !matches!(tipo, 2 | 5 | 10 | 13) {
                return Err(Falla::Danado);
            }
            let mut hijas = Vec::new();
            for n in 0..cuantas {
                let mut i = u16_en(&p, punteros + n * 2)?;
                if rama {
                    hijas.push(u32_en(&p, i)?);
                    i += 4;
                }
                // En las ramas de una tabla solo hay números de fila.
                if tipo == 5 {
                    continue;
                }
                let (largo, v) = variable(&p, i)?;
                i += v;
                let mut fila = 0;
                if tipo == 13 {
                    let (n, v) = variable(&p, i)?;
                    fila = n as i64;
                    i += v;
                }
                let largo = usize::try_from(largo)
                    .ok()
                    .filter(|l| *l <= MAX_FILA)
                    .ok_or(Falla::Danado)?;
                let datos = self.contenido(&p, i, largo, tipo == 13)?;
                if !cada(fila, self.valores(&datos)?) {
                    return Ok(());
                }
            }
            if rama {
                hijas.push(u32_en(&p, base + 8)?);
                pendientes.extend(hijas.into_iter().rev());
            }
        }
        Ok(())
    }

    /// Lo que guarda una fila: lo que cabe en su página y lo que sigue en otras.
    fn contenido(&mut self, p: &[u8], i: usize, largo: usize, de_tabla: bool) -> Res<Vec<u8>> {
        let u = self.util;
        let tope = if de_tabla {
            u - 35
        } else {
            (u - 12) * 64 / 255 - 23
        };
        let aqui = if largo <= tope {
            largo
        } else {
            let minimo = (u - 12) * 32 / 255 - 23;
            let k = minimo + (largo - minimo) % (u - 4);
            if k <= tope { k } else { minimo }
        };
        let mut datos = p.get(i..i + aqui).ok_or(Falla::Danado)?.to_vec();
        if largo > aqui {
            let mut sigue = u32_en(p, i + aqui)?;
            while datos.len() < largo {
                let otra = self.leer(sigue)?;
                let falta = (largo - datos.len()).min(u - 4);
                datos.extend_from_slice(&otra[4..4 + falta]);
                sigue = u32_en(&otra, 0)?;
            }
        }
        Ok(datos)
    }

    fn valores(&self, b: &[u8]) -> Res<Vec<Valor>> {
        let (cabeza, v) = variable(b, 0)?;
        let cabeza = usize::try_from(cabeza)
            .ok()
            .filter(|c| *c <= b.len())
            .ok_or(Falla::Danado)?;
        let (mut i, mut d) = (v, cabeza);
        let mut hay = Vec::new();
        while i < cabeza {
            let (tipo, v) = variable(b, i)?;
            i += v;
            let mide = match tipo {
                0 | 8 | 9 => 0,
                1..=4 => tipo as usize,
                5 => 6,
                6 | 7 => 8,
                10 | 11 => return Err(Falla::Danado),
                n => usize::try_from((n - 12) / 2).map_err(|_| Falla::Danado)?,
            };
            let suyo = d
                .checked_add(mide)
                .and_then(|fin| b.get(d..fin))
                .ok_or(Falla::Danado)?;
            d += mide;
            hay.push(match tipo {
                0 => Valor::Nada,
                8 => Valor::Entero(0),
                9 => Valor::Entero(1),
                1..=6 => {
                    let signo = if suyo[0] & 0x80 == 0 { 0 } else { -1 };
                    Valor::Entero(suyo.iter().fold(signo, |n, b| n << 8 | i64::from(*b)))
                }
                7 => Valor::Real(f64::from_be_bytes(
                    suyo.try_into().map_err(|_| Falla::Danado)?,
                )),
                n if n % 2 == 0 => Valor::Bytes(mide),
                _ => Valor::Texto(self.texto(suyo)),
            });
        }
        Ok(hay)
    }

    fn texto(&self, b: &[u8]) -> String {
        let corto = &b[..b.len().min(MAX_CASILLA * 4)];
        let texto = self.codificacion.decode_without_bom_handling(corto).0;
        if b.len() > corto.len() || texto.chars().count() > MAX_CASILLA {
            texto.chars().take(MAX_CASILLA).chain(['…']).collect()
        } else {
            texto.into_owned()
        }
    }
}

/// Una columna, y si es la que guarda el número de la fila.
struct Columna {
    nombre: String,
    es_la_fila: bool,
    /// Es de la clave: en una tabla sin número de fila se guarda delante.
    clave: bool,
}

/// Quita las comillas con las que se escribe un nombre.
fn sin_comillas(palabra: &str) -> String {
    let p = palabra.trim();
    let dentro = [('"', '"'), ('`', '`'), ('[', ']'), ('\'', '\'')]
        .iter()
        .find_map(|(a, z)| p.strip_prefix(*a)?.strip_suffix(*z));
    dentro.unwrap_or(p).replace("\"\"", "\"")
}

/// Los nombres de las columnas de un «CREATE TABLE»: lo que hay entre sus paréntesis, por comas.
fn columnas(sql: &str) -> Vec<Columna> {
    let Some(abre) = sql.find('(') else {
        return Vec::new();
    };
    let (mut hondo, mut comillas) = (0_u32, None);
    let mut partes = vec![String::new()];
    let mut letras = sql[abre + 1..].chars().peekable();
    while let Some(c) = letras.next() {
        if let Some(fin) = comillas {
            if c == fin {
                comillas = None;
            }
        } else {
            match c {
                '"' | '`' | '\'' => comillas = Some(c),
                '[' => comillas = Some(']'),
                // Un comentario hasta el final de su línea.
                '-' if letras.peek() == Some(&'-') => {
                    while letras.next_if(|c| *c != '\n').is_some() {}
                    continue;
                }
                '(' => hondo += 1,
                ')' if hondo == 0 => break,
                ')' => hondo -= 1,
                ',' if hondo == 0 => {
                    partes.push(String::new());
                    continue;
                }
                _ => {}
            }
        }
        if let Some(ultima) = partes.last_mut() {
            ultima.push(c);
        }
    }
    // «PRIMARY KEY (a, b)», aparte de las columnas.
    let claves: Vec<String> = partes
        .iter()
        .filter_map(|p| {
            let donde = p.to_ascii_uppercase().find("PRIMARY KEY")?;
            let lista = p[donde + 11..].trim_start().strip_prefix('(')?;
            Some(lista[..lista.find(')')?].split(',').map(sin_comillas))
        })
        .flatten()
        .collect();
    partes
        .iter()
        .filter_map(|p| {
            let p = p.trim();
            let abre = p.chars().next()?;
            let fin = match abre {
                '"' | '`' | '\'' => p[1..].find(abre).map(|n| n + 2),
                '[' => p.find(']').map(|n| n + 1),
                _ => p.find(char::is_whitespace),
            }
            .unwrap_or(p.len());
            let (nombre, resto) = p.split_at(fin);
            let alto = resto.trim().to_ascii_uppercase();
            let regla = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"]
                .iter()
                .any(|r| nombre.eq_ignore_ascii_case(r));
            let suyo = sin_comillas(nombre);
            (!regla).then(|| Columna {
                es_la_fila: alto.starts_with("INTEGER PRIMARY KEY")
                    || alto.starts_with("INTEGER") && claves == [suyo.as_str()],
                clave: alto.contains("PRIMARY KEY")
                    || claves.iter().any(|c| c.eq_ignore_ascii_case(&suyo)),
                nombre: suyo,
            })
        })
        .collect()
}

pub(crate) fn leer(fuente: &mut dyn Fuente) -> Res<Lectura> {
    let mut base = Base::abrir(fuente)?;
    let mut tablas = Vec::new();
    base.recorrer(1, &mut |_, v| {
        if let [Valor::Texto(tipo), Valor::Texto(nombre), _, Valor::Entero(raiz), Valor::Texto(sql), ..] =
            &v[..]
            && tipo == "table"
            && !nombre.starts_with("sqlite_")
            && let Ok(raiz) = u32::try_from(*raiz)
            // Las virtuales no guardan nada suyo.
            && raiz > 0
        {
            tablas.push((nombre.clone(), raiz, sql.clone()));
        }
        tablas.len() < MAX_TABLAS
    })?;
    let mut hojas = Vec::new();
    let (mut casillas, mut letras) = (0, 0);
    let (mut rotas, cuantas) = (0, tablas.len());
    for (nombre, raiz, sql) in tablas {
        let mut columnas = columnas(&sql);
        let sin_numero = sql.to_ascii_uppercase().contains("WITHOUT ROWID");
        if sin_numero {
            columnas.sort_by_key(|c| !c.clave);
        }
        let mut filas: Vec<Vec<String>> = Vec::new();
        let mut recortada = false;
        let acabada = base.recorrer(raiz, &mut |numero, valores| {
            if filas.len() >= MAX_FILAS || casillas >= MAX_CASILLAS || letras >= MAX_LETRAS {
                recortada = true;
                return false;
            }
            let fila: Vec<String> = valores
                .into_iter()
                .enumerate()
                .map(|(i, v)| match v {
                    // La clave de una tabla es el propio número de la fila, y en su sitio no hay nada.
                    Valor::Nada if !sin_numero && columnas.get(i).is_some_and(|c| c.es_la_fila) => {
                        numero.to_string()
                    }
                    Valor::Nada => String::new(),
                    Valor::Entero(n) => n.to_string(),
                    Valor::Real(n) => corto(n),
                    Valor::Texto(t) => t,
                    Valor::Bytes(n) => format!("({})", crate::fichas::peso(n as u64)),
                })
                .collect();
            casillas += fila.len();
            letras += fila.iter().map(String::len).sum::<usize>();
            filas.push(fila);
            true
        });
        // De una tabla rota se enseña lo que se llegó a leer.
        if acabada.is_err() {
            rotas += 1;
            recortada = true;
        }
        let ancho = filas.iter().map(Vec::len).max().unwrap_or(0);
        hojas.push(Hoja {
            nombre,
            tabla: Tabla {
                columnas: ancho.max(columnas.len()) as u32,
                cabecera: columnas.into_iter().map(|c| c.nombre).collect(),
                filas,
                recortada,
                faltan: false,
            },
        });
    }
    if hojas.is_empty() {
        return Err(Falla::Vacio);
    }
    if rotas == cuantas && hojas.iter().all(|h| h.tabla.filas.is_empty()) {
        return Err(Falla::Danado);
    }
    Ok(Lectura::Hojas(hojas))
}

/// Una tabla de dBase, la de los mapas y los programas de los ochenta.
pub(crate) fn dbf(b: &[u8]) -> Res<Lectura> {
    let u16_de = |i: usize| -> Res<usize> {
        let s = b.get(i..i + 2).ok_or(Falla::Danado)?;
        Ok(usize::from(s[0]) | usize::from(s[1]) << 8)
    };
    let cuantas = b.get(4..8).ok_or(Falla::Danado)?;
    let cuantas = u32::from_le_bytes([cuantas[0], cuantas[1], cuantas[2], cuantas[3]]) as usize;
    let (cabeza, ancho) = (u16_de(8)?, u16_de(10)?);
    let mut campos = Vec::new();
    let mut i = 32;
    while b.get(i).is_some_and(|b| *b != 0x0D) && i + 32 <= cabeza {
        let c = b.get(i..i + 32).ok_or(Falla::Danado)?;
        let nombre = c[..11].split(|b| *b == 0).next().unwrap_or_default();
        campos.push((crate::texto::descifrar(nombre).0, c[11], usize::from(c[16])));
        i += 32;
    }
    if campos.is_empty() || ancho == 0 || cabeza < 33 {
        return Err(Falla::Danado);
    }
    let datos = b.get(cabeza..).ok_or(Falla::Danado)?;
    // Se decide la codificación una vez, con todo: una casilla suelta no da para saberlo.
    let muestra = &datos[..datos.len().min(256 << 10)];
    let como = if std::str::from_utf8(muestra).is_ok() {
        encoding_rs::UTF_8
    } else {
        let mut adivina = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        adivina.feed(muestra, true);
        adivina.guess(None, chardetng::Utf8Detection::Allow)
    };
    let mut filas = Vec::new();
    for f in datos.chunks_exact(ancho).take(cuantas.min(MAX_FILAS)) {
        // Un asterisco delante es una fila borrada.
        if f[0] == b'*' {
            continue;
        }
        let mut va = 1;
        let mut fila = Vec::new();
        for (_, tipo, mide) in &campos {
            let crudo = f.get(va..va + mide).unwrap_or_default();
            va += mide;
            let texto = como.decode_without_bom_handling(crudo).0;
            let texto = texto.trim_matches([' ', '\0']);
            fila.push(match (tipo, texto.len()) {
                (b'D', 8) if texto.is_ascii() => {
                    format!("{}/{}/{}", &texto[6..], &texto[4..6], &texto[..4])
                }
                _ => texto.to_owned(),
            });
        }
        filas.push(fila);
    }
    Ok(Lectura::Hojas(vec![Hoja {
        nombre: String::new(),
        tabla: Tabla {
            columnas: campos.len() as u32,
            cabecera: campos.into_iter().map(|c| c.0).collect(),
            recortada: cuantas > MAX_FILAS,
            filas,
            faltan: false,
        },
    }]))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_columnas_salen_de_como_se_creo_la_tabla() {
        let c = columnas(
            "CREATE TABLE \"mis faros\"(id INTEGER PRIMARY KEY, \"a, b\" TEXT -- nota, con coma\n, [alto m] REAL DEFAULT (1+2), CONSTRAINT x UNIQUE(id, \"a, b\"))",
        );
        let nombres: Vec<_> = c.iter().map(|c| c.nombre.as_str()).collect();
        assert_eq!(nombres, ["id", "a, b", "alto m"]);
        assert!(c[0].es_la_fila && !c[1].es_la_fila);
    }

    #[test]
    fn un_numero_variable_no_se_sale() {
        assert_eq!(variable(&[0x81, 0x01], 0), Ok((129, 2)));
        assert_eq!(variable(&[0xff; 9], 0), Ok((u64::MAX, 9)));
        assert_eq!(variable(&[0x81], 0), Err(Falla::Danado));
    }
}
