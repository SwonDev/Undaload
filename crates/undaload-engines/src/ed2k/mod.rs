//! Lo que Undaload habla por su cuenta con los servidores eD2k: comprobar cuáles hay y buscar en todos
//! a la vez. De descargar, compartir y Kad se encarga `amuled`.

mod cosecha;
mod nombres;
pub(crate) mod por_tor;
mod preguntar;
mod protocolo;
pub mod servidores;

pub(crate) use cosecha::Cosecha;
pub use nombres::{Aviso, Nombres};
pub use preguntar::{Contador, Hallazgo, Resumen, preguntar};
pub(crate) use protocolo::POR_MENSAJE;
pub use protocolo::{Pregunta, Tipo};

#[cfg(test)]
mod en_vivo {
    use std::collections::HashSet;

    use super::{Cosecha, Pregunta, Tipo, preguntar, servidores};

    /// Lo que dan hoy los servidores a cada línea del archivo `UNDALOAD_PREGUNTAS`, en `UNDALOAD_SALIDA`: nombre,
    /// tamaño y cuántos lo tienen, sin huellas ni direcciones. Con eso se completa la batería de lo recomendado.
    #[tokio::test]
    #[ignore = "usa la red: pregunta a los servidores eD2k"]
    async fn recoger_lo_que_dan_los_servidores() {
        let ruta = |variable: &str| std::env::var_os(variable).expect("dice dónde");
        let preguntas = std::fs::read_to_string(ruta("UNDALOAD_PREGUNTAS")).expect("se lee");
        let config = std::env::temp_dir().join(format!("undaload-recoger-{}", std::process::id()));
        std::fs::create_dir_all(&config).expect("hay sitio");
        let hoy = servidores::poner_al_dia(&config, true, |_| false).await;
        std::fs::remove_dir_all(&config).expect("se quita");
        let vivos: Vec<_> = hoy
            .expect("hay servidores")
            .servidores
            .iter()
            .filter(|s| s.estado.is_some())
            .map(|s| s.entrada.direccion)
            .collect();
        let mut salida = serde_json::Map::new();
        for texto in preguntas.lines().filter(|l| !l.trim().is_empty()) {
            let pregunta = Pregunta::leer(texto).expect("pide algo");
            let mut cosecha = Cosecha::nueva(pregunta.palabras(), HashSet::new());
            let llega = |hallazgos| cosecha.de_servidores(hallazgos);
            let resumen = preguntar(&vivos, &pregunta, &Tipo::TODOS, llega).await;
            let filas: Vec<_> = cosecha
                .todo()
                .into_iter()
                .map(|r| {
                    serde_json::json!({
                        "nombre": r.nombre, "bytes": r.tamano, "gente": r.fuentes,
                        "otros": r.otros_nombres, "aviso": r.aviso.map(|a| format!("{a:?}")),
                    })
                })
                .collect();
            println!(
                "{texto}: {} de {} servidores",
                filas.len(),
                resumen.contestan
            );
            salida.insert(texto.to_owned(), filas.into());
        }
        let datos = serde_json::to_string(&salida).expect("se escribe");
        std::fs::write(ruta("UNDALOAD_SALIDA"), datos).expect("se guarda");
    }
}
