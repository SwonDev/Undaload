//! Las subcarpetas por tipo que la app crea dentro de la carpeta de descargas.

use std::path::{Path, PathBuf};

use super::EngineManager;
use crate::control::TipoContenido;

impl EngineManager {
    /// Tras quitar `borradas`, quita también la carpeta de su tipo si ya no le queda nada ni
    /// otra descarga cuenta con ella. Solo mira dentro de la carpeta de descargas: las que la persona
    /// haya elegido en otro sitio son suyas.
    pub(super) fn retirar_categorias_vacias(&self, borradas: &[PathBuf]) {
        let Some(base) = self.inner.rqbit_carpeta.as_deref() else {
            return;
        };
        let (Ok(real), Ok(registradas)) = (base.canonicalize(), self.inner.store.listar()) else {
            return;
        };
        for tipo in TipoContenido::TODOS {
            // Con un enlace por medio, una misma carpeta se escribe de dos maneras.
            let formas = [base, real.as_path()].map(|b| b.join(tipo.nombre_carpeta()));
            let dentro = |ruta: &Path| formas.iter().any(|carpeta| ruta.starts_with(carpeta));
            let tocada = borradas.iter().any(|r| dentro(r));
            let en_uso = registradas
                .iter()
                .any(|d| d.ruta.as_deref().is_some_and(|r| dentro(Path::new(r))));
            if tocada && !en_uso {
                retirar_si_vacia(&formas[1]);
            }
        }
    }
}

/// Dice si se ha quitado.
pub(super) fn retirar_si_vacia(carpeta: &Path) -> bool {
    // Un enlace puesto por la persona no se toca.
    if !carpeta.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let Ok(entradas) = std::fs::read_dir(carpeta) else {
        return false;
    };
    // El `.DS_Store` que deja el Finder al mirarla no es contenido.
    let solo_del_finder = entradas
        .map(|e| e.map(|e| e.file_name()))
        .all(|nombre| nombre.is_ok_and(|n| n == ".DS_Store"));
    if !solo_del_finder {
        return false;
    }
    let _ = std::fs::remove_file(carpeta.join(".DS_Store"));
    // `remove_dir` se niega si queda algo dentro.
    std::fs::remove_dir(carpeta).is_ok()
}

#[cfg(test)]
mod tests {
    use crate::engine::{EngineKind, EstadoDescarga};
    use crate::manager::pruebas::gestor;
    use crate::store::Descarga;

    #[test]
    fn la_carpeta_de_un_tipo_se_retira_solo_si_no_queda_nada_suyo() {
        let base = std::env::temp_dir().join(format!("undaload-categorias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let [vacia, con_algo, en_uso, mia] =
            ["Otros", "Libros", "Música", "Fotos"].map(|nombre| base.join(nombre));
        for carpeta in [&vacia, &con_algo, &en_uso, &mia] {
            std::fs::create_dir_all(carpeta).expect("carpeta");
        }
        std::fs::write(vacia.join(".DS_Store"), b"x").expect("finder");
        std::fs::write(con_algo.join("otro.epub"), b"x").expect("otro");
        let manager = gestor(&base);
        manager
            .store()
            .alta(&Descarga {
                infohash: "a".repeat(40),
                nombre: "En espera".into(),
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::EnCola,
                progreso: 0.0,
                tamano: None,
                ruta: Some(en_uso.to_string_lossy().into_owned()),
            })
            .expect("alta");

        let borradas = [&vacia, &con_algo, &en_uso, &mia].map(|c| c.join("Obra"));
        manager.retirar_categorias_vacias(&borradas);

        assert!(!vacia.exists(), "vacía salvo por el Finder");
        assert!(con_algo.exists(), "le queda un archivo");
        assert!(en_uso.exists(), "otra descarga va a escribir ahí");
        assert!(mia.exists(), "no es una carpeta que cree la app");
        let _ = std::fs::remove_dir_all(&base);
    }
}
