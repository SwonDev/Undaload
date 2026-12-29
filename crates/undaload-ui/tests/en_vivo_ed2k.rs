//! En vivo: de lo que dan eD2k y Kad por contenido libre, cuánto llega a la lista.
//!
//! UNDALOAD_AMULE_APP=/ruta/aMule.app cargo test -p undaload-ui --test en_vivo_ed2k -- --ignored --nocapture
//!
//! Con `UNDALOAD_AMULE_APP` se usa un aMule 3.2 ya instalado, sin tocarlo, y macOS no vuelve a preguntar.

use undaload_encierro as _;

use std::time::{Duration, Instant};

use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_ui::consultor::{self, Filtros};
use undaload_ui::state::{Busqueda, State};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: arranca aMule en una carpeta temporal y busca contenido libre en eD2k y Kad"]
async fn lo_que_da_ed2k_llega_a_la_lista() {
    let dir = std::env::temp_dir().join(format!("undaload-lista-ed2k-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("carpeta");
    if let Some(app) = std::env::var_os("UNDALOAD_AMULE_APP") {
        std::os::unix::fs::symlink(app, dir.join("aMule.app")).expect("enlace");
    }
    let motores = EngineManager::nueva(Store::en_memoria().expect("store")).con_amule_propio(&dir);
    motores.activar_amule(|_| {}).await.expect("aMule");
    let filtros = Filtros::default();
    for texto in ["big buck bunny", "cervantes"] {
        let mut s = State::default();
        s.busqueda = Some(Busqueda {
            id: 1,
            texto: texto.to_owned(),
            ..Busqueda::default()
        });
        let t = Instant::now();
        let (envia, recibe) = std::sync::mpsc::channel();
        // Una palabra muy común se le pregunta a Kad tres veces seguidas, y cada una son 45 s.
        // Lo que tarda en verse: con lo de los primeros segundos basta para medirlo.
        let buscar = motores.buscar_ed2k(texto, &[], move |dados| {
            let _ = envia.send((t.elapsed(), dados));
        });
        let dados = tokio::time::timeout(Duration::from_secs(200), buscar)
            .await
            .expect("a tiempo")
            .expect("buscar");
        let tardo = t.elapsed();
        let mut primera = None;
        for (cuando, tanda) in recibe {
            let tanda = consultor::preparar_ed2k(tanda, texto, None, &filtros);
            s.busqueda.as_mut().expect("hay").poner_al_dia(tanda);
            primera.get_or_insert(cuando);
        }
        s.reordenar();
        println!(
            "{texto}: {} de la red, {} en la lista en {} títulos; los primeros, a los {:.1} s; todo, en {:.0} s",
            dados.len(),
            s.resultados.len(),
            s.grupos.len(),
            primera.unwrap_or_default().as_secs_f32(),
            tardo.as_secs_f32()
        );
        assert!(s.resultados.len() * 10 >= dados.len() * 9);
    }
    motores.detener_amule().await;
    std::fs::remove_dir_all(&dir).expect("limpiar");
}
