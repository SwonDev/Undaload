//! Cada aviso de macOS, pulsado: lleva a lo que cuenta.

use std::collections::BTreeMap;

/// Desde dónde se manda cada aviso, y cuántos. Uno nuevo tiene que añadirse aquí y pulsarse abajo.
const DESDE: [(&str, usize); 14] = [
    ("al_acabar.rs", 1),
    ("avisos_del_mac.rs", 1),
    ("agente.rs", 1),
    ("casa.rs", 2),
    ("citas.rs", 1),
    ("examen.rs", 1),
    ("mas_webs.rs", 1),
    ("mejoras.rs", 1),
    ("mis_extensiones.rs", 1),
    ("noche.rs", 2),
    ("personas.rs", 1),
    ("puente.rs", 1),
    ("runtime.rs", 3),
    ("si_tor_falla.rs", 1),
];

#[test]
fn estan_todos_los_avisos_que_se_mandan() {
    fn mirar(carpeta: &std::path::Path, hay: &mut BTreeMap<String, usize>) {
        for e in std::fs::read_dir(carpeta).expect("fuentes").flatten() {
            let ruta = e.path();
            if ruta.is_dir() {
                mirar(&ruta, hay);
            } else if ruta.extension().is_some_and(|x| x == "rs") && !ruta.ends_with("avisos.rs") {
                let texto = std::fs::read_to_string(&ruta).expect("fuente");
                let veces = texto.matches("sistema::avisar(").count();
                if veces > 0 {
                    hay.insert(e.file_name().to_string_lossy().into_owned(), veces);
                }
            }
        }
    }
    let mut hay = BTreeMap::new();
    let fuentes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    mirar(&fuentes, &mut hay);
    let esperados = DESDE.map(|(donde, n)| (donde.to_owned(), n)).into();
    assert_eq!(hay, esperados);
}
