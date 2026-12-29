//! «Desinstalar Undaload», con una casa inventada: la del recorrido.

use std::path::{Path, PathBuf};

use rune::credentials::Credentials;
use undaload_engines::EstadoDescarga;

use super::internet::Servidor;
use super::{Persona, casa, datos, en_el_llavero, escribir, recorrido};
use crate::despedida::Paso;
use crate::runtime::LLAVERO;
use crate::state::{Dialogo, Pantalla, State};

/// Lo que deja la app fuera de su carpeta de datos.
fn de_macos() -> [PathBuf; 2] {
    [
        casa().join("Library/Preferences/es.undaload.app.plist"),
        casa().join("Library/Caches/es.undaload.app"),
    ]
}

/// Baja algo, pide desinstalar, dice que sí y cierra. Devuelve lo bajado.
fn desinstala(con_lo_bajado: bool) -> PathBuf {
    let [ajustes, cache] = de_macos();
    escribir(&ajustes, b"bplist00");
    escribir(&cache.join("Cache.db"), &[1; 5_000]);
    escribir(&casa().join("Documents/mio.txt"), b"mio");
    escribir(&casa().join("Downloads/Undaload/De antes.mkv"), &[2; 5_000]);
    en_el_llavero("c1", "clave-de-la-persona");
    let servidor = Servidor::nuevo(&[("Bajada.bin", &[5; 40_000])]);
    let mut p = Persona::abre();
    p.baja(&servidor.url("Bajada.bin"));
    p.hasta("termina", |s| {
        let filas = s.filas();
        filas.iter().any(|f| f.estado == EstadoDescarga::Completada)
    });
    let bajada = p.s().filas()[0].ruta.clone().map(PathBuf::from);
    let bajada = bajada.expect("está en el disco");
    p.rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
    p.mira();
    p.rt.click_by_role("textbox", "Buscar un ajuste");
    p.rt.paste("desinstalar");
    p.mira();
    p.pulsa("desinstalar-undaload");
    p.hasta("se cuenta lo que hay", |s| {
        matches!(paso(s), Some(Paso::Lista(_)))
    });
    if con_lo_bajado {
        p.pulsa("con-lo-bajado");
    }
    assert!(
        datos().exists() && ajustes.exists() && bajada.exists(),
        "antes del sí, nada"
    );
    p.pulsa("desinstalar-ya");
    p.hasta("se ha ido", |s| matches!(paso(s), Some(Paso::Hecha(_))));
    let Some(Paso::Hecha(fin)) = paso(p.s()) else {
        unreachable!("se acaba de ver");
    };
    assert!(fin.fallos.is_empty() && fin.claves.is_empty(), "{fin:?}");
    p.pulsa("cerrar-del-todo");
    p.cierra();
    bajada
}

fn paso(s: &State) -> Option<&Paso> {
    match &s.dialogo {
        Some(Dialogo::Despedida { paso, .. }) => Some(paso),
        _ => None,
    }
}

/// De la app no queda nada, tampoco lo que haya querido escribir al cerrarse; de la persona, todo.
fn comprobar() {
    assert!(!datos().exists(), "{:?}", lo_que_queda(&datos()));
    for suyo in de_macos() {
        assert!(!suyo.exists(), "{suyo:?}");
    }
    let clave = Credentials::system().read_account(LLAVERO, "c1");
    assert_eq!(clave.expect("en memoria"), None);
    assert!(casa().join("Documents/mio.txt").exists());
    assert!(casa().join("Downloads/Undaload/De antes.mkv").exists());
}

fn lo_que_queda(carpeta: &Path) -> Vec<PathBuf> {
    let dentro = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
    dentro.map(|e| e.path()).collect()
}

recorrido!(
    /// Se va la app con sus datos y sus claves. Lo bajado se queda.
    desinstalar_deja_lo_bajado,
    || {
        let bajada = desinstala(false);
        comprobar();
        assert!(bajada.exists());
    }
);

recorrido!(
    /// Si se pide, se va también lo que bajó la app, y nada más.
    desinstalar_con_lo_bajado,
    || {
        let bajada = desinstala(true);
        comprobar();
        assert!(!bajada.exists());
    }
);
