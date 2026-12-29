//! Cambiar las etiquetas de una canción y volver atrás, con el taller de verdad.
//!
//! Este mismo programa hace de taller cuando lo arrancan con su argumento, así que no usa el armazón de siempre.

use undaload_encierro as _;

use std::path::{Path, PathBuf};

use undaload_engines::engine::{EngineKind, EstadoDescarga};
use undaload_engines::musica::{Cambios, Etiquetado, Vuelta, devolver, etiquetar};
use undaload_engines::store::{Descarga, Store};
use undaload_taller::{Lanzador, Limites, Taller};

fn main() {
    if let Some(codigo) = undaload_taller::atender() {
        std::process::exit(codigo);
    }
    let rt = tokio::runtime::Runtime::new().expect("motor de tareas");
    rt.block_on(async {
        se_vuelve_byte_a_byte().await;
        sin_el_original_se_vuelve_a_escribir().await;
        lo_que_se_comparte_no_se_toca().await;
        lo_que_no_se_entiende_se_queda_como_estaba().await;
    });
    println!("\ntest result: ok. 4 passed; 0 failed");
}

struct Banco {
    carpeta: PathBuf,
    store: Store,
    taller: Taller,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.carpeta);
    }
}

impl Banco {
    fn nuevo(nombre: &str) -> Self {
        let carpeta = std::env::temp_dir().join(format!(
            "undaload-etiquetas-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        Self {
            carpeta,
            store: Store::en_memoria().expect("base"),
            taller: Taller::nuevo(Lanzador::este().expect("programa"), Limites::default()),
        }
    }

    fn cancion(&self, nombre: &str) -> PathBuf {
        let suya = self.carpeta.join(nombre);
        let muestra = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../undaload-etiquetas/tests/muestras")
            .join(nombre);
        std::fs::copy(muestra, &suya).expect("copiar");
        suya
    }

    fn originales(&self) -> PathBuf {
        self.carpeta.join("originales")
    }

    async fn poner(&self, ruta: &Path) -> Etiquetado {
        let cambios = Cambios {
            titulo: Some("Otro título".into()),
            ..Cambios::default()
        };
        etiquetar(
            &self.store,
            &self.taller,
            None,
            ruta,
            &cambios,
            &self.originales(),
        )
        .await
        .expect("etiquetar")
    }

    async fn cambiada(&self, ruta: &Path) -> Vuelta {
        let Etiquetado::Escrito(v) = self.poner(ruta).await else {
            panic!("no se comparte")
        };
        assert_eq!(v.e.titulo.as_deref(), Some("Otro título"));
        *v
    }

    fn compartir(&self, ruta: &Path) {
        let descarga = Descarga {
            infohash: "ab".repeat(20),
            nombre: "a".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(ruta.to_str().expect("ruta").into()),
        };
        self.store.alta(&descarga).expect("alta");
    }

    /// No queda nada de trabajo al lado de las canciones.
    fn limpia(&self) {
        for e in std::fs::read_dir(&self.carpeta).expect("listar").flatten() {
            let nombre = e.file_name().to_string_lossy().into_owned();
            assert!(!nombre.starts_with('.'), "{nombre}");
        }
    }
}

fn leer(ruta: &Path) -> Vec<u8> {
    std::fs::read(ruta).expect("leer")
}

async fn se_vuelve_byte_a_byte() {
    let b = Banco::nuevo("volver");
    for nombre in ["a.mp3", "a.flac", "a.m4a"] {
        let ruta = b.cancion(nombre);
        let antes = leer(&ruta);
        let v = b.cambiada(&ruta).await;
        assert_ne!(leer(&ruta), antes, "{nombre}");
        let e = devolver(&b.store, &b.taller, v).await.expect("devolver");
        assert_eq!(e.titulo.as_deref(), Some("Tono ñ"), "{nombre}");
        assert_eq!(leer(&ruta), antes, "{nombre}");
    }
    let quedan = std::fs::read_dir(b.originales()).expect("listar").count();
    assert_eq!(quedan, 0, "lo que se quería quitar no se guarda");
    b.limpia();
}

/// Si otro programa la ha tocado después, no se le quita lo suyo: solo se devuelve lo que decía.
async fn sin_el_original_se_vuelve_a_escribir() {
    let b = Banco::nuevo("escribir");
    let ruta = b.cancion("a.flac");
    let v = b.cambiada(&ruta).await;
    let de_otro = Cambios {
        letra: Some("La ha puesto otro".into()),
        ..Cambios::default()
    };
    let otra = etiquetar(
        &b.store,
        &b.taller,
        None,
        &ruta,
        &de_otro,
        &b.carpeta.join("de-otro"),
    )
    .await;
    assert!(matches!(otra, Ok(Etiquetado::Escrito(_))));
    let e = devolver(&b.store, &b.taller, v).await.expect("devolver");
    assert_eq!(e.titulo.as_deref(), Some("Tono ñ"));
    b.limpia();
}

async fn lo_que_se_comparte_no_se_toca() {
    let b = Banco::nuevo("compartir");
    let ruta = b.cancion("a.mp3");
    let v = b.cambiada(&ruta).await;
    // Empieza a compartirse después de cambiarla: devolverla la rompería para los demás.
    b.compartir(&b.carpeta);
    let compartida = leer(&ruta);
    assert!(devolver(&b.store, &b.taller, v).await.is_err());
    assert_eq!(b.poner(&ruta).await, Etiquetado::SoloAqui);
    assert_eq!(leer(&ruta), compartida);
    let originales = std::fs::read_dir(b.originales()).expect("listar").count();
    assert_eq!(originales, 1, "se podrá pedir cuando deje de compartirse");
    b.limpia();
}

async fn lo_que_no_se_entiende_se_queda_como_estaba() {
    let b = Banco::nuevo("rota");
    let ruta = b.carpeta.join("rota.mp3");
    std::fs::write(&ruta, "esto no es una canción").expect("escribir");
    let cambios = Cambios {
        titulo: Some("Da igual".into()),
        ..Cambios::default()
    };
    let fin = etiquetar(&b.store, &b.taller, None, &ruta, &cambios, &b.originales()).await;
    assert!(fin.is_err());
    assert_eq!(leer(&ruta), "esto no es una canción".as_bytes());
    b.limpia();
}
