//! Lo que recibe una extensión y lo que puede devolver.
//!
//! Lo que llega de ella no es de fiar: puede ser cualquier cosa. [`Salida::leer`] se queda con lo que está en el trato y de
//! lo demás dice qué falla, con palabras que sirven a la persona y a quien la tenga que arreglar.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use undaload_idioma::{t, tf};

use crate::ficha::{Clase, Ficha, Hace, Lee, a_la_vista};

const MAX_PIEZAS: usize = 12;
const MAX_FILAS: usize = 200;
const MAX_BARRAS: usize = 60;
const MAX_ORDENES: usize = 200;
const MAX_RESULTADOS: usize = 200;
const MAX_TEXTO: usize = 300;
/// Lo que puede guardar para la próxima vez.
pub const MAX_RECUERDA: usize = 16 * 1024;

/// Una descarga, como la ve una extensión. No lleva su carpeta, ni de dónde sale, ni quién la comparte.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Descarga {
    pub id: String,
    pub nombre: String,
    pub clase: String,
    pub estado: String,
    pub progreso: f64,
    pub tamano: Option<u64>,
    pub velocidad: u64,
    pub subida: u64,
    pub subido: u64,
    pub pares: Option<u32>,
    pub restante: Option<u64>,
    /// «2026-12-27T13:05», en la hora de la persona. Vacío, si no consta.
    pub anadida: String,
    pub acabada: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Suya {
    pub id: String,
    pub nombre: String,
    pub clase: String,
    pub tamano: Option<u64>,
    pub anadida: String,
    pub vista: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dia {
    pub dia: String,
    pub subido: u64,
    pub bajado: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disco {
    pub libre: u64,
    pub total: u64,
}

/// Todo lo que la app sabe y podría darle. Quien la llama ya ha quitado lo privado; [`Self::para`] deja solo lo que la
/// ficha ha declarado.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entrada {
    pub hoy: String,
    pub hora: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descargas: Option<Vec<Descarga>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biblioteca: Option<Vec<Suya>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compartido: Option<Vec<Dia>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disco: Option<Disco>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fila: Option<Descarga>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suceso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busca: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub respuesta: Option<String>,
    #[serde(default)]
    pub recuerda: serde_json::Map<String, Value>,
}

impl Entrada {
    /// Solo lo que esa ficha puede ver.
    #[must_use]
    pub fn para(mut self, ficha: &Ficha) -> Self {
        let lee = |que| ficha.lee.contains(&que);
        if !lee(Lee::Descargas) {
            self.descargas = None;
            self.fila = None;
        }
        if !lee(Lee::Biblioteca) {
            self.biblioteca = None;
        }
        if !lee(Lee::Compartido) {
            self.compartido = None;
        }
        if !lee(Lee::Disco) {
            self.disco = None;
        }
        if ficha.red.is_none() {
            self.busca = None;
            self.respuesta = None;
        }
        self
    }
}

/// Cómo se escribe un valor. Lo escribe la app, en el idioma de la persona.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formato {
    Bytes,
    BytesPorSegundo,
    #[default]
    Numero,
    Porcentaje,
    Segundos,
    Texto,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Numero(f64),
    Texto(String),
}

/// Lo que se pinta. Todo es texto o número: ni enlaces, ni imágenes, ni formato.
#[derive(Clone, Debug, PartialEq)]
pub enum Pieza {
    Cifra {
        titulo: String,
        valor: Valor,
        formato: Formato,
    },
    Barras {
        titulo: String,
        formato: Formato,
        datos: Vec<(String, f64)>,
    },
    Lista {
        titulo: String,
        /// Nombre y detalle.
        filas: Vec<(String, String)>,
    },
    Texto(String),
}

/// Algo que pide que se haga. Hacerlo o no es cosa de la app.
#[derive(Clone, Debug, PartialEq)]
pub enum Orden {
    /// Con una descarga, por su id: pausar, seguir, la primera o la última.
    Con(Hace, String),
    Etiquetar(String, String),
    Avisar(String),
    Copiar(String),
    /// Bytes por segundo; cero es sin límite.
    Limitar(u64),
    Tema(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resultado {
    pub nombre: String,
    pub tamano: Option<u64>,
    pub enlace: String,
}

/// Lo que ha devuelto, ya comprobado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Salida {
    pub piezas: Vec<Pieza>,
    pub columna: Option<(Valor, Formato)>,
    pub ordenes: Vec<Orden>,
    /// Solo en una fuente: la dirección que hay que pedir. Es de su servidor.
    pub pide: Option<String>,
    pub resultados: Vec<Resultado>,
    pub recuerda: Option<serde_json::Map<String, Value>>,
}

#[derive(Deserialize)]
struct PiezaJson {
    #[serde(default)]
    tipo: String,
    #[serde(default)]
    titulo: Option<String>,
    #[serde(default)]
    valor: Option<Value>,
    #[serde(default)]
    formato: Option<Formato>,
    #[serde(default)]
    datos: Vec<BTreeMap<String, Value>>,
    #[serde(default)]
    filas: Vec<BTreeMap<String, Value>>,
    #[serde(default)]
    texto: Option<Value>,
}

impl Salida {
    /// Lee lo que ha contestado esa extensión a esa entrada.
    ///
    /// # Errors
    /// Con lo primero que no está en el trato.
    pub fn leer(ficha: &Ficha, e: &Entrada, de: Value) -> Result<Self, String> {
        let Value::Object(mut de) = de else {
            return Err(t!("haz tiene que devolver un objeto").to_owned());
        };
        // `null` es no devolver nada; así se escribe solo cuando no hay `return`.
        de.retain(|_, v| !v.is_null());
        let mut s = Self::default();
        for (clave, v) in de {
            match clave.as_str() {
                "piezas" => s.piezas = piezas(v)?,
                "columna" => s.columna = Some(columna(&v)?),
                "ordenes" => s.ordenes = ordenes(ficha, e, &v)?,
                "pide" => s.pide = Some(pide(ficha, &v)?),
                "resultados" => s.resultados = resultados(&v)?,
                "recuerda" => s.recuerda = Some(recuerda(v)?),
                otra => {
                    let otra = a_la_vista(otra, 40);
                    return Err(tf!("devuelve «{otra}», que no existe"));
                }
            }
        }
        Ok(s)
    }

    /// ¿Ha devuelto lo que toca a su clase? En una regla o en una acción, nada también es una respuesta.
    ///
    /// # Errors
    /// Con lo que falta y cómo se escribe.
    pub fn completa(&self, clase: Clase, e: &Entrada) -> Result<(), String> {
        let falta = match clase {
            Clase::Medidor | Clase::Panel | Clase::Verbo => {
                self.piezas.is_empty().then_some("{ piezas: [ … ] }")
            }
            Clase::Columna => self
                .columna
                .is_none()
                .then_some("{ columna: { valor, formato } }"),
            Clase::Fuente if e.busca.is_some() => {
                self.pide.is_none().then_some("{ pide: \"http://…\" }")
            }
            _ => None,
        };
        falta.map_or(Ok(()), |f| Err(tf!("tiene que devolver {f}")))
    }
}

fn texto(v: &Value) -> Option<String> {
    let t = match v {
        Value::String(t) => a_la_vista(t, MAX_TEXTO),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(t)
}

fn numero(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

fn valor(v: Option<&Value>, titulo: &str) -> Result<Valor, String> {
    match v {
        Some(Value::String(t)) => Ok(Valor::Texto(a_la_vista(t, MAX_TEXTO))),
        // `NaN` se escribe `null` en JSON: aquí llega como si faltara.
        v => v.and_then(numero).map(Valor::Numero).ok_or_else(|| {
            tf!("«{titulo}» no tiene valor; tamano, pares, restante, anadida y acabada pueden faltar")
        }),
    }
}

fn piezas(v: Value) -> Result<Vec<Pieza>, String> {
    let dichas: Vec<PiezaJson> = serde_json::from_value(v)
        .map_err(|_| t!("«piezas» no es una lista de piezas").to_owned())?;
    if dichas.len() > MAX_PIEZAS {
        return Err(tf!("son más de {MAX_PIEZAS} piezas"));
    }
    dichas.into_iter().map(pieza).collect()
}

fn pieza(p: PiezaJson) -> Result<Pieza, String> {
    let titulo = a_la_vista(&p.titulo.unwrap_or_default(), 80);
    let formato = p.formato.unwrap_or_default();
    let dicho = |f: &BTreeMap<String, Value>, k: &str| f.get(k).and_then(texto);
    Ok(match p.tipo.as_str() {
        "cifra" => Pieza::Cifra {
            valor: valor(p.valor.as_ref(), &titulo)?,
            titulo,
            formato,
        },
        "barras" => {
            if p.datos.len() > MAX_BARRAS {
                return Err(tf!("«{titulo}» tiene más de {MAX_BARRAS} barras"));
            }
            let una = |d: &BTreeMap<String, Value>| {
                let v = d.get("valor").and_then(numero).ok_or_else(|| {
                    tf!("en las barras «{titulo}» hay un valor que no es un número; tamano puede faltar")
                })?;
                Ok((dicho(d, "nombre").unwrap_or_default(), v))
            };
            let datos = p.datos.iter().map(una).collect::<Result<_, String>>()?;
            Pieza::Barras {
                datos,
                titulo,
                formato,
            }
        }
        "lista" => Pieza::Lista {
            // Una lista larga se corta: nadie lee doscientas líneas en un panel.
            filas: p
                .filas
                .iter()
                .take(MAX_FILAS)
                .map(|f| {
                    let nombre = dicho(f, "nombre").unwrap_or_default();
                    (nombre, dicho(f, "detalle").unwrap_or_default())
                })
                .collect(),
            titulo,
        },
        "texto" => Pieza::Texto(p.texto.as_ref().and_then(texto).unwrap_or_default()),
        otra => {
            let otra = a_la_vista(otra, 40);
            return Err(tf!(
                "no hay una pieza «{otra}»: son cifra, barras, lista y texto"
            ));
        }
    })
}

fn columna(v: &Value) -> Result<(Valor, Formato), String> {
    let formato = match v.get("formato") {
        None | Some(Value::Null) => Formato::default(),
        Some(f) => Formato::deserialize(f)
            .map_err(|_| t!("el formato de la columna no existe").to_owned())?,
    };
    Ok((valor(v.get("valor"), t!("columna"))?, formato))
}

fn ordenes(ficha: &Ficha, e: &Entrada, v: &Value) -> Result<Vec<Orden>, String> {
    let v = v
        .as_array()
        .ok_or_else(|| t!("«ordenes» no es una lista").to_owned())?;
    if v.len() > MAX_ORDENES {
        return Err(tf!("son más de {MAX_ORDENES} órdenes"));
    }
    let hay: BTreeSet<&str> = e
        .descargas
        .iter()
        .flatten()
        .chain(&e.fila)
        .map(|d| d.id.as_str())
        .collect();
    let una = |o: &Value| {
        let que = o.get("que").and_then(Value::as_str).unwrap_or_default();
        let hace = Hace::de(que).ok_or_else(|| {
            let que = a_la_vista(que, 40);
            tf!("no hay una orden «{que}»")
        })?;
        if !ficha.hace.contains(&hace) {
            return Err(tf!("da la orden «{que}» y en «hace» no está"));
        }
        let fila = || {
            let id = o.get("fila").and_then(Value::as_str).unwrap_or_default();
            // Solo con lo que se le ha enseñado: un id inventado no vale.
            hay.contains(id)
                .then(|| id.to_owned())
                .ok_or_else(|| tf!("la orden «{que}» necesita en «fila» el id de una descarga"))
        };
        let dicho = |maximo| {
            let t = o.get("valor").and_then(Value::as_str);
            t.filter(|t| !t.trim().is_empty())
                .map(|t| {
                    // En lo que se copia puede haber varias líneas.
                    let lineas = t.lines().map(|l| a_la_vista(l, MAX_TEXTO));
                    let junto = lineas.collect::<Vec<_>>().join("\n");
                    junto.chars().take(maximo).collect::<String>()
                })
                .ok_or_else(|| tf!("la orden «{que}» necesita un texto en «valor»"))
        };
        Ok(match hace {
            Hace::Pausar | Hace::Seguir | Hace::Primero | Hace::Ultimo => Orden::Con(hace, fila()?),
            Hace::Etiquetar => Orden::Etiquetar(fila()?, a_la_vista(&dicho(40)?, 40)),
            Hace::Avisar => Orden::Avisar(a_la_vista(&dicho(MAX_TEXTO)?, MAX_TEXTO)),
            Hace::Copiar => Orden::Copiar(dicho(32 * 1024)?),
            Hace::Limitar => {
                let n = o.get("valor").and_then(numero).filter(|n| *n >= 0.0);
                Orden::Limitar(n.ok_or_else(|| {
                    t!("«limitar» necesita en «valor» los bytes por segundo; 0 es sin límite")
                        .to_owned()
                })? as u64)
            }
            Hace::Tema => Orden::Tema(a_la_vista(&dicho(40)?, 40)),
        })
    };
    let mut todas = Vec::with_capacity(v.len());
    for o in v {
        let o = una(o)?;
        // La misma dos veces es una.
        if !todas.contains(&o) {
            todas.push(o);
        }
    }
    Ok(todas)
}

/// La dirección tiene que ser de su servidor, tal cual: es lo que la persona ha aceptado.
fn pide(ficha: &Ficha, v: &Value) -> Result<String, String> {
    let suyo = ficha.red.as_deref().unwrap_or_default();
    let mal = || tf!("solo puede pedir a http://{suyo} o https://{suyo}");
    let d = v.as_str().ok_or_else(mal)?;
    let resto = d
        .strip_prefix("https://")
        .or_else(|| d.strip_prefix("http://"))
        .ok_or_else(mal)?;
    let fin = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let limpia =
        d.len() <= 2_000 && !d.contains(|c: char| c.is_control() || c.is_whitespace() || c == '\\');
    if suyo.is_empty() || !limpia || !resto[..fin].eq_ignore_ascii_case(suyo) {
        return Err(mal());
    }
    Ok(d.to_owned())
}

fn resultados(v: &Value) -> Result<Vec<Resultado>, String> {
    let v = v
        .as_array()
        .ok_or_else(|| t!("«resultados» no es una lista").to_owned())?;
    // Lo que no tenga nombre o adónde ir no es un resultado. A dónde lleva se mira después, como en las demás fuentes.
    let uno = |r: &Value| {
        let nombre = r.get("nombre").and_then(texto).filter(|n| !n.is_empty())?;
        let enlace = r.get("enlace").and_then(Value::as_str)?.trim();
        (!enlace.is_empty() && enlace.len() <= 4_000).then(|| Resultado {
            nombre,
            tamano: r.get("tamano").and_then(numero).map(|n| n.max(0.0) as u64),
            enlace: enlace.to_owned(),
        })
    };
    Ok(v.iter().filter_map(uno).take(MAX_RESULTADOS).collect())
}

fn recuerda(v: Value) -> Result<serde_json::Map<String, Value>, String> {
    let Value::Object(m) = v else {
        return Err(t!("«recuerda» tiene que ser un objeto: { mejor: 12 }").to_owned());
    };
    if serde_json::to_string(&m).map_or(usize::MAX, |t| t.len()) > MAX_RECUERDA {
        return Err(t!("quiere recordar demasiado: caben 16 KB").to_owned());
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ficha::Extension;

    fn ficha(clase: &str, lee: &str, hace: &str, red: &str) -> Ficha {
        let t = format!(
            "nombre: x\nclase: {clase}\nlee: {lee}\nhace: {hace}\nred: {red}\n---\nfunction haz(e) {{}}\n"
        );
        Extension::leer(&t).expect("vale").ficha
    }

    fn entrada() -> Entrada {
        let d = |id: &str| Descarga {
            id: id.into(),
            nombre: "Faro".into(),
            ..Descarga::default()
        };
        Entrada {
            descargas: Some(vec![d("d1"), d("d2")]),
            biblioteca: Some(vec![]),
            compartido: Some(vec![]),
            disco: Some(Disco::default()),
            fila: Some(d("d1")),
            busca: Some("faro".into()),
            ..Entrada::default()
        }
    }

    #[test]
    fn solo_llega_lo_declarado() {
        let ve = |clase: &str, lee: &str, red: &str| {
            let f = ficha(clase, lee, "nada", red);
            let v = serde_json::to_value(entrada().para(&f)).unwrap();
            let suyas: BTreeSet<String> = v.as_object().unwrap().keys().cloned().collect();
            // Estas las tienen todas.
            let de_todas: BTreeSet<String> = ["hoy", "hora", "recuerda"].map(str::to_owned).into();
            assert!(de_todas.is_subset(&suyas));
            suyas.difference(&de_todas).cloned().collect::<Vec<_>>()
        };
        assert_eq!(ve("medidor", "disco", "nada"), ["disco"]);
        assert_eq!(ve("fuente", "nada", "a.example"), ["busca"]);
        assert_eq!(ve("columna", "descargas", "nada"), ["descargas", "fila"]);
        assert!(ve("panel", "nada", "nada").is_empty());
    }

    #[test]
    fn una_orden_sin_permiso_inventada_o_sobre_lo_que_no_ve_no_pasa() {
        let f = ficha("regla", "descargas", "pausar, avisar", "nada");
        let e = entrada();
        let de = |v: Value| Salida::leer(&f, &e, json!({"ordenes": v})).map(|s| s.ordenes);
        assert_eq!(
            de(json!([{"que": "pausar", "fila": "d2"}, {"que": "pausar", "fila": "d2"}])),
            Ok(vec![Orden::Con(Hace::Pausar, "d2".into())])
        );
        for malo in [
            json!([{"que": "borrar", "fila": "d1"}]),
            json!([{"que": "limitar", "valor": 0}]),
            json!([{"que": "pausar", "fila": "d9"}]),
            json!([{"que": "pausar"}]),
            json!([{"que": "avisar", "valor": " "}]),
            json!("pausar"),
            json!(vec![
                json!({"que": "avisar", "valor": "x"});
                MAX_ORDENES + 1
            ]),
        ] {
            assert!(de(malo.clone()).is_err(), "{malo}");
        }
    }

    #[test]
    fn una_fuente_solo_pide_a_su_servidor() {
        let f = ficha("fuente", "nada", "nada", "192.168.1.50:8080");
        let e = entrada();
        let de = |d: &str| Salida::leer(&f, &e, json!({"pide": d})).map(|s| s.pide);
        assert!(de("http://192.168.1.50:8080/buscar?q=a%20b").is_ok());
        assert!(de("https://192.168.1.50:8080").is_ok());
        for malo in [
            "http://192.168.1.50/buscar",
            "http://192.168.1.50:8080@malo.example/",
            "http://192.168.1.50:8080.malo.example/",
            "http://malo.example/?http://192.168.1.50:8080/",
            "http://malo.example#192.168.1.50:8080",
            "http://192.168.1.50:8080\\@malo.example/",
            "file:///etc/passwd",
            "http://192.168.1.50:8080/a b",
            "http://192.168.1.50:8080/a\nHost: x",
        ] {
            assert!(de(malo).is_err(), "{malo}");
        }
        let sin_red = ficha("panel", "nada", "nada", "nada");
        assert!(Salida::leer(&sin_red, &e, json!({"pide": "http://a.example/"})).is_err());
    }

    #[test]
    fn lo_que_se_pinta_es_texto_a_la_vista_y_numeros_de_verdad() {
        let f = ficha("panel", "nada", "nada", "nada");
        let e = entrada();
        let de = |v: Value| Salida::leer(&f, &e, json!({"piezas": [v]})).map(|s| s.piezas);
        assert_eq!(
            de(
                json!({"tipo": "lista", "titulo": "a\nb", "filas": [{"nombre": "x\u{202e}y", "detalle": 3}]})
            ),
            Ok(vec![Pieza::Lista {
                titulo: "a b".into(),
                filas: vec![("xy".into(), "3".into())]
            }])
        );
        for malo in [
            json!({"tipo": "cifra", "titulo": "x"}),
            json!({"tipo": "cifra", "valor": null}),
            json!({"tipo": "barras", "datos": [{"nombre": "a", "valor": null}]}),
            json!({"tipo": "web", "url": "http://a.example"}),
            json!({"tipo": "cifra", "valor": 1, "formato": "html"}),
        ] {
            assert!(de(malo.clone()).is_err(), "{malo}");
        }
        assert!(Salida::leer(&f, &e, json!({"abre": "x"})).is_err());
        assert!(Salida::leer(&f, &e, json!([])).is_err());
        assert!(Salida::leer(&f, &e, json!({"piezas": null})).is_ok());
    }

    #[test]
    fn lo_que_recuerda_tiene_tope_y_es_un_objeto() {
        let f = ficha("medidor", "nada", "nada", "nada");
        let de = |v: Value| Salida::leer(&f, &entrada(), json!({"recuerda": v}));
        assert!(de(json!({"mejor": 12})).is_ok());
        assert!(de(json!(12)).is_err());
        assert!(de(json!({"x": "a".repeat(MAX_RECUERDA)})).is_err());
    }
}
