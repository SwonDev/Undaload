//! Un aparato de casa sin ventana, para probar contra la app de LocalSend y medir. Solo habla con este Mac.
//!
//! `vecino recibir <carpeta> [puerto]` acepta todo lo que llegue.
//! `vecino enviar <ip:puerto> <rutas…>` manda y dice cuánto ha tardado.
//! `vecino estar <carpeta> <ip:puerto>` acepta todo y se presenta a otro, para salir en su lista.

use std::path::PathBuf;
use std::time::Instant;

use undaload_casa::vecindad::{Marcha, Opciones, Respuesta, Sentido, Vecindad};
use undaload_casa::{Identidad, Red};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let datos: Vec<String> = std::env::args().skip(1).collect();
    let datos: Vec<&str> = datos.iter().map(String::as_str).collect();
    let (orden, resto) = datos.split_first().ok_or("falta la orden")?;
    let carpeta = match *orden {
        "enviar" => std::env::temp_dir().join("vecino"),
        _ => PathBuf::from(resto.first().ok_or("falta la carpeta")?),
    };
    let puerto = match (*orden, resto.get(1)) {
        ("recibir", Some(p)) => Some(p.parse()?),
        _ => Some(53_400),
    };
    let (casa, mut llegan) = Vecindad::nueva(Opciones {
        identidad: Identidad::nueva()?,
        alias: "Undaload de prueba".to_owned(),
        llegada: Box::new(move || carpeta.clone()),
        conocidos: Vec::new(),
        guardar: Box::new(|_| {}),
        puerto,
        suyo: None,
    });
    casa.encender_en(vec![Red::propia()]);
    println!("{:?}", casa.mirar().borrow().estado);
    let mut foto = casa.mirar();
    if *orden == "enviar" {
        let a = casa.llamar(resto.first().ok_or("falta a quién")?).await?;
        let rutas = resto[1..].iter().map(PathBuf::from).collect();
        let antes = Instant::now();
        let id = casa.enviar(a, rutas, None);
        loop {
            foto.changed().await?;
            let f = foto.borrow_and_update().clone();
            let Some(t) = f.traslados.iter().find(|t| t.id == id) else {
                continue;
            };
            if matches!(t.marcha, Marcha::Hecho | Marcha::Fallo(_)) {
                let s = antes.elapsed().as_secs_f64();
                let mb = t.bytes as f64 / 1e6;
                println!(
                    "{:?}: {}/{} archivos, {mb:.0} MB en {s:.2} s, {:.0} MB/s",
                    t.marcha,
                    t.hechos,
                    t.archivos,
                    mb / s
                );
                return Ok(());
            }
        }
    }
    if *orden == "estar" {
        println!(
            "{:?}",
            casa.llamar(resto.get(1).ok_or("falta a quién")?).await
        );
    }
    let mut desde = Instant::now();
    loop {
        tokio::select! {
            cambia = foto.changed() => {
                cambia?;
                let f = foto.borrow_and_update().clone();
                for p in f.peticiones {
                    println!("pide {}: {} archivos, {:?}", p.de.nombre, p.archivos, p.texto);
                    desde = Instant::now();
                    casa.responder(p.id, Respuesta::Si);
                }
                for t in f.traslados.iter().filter(|t| t.sentido == Sentido::Entra) {
                    if let Marcha::Fallo(motivo) = &t.marcha {
                        println!("{}: {motivo}, {}/{}", t.titulo, t.hechos, t.archivos);
                        casa.quitar(t.id);
                    }
                }
            }
            Some(l) = llegan.recv() => {
                let s = desde.elapsed().as_secs_f64();
                let mb = l.bytes as f64 / 1e6;
                println!("llegado {} de {}: {mb:.0} MB en {s:.2} s, {:.0} MB/s", l.ruta.display(), l.de, mb / s);
            }
        }
    }
}
