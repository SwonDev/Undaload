//! La app, llamada desde la Terminal o por otro asistente: `undaload usa` y `undaload mcp`. No abre ninguna ventana: habla con la que
//! esté abierta.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;

use serde_json::{Value, json};
use undaload_engines::fallos::{Diciendo as _, en_frase};

use super::ENCHUFE;

/// Si la han llamado para esto, lo hace y dice con qué se acaba.
#[must_use]
pub fn atender() -> Option<i32> {
    let mut palabras = std::env::args().skip(1);
    let hace: fn(&[String]) -> Result<bool, String> = match palabras.next()?.as_str() {
        "mcp" => |_| pasar().map(|()| true),
        "usa" => usar,
        _ => return None,
    };
    crate::idioma::empezar(crate::idioma::del_mac());
    let palabras: Vec<String> = palabras.collect();
    Some(match hace(&palabras) {
        Ok(bien) => i32::from(!bien),
        Err(motivo) => {
            eprintln!("{motivo}");
            1
        }
    })
}

fn conectar() -> Result<UnixStream, String> {
    let ruta = crate::runtime::carpeta_de_datos().map(|c| c.join(ENCHUFE));
    ruta.and_then(|r| UnixStream::connect(r).ok()).ok_or_else(|| {
        t!("Undaload no contesta. Ábrela y enciende «Desde la Terminal y otros asistentes» en Ajustes.").to_owned()
    })
}

/// Lo que dice el otro asistente va a la app, y lo de ella, a él.
fn pasar() -> Result<(), String> {
    let hacia_la_app = conectar()?;
    let de_la_app = hacia_la_app.try_clone().map_err(|e| en_frase(e.into()))?;
    std::thread::spawn(move || {
        let mut hacia_la_app = hacia_la_app;
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut hacia_la_app);
        // Ha acabado de pedir; lo que falte por contestar aún puede llegar.
        let _ = hacia_la_app.shutdown(std::net::Shutdown::Write);
    });
    let mut sale = std::io::stdout().lock();
    for linea in BufReader::new(de_la_app).split(b'\n') {
        let Ok(mut linea) = linea else { break };
        linea.push(b'\n');
        // Sin nadie que lo lea, se acaba.
        if sale.write_all(&linea).and_then(|()| sale.flush()).is_err() {
            break;
        }
    }
    Ok(())
}

/// Una conversación con la app, de una en una.
struct Linea {
    va: UnixStream,
    llega: BufReader<UnixStream>,
}

impl Linea {
    fn abrir() -> Result<Self, String> {
        let va = conectar()?;
        let llega = BufReader::new(va.try_clone().map_err(|e| en_frase(e.into()))?);
        let mut suya = Self { va, llega };
        suya.pedir(
            "initialize",
            &json!({"protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "Terminal", "version": env!("CARGO_PKG_VERSION")}}),
        )?;
        Ok(suya)
    }

    fn pedir(&mut self, que: &str, con: &Value) -> Result<Value, String> {
        let se_corta = t!("Undaload ha dejado de contestar.");
        let pide = json!({"jsonrpc": "2.0", "id": 1, "method": que, "params": con});
        writeln!(self.va, "{pide}").diciendo("puerta", se_corta)?;
        let mut linea = String::new();
        self.llega
            .read_line(&mut linea)
            .diciendo("puerta", se_corta)?;
        let dice: Value = serde_json::from_str(&linea).diciendo("puerta", se_corta)?;
        Ok(dice["result"].clone())
    }
}

/// `undaload usa` dice qué se puede pedir; `undaload usa buscar titulo=Dune tipo=libro` lo pide. Falso si no se ha hecho.
fn usar(palabras: &[String]) -> Result<bool, String> {
    let mut linea = Linea::abrir()?;
    let hay = linea.pedir("tools/list", &json!({}))?;
    let hay = hay["tools"].as_array().cloned().unwrap_or_default();
    let Some((cual, datos)) = palabras.split_first() else {
        println!("{}", ayuda(&hay));
        return Ok(true);
    };
    let suya = hay.iter().find(|h| h["name"] == **cual);
    let suya =
        suya.ok_or_else(|| tf!("No hay ninguna orden «{cual}». Con «undaload usa» salen todas."))?;
    let argumentos = leer(&suya["inputSchema"], datos)?;
    let dice = linea.pedir(
        "tools/call",
        &json!({"name": cual, "arguments": argumentos}),
    )?;
    println!(
        "{}",
        dice["content"][0]["text"].as_str().unwrap_or_default()
    );
    Ok(dice["isError"] != true)
}

/// Todas, con lo primero que se dice de cada una y sus datos.
fn ayuda(hay: &[Value]) -> String {
    let una = |h: &Value| {
        let dice = h["description"].as_str().unwrap_or_default();
        let corta = dice.split_inclusive(". ").next().unwrap_or(dice).trim();
        let datos = campos(&h["inputSchema"]).join(" ");
        format!(
            "{} {datos}\n    {corta}",
            h["name"].as_str().unwrap_or_default()
        )
    };
    let todas: Vec<String> = hay.iter().map(una).collect();
    format!(
        "{}\n\n{}",
        t!(
            "undaload usa ORDEN campo=valor…   Por ejemplo: undaload usa buscar titulo=\"Metropolis\" tipo=pelicula"
        ),
        todas.join("\n")
    )
}

fn campos(esquema: &Value) -> Vec<String> {
    let suyos = esquema["properties"].as_object();
    suyos.map_or_else(Vec::new, |c| c.keys().map(|k| format!("{k}=")).collect())
}

/// `campo=valor`, con cada valor como lo pide la orden, o todo junto en JSON.
fn leer(esquema: &Value, datos: &[String]) -> Result<Value, String> {
    if let [todo] = datos
        && todo.starts_with('{')
    {
        return serde_json::from_str(todo).map_err(|_| t!("Ese JSON no se entiende.").to_owned());
    }
    let mut sale = serde_json::Map::new();
    for dato in datos {
        let (campo, valor) = dato
            .split_once('=')
            .ok_or_else(|| tf!("«{dato}» no se entiende: va como campo=valor."))?;
        let suyo = &esquema["properties"][campo];
        if suyo.is_null() {
            let hay = campos(esquema).join(" ");
            return Err(tf!("Esa orden no lleva «{campo}». Lleva: {hay}"));
        }
        let no = || tf!("«{valor}» no vale para «{campo}».");
        let valor = match suyo["type"].as_str() {
            Some("integer") => json!(valor.parse::<i64>().map_err(|_| no())?),
            Some("number") => json!(valor.parse::<f64>().map_err(|_| no())?),
            Some("boolean") => match valor.to_lowercase().as_str() {
                "sí" | "si" | "yes" | "true" | "1" => json!(true),
                "no" | "false" | "0" => json!(false),
                _ => return Err(no()),
            },
            Some("array") => json!(valor.split(',').map(str::trim).collect::<Vec<_>>()),
            _ => json!(valor),
        };
        sale.insert(campo.to_owned(), valor);
    }
    Ok(Value::Object(sale))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn palabras(que: &[&str]) -> Vec<String> {
        que.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn cada_dato_va_como_lo_pide_la_orden() {
        let buscar = super::super::protocolo::HERRAMIENTAS
            .iter()
            .find(|h| h["name"] == "buscar")
            .expect("está");
        let e = &buscar["inputSchema"];
        let dice = leer(
            e,
            &palabras(&["titulo=El Quijote=II", "ano=1605", "tema=a, b"]),
        );
        assert_eq!(
            dice.expect("vale"),
            json!({"titulo": "El Quijote=II", "ano": 1605, "tema": ["a", "b"]})
        );
        assert_eq!(
            leer(e, &palabras(&["{\"titulo\":\"x\"}"])).expect("vale")["titulo"],
            "x"
        );
        for mal in ["titulo", "ano=ayer", "color=rojo", "{no"] {
            assert!(leer(e, &palabras(&[mal])).is_err(), "{mal}");
        }
    }

    #[test]
    fn la_ayuda_las_dice_todas() {
        let hay = &super::super::protocolo::HERRAMIENTAS;
        let dice = ayuda(hay);
        assert!(
            hay.len() > 20
                && hay
                    .iter()
                    .all(|h| dice.contains(h["name"].as_str().expect("nombre")))
        );
    }
}
