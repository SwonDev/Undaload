//! Los Servicios de macOS: «Compartir con Undaload» desde el Finder y «Descargar con Undaload» sobre
//! lo seleccionado en cualquier app. Los declara `scripts/servicios.plist` en el paquete.

use std::path::PathBuf;

use rune::TextEdit;

use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, State, Tono};

/// Nombres con los que macOS llama a cada uno; han de ser los del `Info.plist`.
pub const COMPARTIR: &str = "compartirConUndaload";
pub const DESCARGAR: &str = "descargarConUndaload";
pub const NAVEGAR: &str = "abrirEnElNavegadorDeUndaload";

/// Más texto que esto no es una selección de enlaces.
const TEXTO_MAXIMO: usize = 1 << 20;

/// Lo elegido en el Finder. Nunca descarga: un `.torrent` elegido aquí es un archivo que compartir.
pub fn compartir(s: &mut State, archivos: &[PathBuf]) {
    match archivos {
        [uno] => runtime::proponer_compartir(s, uno.clone()),
        [] => s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No ha llegado ningún archivo que compartir"),
        ),
        _ => s.abrir(Dialogo::Juntar {
            nombre: TextEdit::new(juntos(archivos)),
            archivos: archivos.to_vec(),
            haciendo: false,
            fallo: None,
        }),
    }
}

/// Cómo llamar a la carpeta de esos: por lo que empiezan todos; si no, como la que los tiene.
fn juntos(archivos: &[PathBuf]) -> String {
    /// Con menos letras no dice nada.
    const BASTA: usize = 4;
    let mut nombres = archivos
        .iter()
        .filter_map(|a| a.file_stem())
        .map(|n| n.to_string_lossy().into_owned());
    let mut comun: Vec<char> = nombres.next().unwrap_or_default().chars().collect();
    for n in nombres {
        let iguales = comun.iter().zip(n.chars()).take_while(|(a, b)| **a == *b);
        let hasta = iguales.count();
        comun.truncate(hasta);
    }
    // «Viaje (1)» y «Viaje (2)» son «Viaje».
    let comun: String = comun.into_iter().collect();
    let comun = comun.trim_end_matches(|c: char| !c.is_alphabetic());
    if comun.chars().count() >= BASTA {
        return comun.to_owned();
    }
    archivos
        .first()
        .and_then(|a| a.parent()?.file_name())
        .map_or_else(
            || t!("Varios archivos").to_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
}

/// Hace la carpeta con clones: no ocupan más, y los originales siguen donde estaban.
pub fn juntar(s: &mut State) {
    let Some(Dialogo::Juntar {
        archivos,
        nombre,
        haciendo,
        fallo,
    }) = &mut s.dialogo
    else {
        return;
    };
    if *haciendo || nombre.text.trim().is_empty() {
        return;
    }
    (*haciendo, *fallo) = (true, None);
    let (archivos, nombre) = (archivos.clone(), nombre.text.clone());
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        let fin = undaload_engines::ordenar::juntar(&archivos, &nombre);
        let fin = fin.map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Juntados(nombre, fin));
    });
}

/// Con la carpeta hecha se sigue como con cualquier otra. Si se cerró el cuadro, se dice dónde ha quedado.
pub(crate) fn juntados(s: &mut State, nombre: String, fin: Result<PathBuf, String>) {
    let sigue = matches!(s.dialogo, Some(Dialogo::Juntar { .. }));
    match fin {
        Ok(carpeta) if sigue => {
            s.dialogo = None;
            runtime::proponer_compartir(s, carpeta);
        }
        Ok(carpeta) => s.avisar_de(
            Tono::Bien,
            t!("La carpeta está hecha, sin compartir"),
            &crate::formato::ruta_visible(&carpeta),
        ),
        Err(motivo) => match &mut s.dialogo {
            Some(Dialogo::Juntar {
                haciendo, fallo, ..
            }) => (*haciendo, *fallo) = (false, Some(motivo)),
            _ => s.avisar(Tono::Mal(Sujeto::llamado(nombre)), motivo),
        },
    }
}

/// Lo seleccionado en otra app: se enseña y la persona decide.
pub fn descargar(s: &mut State, direcciones: &[String], seleccion: Option<&str>) {
    let mut texto = direcciones.join("\n");
    if let Some(seleccion) = seleccion {
        texto.push('\n');
        texto.push_str(seleccion);
    }
    let mut corte = texto.len().min(TEXTO_MAXIMO);
    while !texto.is_char_boundary(corte) {
        corte -= 1;
    }
    runtime::pegar_pedido(s, &texto[..corte]);
}

/// Una dirección o unas palabras elegidas en otra app: se abren en el navegador, igual que escritas en su barra.
/// Un enlace que no se ve va al cuadro de añadir, como siempre.
pub fn navegar(s: &mut State, direcciones: &[String], seleccion: Option<&str>) {
    use undaload_navega::direccion::{self, Buscador, Entrada};
    let elegido = direcciones
        .iter()
        .map(String::as_str)
        .chain(seleccion)
        .map(str::trim)
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    match direccion::entender(elegido) {
        Entrada::Ir(url) => crate::navegador::puente::abrir(s, Some(url)),
        Entrada::Buscar(texto) => {
            crate::navegador::puente::abrir(s, Some(Buscador::default().buscar(&texto)));
        }
        Entrada::Bajar(enlace) => descargar(s, &[enlace], None),
        Entrada::No(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(elegido)), motivo),
        Entrada::Nada => s.avisar(Tono::Mal(Sujeto::LaApp), t!("No ha llegado nada que abrir")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Reparto;

    #[test]
    fn compartir_un_torrent_desde_el_finder_no_lo_descarga() {
        let mut s = State::default();
        compartir(&mut s, &[PathBuf::from("/tmp/sintel.torrent")]);
        assert!(matches!(
            s.dialogo,
            Some(Dialogo::Compartir(Reparto::Elegido { .. }))
        ));
        assert!(s.altas.is_empty());
    }

    #[test]
    fn varios_se_juntan_en_una_carpeta_y_se_sigue_con_ella() {
        let base = std::env::temp_dir().join(format!("undaload-juntar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let fotos = ["Viaje 1.jpg", "Viaje 2.jpg"].map(|n| base.join(n));
        for f in &fotos {
            std::fs::write(f, "foto").expect("foto");
        }
        let mut s = State::default();
        compartir(&mut s, &fotos);
        assert!(
            matches!(&s.dialogo, Some(Dialogo::Juntar { nombre, .. }) if nombre.text == "Viaje")
        );
        assert!(
            !base.join("Viaje").exists(),
            "no se hace nada sin decir que sí"
        );
        juntar(&mut s);
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(s.dialogo, Some(Dialogo::Juntar { haciendo: true, .. })) {
            assert!(std::time::Instant::now() < limite, "no acaba");
            std::thread::sleep(std::time::Duration::from_millis(10));
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        }
        assert!(base.join("Viaje/Viaje 2.jpg").is_file());
        assert!(fotos.iter().all(|f| f.is_file()), "los suyos no se tocan");
        assert!(!matches!(s.dialogo, Some(Dialogo::Juntar { .. })));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn la_carpeta_se_llama_como_lo_que_tienen_en_comun() {
        let de = |nombres: &[&str]| {
            let rutas: Vec<PathBuf> = nombres
                .iter()
                .map(|n| format!("/yo/Trabajo/{n}").into())
                .collect();
            juntos(&rutas)
        };
        assert_eq!(de(&["Boda (1).jpg", "Boda (2).jpg"]), "Boda");
        assert_eq!(de(&["acta.pdf", "foto.jpg"]), "Trabajo");
    }

    #[test]
    fn lo_seleccionado_se_ensena_antes_de_bajarlo() {
        let mut s = State::default();
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        descargar(&mut s, &[], Some(&format!("mira esto {magnet} y ya")));
        assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == magnet));

        let mut s = State::default();
        descargar(&mut s, &[], Some("nada de enlaces aquí"));
        assert!(s.dialogo.is_none());
        assert!(s.aviso.is_some(), "se dice por qué no pasa nada");
    }

    #[test]
    fn el_paquete_declara_los_servicios() {
        let plist = include_str!("../../../scripts/servicios.plist");
        for nombre in [COMPARTIR, DESCARGAR, NAVEGAR] {
            assert!(
                plist.contains(&format!("<string>{nombre}</string>")),
                "{nombre}"
            );
        }
    }
}
