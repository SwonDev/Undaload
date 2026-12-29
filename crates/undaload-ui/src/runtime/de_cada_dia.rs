//! Lo que se hace cada día con la lista, con el motor de verdad: pararlo todo y seguir, quitar algo sin querer y mover
//! los archivos por fuera.

use super::lo_ajeno::{Casa, bajado, hasta};
use super::*;
use undaload_engines::manager::EnDisco;

fn obra(casa: &Casa, nombre: &str) -> PathBuf {
    let suya = casa.bajadas().join(nombre);
    std::fs::create_dir_all(&suya).expect("carpeta");
    std::fs::write(suya.join("nota.txt"), nombre.repeat(400)).expect("nota");
    suya
}

fn terminada(s: &State, id: &str) -> bool {
    s.fila_por_id(id)
        .is_some_and(|f| f.viva && descarga::situacion(s, &f) == DeDescarga::Terminada)
}

/// «Continuar todas» sigue lo que paró «Pausar todas»; lo que ya estaba parado a mano espera a la segunda.
#[test]
fn seguir_todo_no_toca_lo_que_se_paro_a_mano() {
    let mut s = State::default();
    let una = |id: &str, estado| undaload_engines::Transferencia {
        infohash: id.into(),
        nombre: id.into(),
        progreso: 10.0,
        estado,
        tamano: Some(1_000),
        motor: EngineKind::Rqbit,
        velocidad: None,
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    };
    s.transferencias = vec![
        una("a-mano", EstadoDescarga::Pausada),
        una("uno", EstadoDescarga::Descargando),
        una("dos", EstadoDescarga::Descargando),
    ];
    let paradas = |s: &State| {
        let mut suyas = ids_de(s, |f| f.estado == EstadoDescarga::Pausada);
        suyas.sort();
        suyas
    };
    pausar_todo(&mut s);
    assert_eq!(paradas(&s), ["a-mano", "dos", "uno"]);
    seguir_todo(&mut s);
    assert_eq!(paradas(&s), ["a-mano"]);
    // Ya no queda ninguna de aquellas: ahora sí, el resto.
    seguir_todo(&mut s);
    assert!(paradas(&s).is_empty());

    // De la que se decide algo aparte ya no se acuerda.
    pausar_todo(&mut s);
    ordenar(&mut s, Orden::Seguir, "uno");
    ordenar(&mut s, Orden::Pausar, "uno");
    seguir_todo(&mut s);
    assert_eq!(paradas(&s), ["uno"]);
}

#[test]
fn lo_quitado_de_la_lista_vuelve_con_deshacer() {
    let casa = Casa::nueva("deshacer");
    let suya = obra(&casa, "obra");
    let mut s = casa.abrir();
    s.pantalla = Pantalla::Descargas;
    let id = bajado(&s, &suya);
    hasta(&mut s, "tenerla", |s| terminada(s, &id));
    s.aviso = None;
    quitar_varias(&mut s, vec![id.clone()], false);
    hasta(&mut s, "quitarla", |s| {
        s.fila_por_id(&id).is_none() && s.aviso.is_some()
    });
    assert!(suya.join("nota.txt").is_file());
    let aviso = s.aviso.clone().expect("aviso");
    assert!(
        aviso.texto.ends_with("fuera de la lista"),
        "{}",
        aviso.texto
    );
    assert_eq!(aviso.lleva, Some(crate::errores::Lleva::Deshacer));
    assert!(!s.lleva_a_la_papelera(&aviso));
    assert!(crate::biblioteca::acciones::deshacer_aqui(&mut s));
    hasta(&mut s, "que vuelva", |s| terminada(s, &id));
}

/// Lo que se tira desde Descargas deja de salir en la Biblioteca, sin esperar a vaciar la Papelera, y al devolverlo sale otra
/// vez con lo suyo.
#[test]
fn lo_tirado_desde_descargas_se_va_de_la_biblioteca_y_vuelve() {
    for favorita in [true, false] {
        let casa = Casa::nueva(if favorita { "favorita" } else { "tirada" });
        let suya = obra(&casa, "obra");
        let mut s = casa.abrir();
        s.pantalla = Pantalla::Descargas;
        crate::biblioteca::obrero::empezar(&mut s);
        let id = bajado(&s, &suya);
        let la_que_sale = |s: &State| {
            let fichas = s.biblioteca.fichas.iter();
            let mut suyas = fichas.filter(|f| f.e.tirado == 0 && f.e.ruta.ends_with("nota.txt"));
            suyas.next().map(|f| (f.e.id, f.e.favorito, f.e.adulto))
        };
        hasta(&mut s, "tenerla", |s| {
            terminada(s, &id) && la_que_sale(s).is_some()
        });
        let (elemento, ..) = la_que_sale(&s).expect("sale");
        let motores = s.entorno.motores();
        let store = motores.store();
        // Lo que dijo la persona no se le vuelve a preguntar.
        store
            .guardar_adultos(&[(elemento, Some(false))])
            .expect("corregida");
        if favorita {
            store
                .poner_favoritos(&[elemento], true, 1)
                .expect("favorita");
        }
        s.aviso = None;
        quitar_varias(&mut s, vec![id.clone()], true);
        hasta(&mut s, "que deje de salir", |s| {
            s.fila_por_id(&id).is_none() && la_que_sale(s).is_none() && s.aviso.is_some()
        });
        assert_eq!(s.biblioteca.cuentas.todo, 0);
        assert!(!suya.join("nota.txt").exists());
        assert!(crate::biblioteca::acciones::deshacer_aqui(&mut s));
        hasta(&mut s, "que vuelva", |s| {
            terminada(s, &id)
                && la_que_sale(s).is_some_and(|(_, f, a)| (f, a) == (favorita, Some(false)))
        });
        assert_eq!(s.biblioteca.cuentas.todo, 1);
    }
}

#[test]
fn lo_que_se_movio_por_fuera_sigue_desde_donde_se_senala() {
    let casa = Casa::nueva("senalar");
    let suya = obra(&casa, "obra");
    let mut s = casa.abrir();
    let id = bajado(&s, &suya);
    hasta(&mut s, "tenerla", |s| terminada(s, &id));
    let aparte = casa.base.join("aparte");
    std::fs::create_dir_all(&aparte).expect("aparte");
    std::fs::rename(&suya, aparte.join("obra")).expect("mover");
    hasta(&mut s, "echarla en falta", |s| {
        s.en_disco.get(&id) == Some(&EnDisco::Falta)
    });
    let f = s.fila_por_id(&id).expect("fila");
    let hay = descarga::opciones(&s, &f);
    assert!(descarga::ofrece(&hay, descarga::Que::Senalar).is_some());
    crate::torrents::seguir_desde(&mut s, &id, aparte.clone());
    hasta(&mut s, "seguir desde ahí", |s| {
        terminada(s, &id) && !s.cambiando.contains_key(&id)
    });
    let f = s.fila_por_id(&id).expect("fila");
    let donde = PathBuf::from(f.ruta.expect("ruta"));
    assert!(donde.starts_with(&aparte), "{}", donde.display());
}

/// Se mueve la carpeta de descargas con el Finder y se abre la app: no se va ninguna, y al elegir la nueva en Ajustes
/// siguen todas desde ella sin ofrecer mover nada.
#[test]
fn elegir_en_ajustes_la_carpeta_que_se_movio_las_encuentra_todas() {
    let casa = Casa::nueva("movida");
    let suya = obra(&casa, "obra");
    let web = casa.bajadas().join("web.txt");
    std::fs::write(&web, "de una web").expect("web");
    let mut s = casa.abrir();
    let id = bajado(&s, &suya);
    let de_web = Descarga {
        infohash: "web".into(),
        nombre: "web.txt".into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(10),
        ruta: Some(web.display().to_string()),
    };
    s.entorno.motores.store().alta(&de_web).expect("alta");
    let estan = |s: &State| {
        [id.as_str(), "web"].iter().all(|id| {
            let fila = s.fila_por_id(id);
            fila.is_some_and(|f| descarga::situacion(s, &f) == DeDescarga::Terminada)
        })
    };
    hasta(&mut s, "tenerlas", estan);
    drop(s);

    let nueva = casa.base.join("sitio nuevo");
    std::fs::rename(casa.bajadas(), &nueva).expect("mover");
    let mut s = casa.abrir();
    hasta(&mut s, "echarlas en falta", |s| {
        [id.as_str(), "web"]
            .iter()
            .all(|id| s.fila_por_id(id).is_some() && s.en_disco.get(*id) == Some(&EnDisco::Falta))
    });
    // Al cambiar de carpeta se reinicia eD2k, y aquí no lo hay.
    s.preferencias.ed2k = false;
    proponer_carpeta(&mut s, nueva.clone());
    assert!(
        s.dialogo.is_none(),
        "no hay nada que mover: {:?}",
        s.dialogo
    );
    hasta(&mut s, "encontrarlas", |s| {
        estan(s) && s.en_disco.is_empty() && s.entorno.carpeta_de_descargas() == nueva
    });
    for id in [id.as_str(), "web"] {
        let ruta = s.fila_por_id(id).and_then(|f| f.ruta).expect("ruta");
        assert!(Path::new(&ruta).starts_with(&nueva), "{ruta}");
    }
    assert_eq!(
        std::fs::read_to_string(nueva.join("web.txt")).expect("leer"),
        "de una web"
    );
}
