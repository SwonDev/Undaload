//! Tablas de texto (CSV, TSV) y JSON.

use serde::{Deserialize, Serialize};

const MAX_FILAS: usize = 200_000;
const MAX_COLUMNAS: usize = 512;
const MAX_CASILLAS: usize = 3_000_000;
const MAX_NUDOS: usize = 400_000;
/// Llaves y corchetes abiertos a la vez.
const MAX_HONDO: usize = 512;

/// Filas y columnas de texto.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tabla {
    /// Los nombres de las columnas; vacío si no los trae.
    pub cabecera: Vec<String>,
    /// Las filas. Las cortas se dejan cortas.
    pub filas: Vec<Vec<String>>,
    /// Columnas de la fila más larga.
    pub columnas: u32,
    /// Trae más de lo que se enseña.
    pub recortada: bool,
    /// Falta algo que no se ha podido leer: el archivo está dañado.
    #[serde(default)]
    pub faltan: bool,
}

impl Tabla {
    /// Decide si la primera fila son los nombres de las columnas, y cuenta.
    pub(crate) fn de_filas(mut filas: Vec<Vec<String>>, recortada: bool) -> Self {
        let columnas = filas.iter().map(Vec::len).max().unwrap_or(0) as u32;
        let hay_nombres = filas.len() > 1 && {
            let (primera, resto) = (&filas[0], &filas[1..filas.len().min(20)]);
            let llena = primera.iter().filter(|c| !c.trim().is_empty()).count() * 2 > primera.len();
            let sin_numeros = primera.iter().all(|c| numero(c).is_none());
            let mut unicos: Vec<&String> = primera.iter().collect();
            unicos.sort_unstable();
            unicos.dedup();
            // Debajo de un nombre hay otra cosa: números, o textos que no se parecen en lo largo.
            let distinta = (0..primera.len()).any(|i| {
                resto.iter().filter_map(|f| f.get(i)).any(|c| {
                    numero(c).is_some() || c.chars().count() > primera[i].chars().count() * 2
                })
            });
            llena && sin_numeros && unicos.len() == primera.len() && (distinta || resto.len() > 1)
        };
        let cabecera = if hay_nombres {
            filas.remove(0)
        } else {
            Vec::new()
        };
        Self {
            cabecera,
            filas,
            columnas,
            recortada,
            faltan: false,
        }
    }
}

/// El número que hay escrito en una casilla, en español o en inglés: «1.234,5», «1,234.5», «12 %», «-3».
#[must_use]
pub fn numero(casilla: &str) -> Option<f64> {
    let c = casilla.trim();
    let c = c
        .trim_start_matches(['$', '€', '£'])
        .trim_end_matches(['%', '€', '$', '£'])
        .trim();
    if c.is_empty() || c.len() > 40 || !c.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if !c
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'-' | b'+' | b'e' | b'E' | b' '))
    {
        return None;
    }
    let (coma, punto) = (c.rfind(','), c.rfind('.'));
    let limpio = match (coma, punto) {
        // El que va el último separa los decimales.
        (Some(coma), Some(punto)) if coma > punto => c.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => c.replace(',', ""),
        (Some(_), None) if c.matches(',').count() > 1 => c.replace(',', ""),
        (Some(_), None) => c.replace(',', "."),
        (None, Some(_)) if c.matches('.').count() > 1 => c.replace('.', ""),
        _ => c.to_owned(),
    };
    limpio.replace(' ', "").parse().ok()
}

/// Lee un CSV. De un TSV ya se sabe el separador; si no, se mira cuál reparte igual todas las filas.
pub(crate) fn tabla(contenido: &str, con_tabulador: bool, cortado: bool) -> Option<Tabla> {
    // Excel escribe en la primera línea con qué separa.
    let (dicho, contenido) = match contenido.strip_prefix("sep=") {
        Some(resto) => (resto.chars().next(), resto.split_once('\n')?.1),
        None => (None, contenido),
    };
    let separador = if con_tabulador {
        '\t'
    } else {
        dicho.unwrap_or_else(|| separador(contenido))
    };
    let mut filas: Vec<Vec<String>> = Vec::new();
    let mut fila: Vec<String> = Vec::new();
    let mut casilla = String::new();
    let (mut entre_comillas, mut casillas, mut recortada) = (false, 0, cortado);
    let mut letras = contenido.chars().peekable();
    while let Some(c) = letras.next() {
        if entre_comillas {
            match c {
                '"' if letras.peek() == Some(&'"') => {
                    letras.next();
                    casilla.push('"');
                }
                '"' => entre_comillas = false,
                c => casilla.push(c),
            }
            continue;
        }
        match c {
            '"' if casilla.is_empty() => entre_comillas = true,
            c if c == separador || c == '\n' => {
                if fila.len() < MAX_COLUMNAS {
                    fila.push(std::mem::take(&mut casilla));
                    casillas += 1;
                } else {
                    casilla.clear();
                    recortada = true;
                }
                if c == '\n' {
                    if fila.iter().any(|c| !c.is_empty()) {
                        filas.push(std::mem::take(&mut fila));
                    }
                    fila.clear();
                    if filas.len() >= MAX_FILAS || casillas >= MAX_CASILLAS {
                        recortada |= letras.peek().is_some();
                        break;
                    }
                }
            }
            c => casilla.push(c),
        }
    }
    if !casilla.is_empty() || !fila.is_empty() {
        fila.push(casilla);
        filas.push(fila);
    }
    (!filas.is_empty()).then(|| Tabla::de_filas(filas, recortada))
}

fn separador(contenido: &str) -> char {
    const POSIBLES: [char; 4] = [',', ';', '\t', '|'];
    let muestra: Vec<&str> = contenido
        .lines()
        .take(50)
        .filter(|l| !l.is_empty())
        .collect();
    let cuenta = |linea: &str, s: char| {
        let mut dentro = false;
        linea
            .chars()
            .filter(|c| {
                dentro ^= *c == '"';
                !dentro && *c == s
            })
            .count()
    };
    POSIBLES
        .into_iter()
        .max_by_key(|s| {
            let cuentas: Vec<usize> = muestra.iter().map(|l| cuenta(l, *s)).collect();
            let primera = cuentas.first().copied().unwrap_or(0);
            let iguales = cuentas.iter().filter(|c| **c == primera).count();
            // Que reparta igual todas las filas vale más que repartir mucho.
            (primera > 0).then_some((iguales * 100 / muestra.len().max(1), primera))
        })
        .unwrap_or(',')
}

/// Lo que hay en un sitio de un JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Valor {
    /// Un texto, ya sin sus escapes.
    Texto(String),
    /// Un número, como está escrito.
    Numero(String),
    /// Sí o no.
    Logico(bool),
    /// Nada.
    Nulo,
    /// Una lista, con cuántas cosas trae.
    Lista(u32),
    /// Un objeto, con cuántas cosas trae.
    Objeto(u32),
}

/// Una línea de un JSON desplegado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nudo {
    /// Lo hondo que está.
    pub hondo: u16,
    /// Su nombre, si es de un objeto.
    pub clave: Option<String>,
    /// Lo que vale.
    pub valor: Valor,
    /// Cuántas líneas hay por debajo de él: plegarlo es saltárselas.
    pub debajo: u32,
}

/// Un JSON, en líneas.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Json {
    /// Las líneas, en su orden.
    pub nudos: Vec<Nudo>,
    /// Trae más de lo que se enseña.
    pub recortado: bool,
}

struct Lector<'a> {
    b: &'a str,
    i: usize,
}

impl Lector<'_> {
    fn mira(&mut self) -> Option<u8> {
        loop {
            let b = *self.b.as_bytes().get(self.i)?;
            match b {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                // Los de configuración llevan comentarios.
                b'/' if self.b[self.i..].starts_with("//") => {
                    self.i += self.b[self.i..].find('\n').unwrap_or(self.b.len() - self.i);
                }
                b'/' if self.b[self.i..].starts_with("/*") => {
                    self.i += self.b[self.i..].find("*/")? + 2;
                }
                b => return Some(b),
            }
        }
    }

    fn come(&mut self, b: u8) -> Option<()> {
        (self.mira()? == b).then(|| self.i += 1)
    }

    fn texto(&mut self) -> Option<String> {
        self.come(b'"')?;
        let mut dicho = String::new();
        loop {
            let resto = &self.b[self.i..];
            let hasta = resto.find(['"', '\\'])?;
            dicho.push_str(&resto[..hasta]);
            self.i += hasta + 1;
            if resto.as_bytes()[hasta] == b'"' {
                return Some(dicho);
            }
            let escape = *self.b.as_bytes().get(self.i)?;
            self.i += 1;
            dicho.push(match escape {
                b'n' => '\n',
                b't' => '\t',
                b'r' => '\r',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'u' => {
                    let alto = self.cuatro()?;
                    if (0xd800..0xdc00).contains(&alto) && self.b[self.i..].starts_with("\\u") {
                        self.i += 2;
                        let bajo = self.cuatro()?;
                        let n =
                            0x10000 + ((alto - 0xd800) << 10) + (bajo.wrapping_sub(0xdc00) & 0x3ff);
                        char::from_u32(n).unwrap_or('\u{fffd}')
                    } else {
                        char::from_u32(alto).unwrap_or('\u{fffd}')
                    }
                }
                b if b.is_ascii() => b as char,
                _ => return None,
            });
        }
    }

    fn cuatro(&mut self) -> Option<u32> {
        let n = u32::from_str_radix(self.b.get(self.i..self.i + 4)?, 16).ok()?;
        self.i += 4;
        Some(n)
    }

    fn suelto(&mut self) -> Option<Valor> {
        let resto = &self.b[self.i..];
        let fin = resto
            .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '+' | '.'))
            .unwrap_or(resto.len());
        let dicho = &resto[..fin];
        self.i += fin;
        Some(match dicho {
            "true" => Valor::Logico(true),
            "false" => Valor::Logico(false),
            "null" => Valor::Nulo,
            n if n.parse::<f64>().is_ok() => Valor::Numero(n.to_owned()),
            _ => return None,
        })
    }
}

/// Lee un JSON, o uno en cada línea. Nada si está mal escrito: entonces se enseña como texto.
pub(crate) fn json(contenido: &str, varios: bool) -> Option<Json> {
    let mut l = Lector { b: contenido, i: 0 };
    let mut j = Json::default();
    // De los que están abiertos, su línea y si son un objeto.
    let mut abiertos: Vec<(usize, bool)> = Vec::new();
    if varios {
        j.nudos.push(Nudo {
            hondo: 0,
            clave: None,
            valor: Valor::Lista(0),
            debajo: 0,
        });
    }
    let base = u16::from(varios);
    'cosas: while let Some(b) = l.mira() {
        if abiertos.is_empty() && !varios && !j.nudos.is_empty() {
            // Hay algo detrás de un JSON ya cerrado.
            return None;
        }
        if j.nudos.len() >= MAX_NUDOS {
            j.recortado = true;
            break;
        }
        let clave = match abiertos.last() {
            Some((_, true)) if b != b'}' => {
                let clave = l.texto()?;
                l.come(b':')?;
                Some(clave)
            }
            _ => None,
        };
        let b = l.mira()?;
        let cierra = matches!(b, b'}' | b']');
        if !cierra {
            let hondo = u16::try_from(abiertos.len()).ok()? + base;
            let valor = match b {
                b'{' | b'[' => {
                    l.i += 1;
                    if abiertos.len() >= MAX_HONDO {
                        return None;
                    }
                    if b == b'{' {
                        Valor::Objeto(0)
                    } else {
                        Valor::Lista(0)
                    }
                }
                b'"' => Valor::Texto(l.texto()?),
                _ => l.suelto()?,
            };
            let padre = abiertos.last().map(|a| a.0).or(varios.then_some(0));
            if let Some(Valor::Lista(n) | Valor::Objeto(n)) = padre.map(|p| &mut j.nudos[p].valor) {
                *n += 1;
            }
            j.nudos.push(Nudo {
                hondo,
                clave,
                valor,
                debajo: 0,
            });
            if matches!(b, b'{' | b'[') {
                abiertos.push((j.nudos.len() - 1, b == b'{'));
                continue;
            }
        }
        // Detrás de un valor va una coma o el cierre de quien lo lleva.
        loop {
            let Some((quien, objeto)) = abiertos.last().copied() else {
                continue 'cosas;
            };
            match l.mira()? {
                b',' => {
                    l.i += 1;
                    continue 'cosas;
                }
                b if b == if objeto { b'}' } else { b']' } => {
                    l.i += 1;
                    abiertos.pop();
                    j.nudos[quien].debajo = (j.nudos.len() - 1 - quien) as u32;
                }
                _ => return None,
            }
        }
    }
    if !j.recortado && !abiertos.is_empty() {
        return None;
    }
    for (quien, _) in abiertos {
        j.nudos[quien].debajo = (j.nudos.len() - 1 - quien) as u32;
    }
    if varios {
        j.nudos[0].debajo = (j.nudos.len() - 1) as u32;
    }
    (j.nudos.len() > usize::from(varios)).then_some(j)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_csv_se_reparte_como_lo_escribio_quien_lo_hizo() {
        let t = tabla(
            "nombre;precio;nota\n\"Pan; de pueblo\";1.234,50;\"dijo \"\"hola\"\"\ny se fue\"\nLeche;0,99\n",
            false,
            false,
        )
        .expect("tabla");
        assert_eq!(t.cabecera, ["nombre", "precio", "nota"]);
        assert_eq!(t.filas[0][0], "Pan; de pueblo");
        assert_eq!(t.filas[0][2], "dijo \"hola\"\ny se fue");
        assert_eq!((t.filas[1].len(), t.columnas), (2, 3));
        assert_eq!(numero(&t.filas[0][1]), Some(1234.5));
        assert_eq!(numero("1,234.5"), Some(1234.5));
        assert_eq!(numero("12 %"), Some(12.0));
        assert_eq!(numero("2026-12-23"), None);
        assert_eq!(numero("e"), None);
        let sin_nombres = tabla("1,2,3\n4,5,6\n", false, false).expect("tabla");
        assert!(sin_nombres.cabecera.is_empty() && sin_nombres.filas.len() == 2);
        // Una comilla sin cerrar no pierde nada ni se cuelga.
        assert!(tabla("a,b\n\"c,d\n", false, false).is_some());
        assert!(tabla("", false, false).is_none());
    }

    #[test]
    fn un_json_se_despliega_en_lineas_que_se_pueden_plegar() {
        let j = json(
            r#"{"a": [1, 2.50, {"b": null}], "ñ": "x\u00e9\ud83c\udf0a\n", "c": {}, "d": 12345678901234567890}"#,
            false,
        )
        .expect("json");
        let v = |i: usize| &j.nudos[i].valor;
        assert_eq!(j.nudos.len(), 9);
        assert_eq!((v(0), j.nudos[0].debajo), (&Valor::Objeto(4), 8));
        assert_eq!((v(1), j.nudos[1].debajo), (&Valor::Lista(3), 4));
        assert_eq!(v(3), &Valor::Numero("2.50".into()));
        assert_eq!(v(6), &Valor::Texto("xé🌊\n".into()));
        assert_eq!(v(8), &Valor::Numero("12345678901234567890".into()));
        assert_eq!(j.nudos[5].hondo, 3);
        for malo in [
            "{",
            "[1,",
            "{\"a\" 1}",
            "[1] 2",
            "{a:1}",
            "[\"\\u12\"]",
            "",
            "[}",
            "{]",
        ] {
            assert!(json(malo, false).is_none(), "{malo}");
        }
        assert!(json(&"[".repeat(1_000_000), false).is_none());
        let hondo = format!("{}{}", "[".repeat(500), "]".repeat(500));
        assert_eq!(json(&hondo, false).expect("hondo").nudos.len(), 500);
        let lineas = json("{\"a\":1}\n{\"a\":2}\n", true).expect("líneas");
        assert_eq!(lineas.nudos[0].valor, Valor::Lista(2));
        assert_eq!(lineas.nudos.len(), 5);
        assert!(json("[1,2,]", false).is_some(), "la coma de más se perdona");
    }
}
