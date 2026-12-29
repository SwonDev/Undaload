//! La app sin ventana, solo con el canal abierto, para comprobar que las piezas de fuera llegan hasta ella con la
//! firma y la caja de arena de verdad. La usa `scripts/probar-piezas.sh`, que la pone dentro de un paquete.
//!
//! `canal_de_prueba CARPETA SEGUNDOS`: los datos, vacíos, en `CARPETA`.

use std::path::Path;
use std::time::{Duration, Instant};

use undaload_ui::fuera;
use undaload_ui::runtime::{self, Entorno};
use undaload_ui::state::{Dialogo, State};

fn main() -> Result<(), String> {
    let mut argumentos = std::env::args().skip(1);
    let carpeta = argumentos.next().ok_or("falta la carpeta")?;
    let segundos = argumentos
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("faltan los segundos")?;
    let carpeta = Path::new(&carpeta);
    let mut s = State::default();
    s.entorno = Entorno::en(carpeta, &carpeta.join("Descargas"))?;
    fuera::empezar(&mut s);
    fuera::motores_leidos(&mut s);
    let fin = Instant::now() + Duration::from_secs(segundos);
    let mut dicho = String::new();
    while Instant::now() < fin {
        runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        if let Some(Dialogo::Anadir { texto, .. }) = &s.dialogo
            && texto.text != dicho
        {
            dicho.clone_from(&texto.text);
            println!("PROPUESTO {dicho}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
