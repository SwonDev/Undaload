//! Lo que se sabe de una terminada es lo mismo al volver a abrir la app, y cuando su archivo se va y vuelve.

use super::lo_ajeno::{Casa, DISFRAZADO, MALO, aislado, hasta, se_ve_el_malware, un_rato};
use super::*;
use undaload_engines::manager::EnDisco;

fn ficha(motor: EngineKind, id: &str, ruta: &Path) -> Descarga {
    Descarga {
        infohash: id.into(),
        nombre: ruta.file_name().expect("nombre").to_string_lossy().into(),
        motor,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(std::fs::metadata(ruta).expect("archivo").len()),
        ruta: Some(ruta.display().to_string()),
    }
}

/// aMule no tiene en su lista lo terminado al volver a abrir, y su archivo está en la cuarentena: ni parece
/// perdido ni limpio. Y desde ahí se puede recuperar o tirar.
#[test]
fn uno_de_ed2k_con_malware_sigue_apartado_al_reabrir() {
    let casa = Casa::nueva("ed2k-malo");
    let carpeta = casa.bajadas().join("eD2k");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    let ruta = carpeta.join(MALO);
    std::fs::write(&ruta, DISFRAZADO).expect("malo");
    let id = undaload_engines::compartir::hash_ed2k(&ruta).expect("huella");

    let mut s = casa.abrir();
    let store = s.entorno.motores.store();
    store
        .alta(&ficha(EngineKind::Amule, &id, &ruta))
        .expect("alta");
    hasta(&mut s, "analizar", |s| aislado(s, &id));
    un_rato(&mut s);
    assert!(!ruta.exists());
    se_ve_el_malware(&s, "recién visto");
    drop(s);

    let mut s = casa.abrir();
    hasta(&mut s, "volver a abrir", |s| {
        s.apartados.is_some() && s.fila_por_id(&id).is_some()
    });
    un_rato(&mut s);
    se_ve_el_malware(&s, "al reabrir");
    let f = s.fila_por_id(&id).expect("fila");
    assert_eq!(descarga::situacion(&s, &f), DeDescarga::ConMalware);
    let suyas = descarga::opciones(&s, &f);
    assert!(descarga::ofrece(&suyas, descarga::Que::Cuarentena).is_some());

    // El antivirus se equivocó: vuelve a su sitio, y sigue sin pasar por bueno.
    crate::cuarentena::abrir(&mut s);
    let suyo = s.apartados.as_ref().expect("lista")[0].clone();
    crate::cuarentena::preguntar(&mut s, suyo);
    crate::cuarentena::devolver(&mut s);
    hasta(&mut s, "recuperarlo", |s| {
        s.fila_por_id(&id).is_some_and(|f| {
            descarga::situacion(s, &f) == DeDescarga::Terminada
                && descarga::acceso(s, &f) == descarga::Acceso::ConCuidado
        })
    });
    assert!(ruta.is_file());
    let f = s.fila_por_id(&id).expect("fila");
    let dicho = descarga::frases(&s, &f, descarga::Hueco::Renglon);
    assert!(
        dicho.iter().any(|x| x.texto.contains("Lo recuperaste tú")),
        "{dicho:?}"
    );
    hasta(&mut s, "vaciar la lista", |s| {
        s.apartados.as_ref().is_some_and(Vec::is_empty)
    });
}

/// Se borra o se mueve con la app abierta: se dice y no se ofrece. En cuanto vuelve, todo como estaba.
#[test]
fn el_archivo_que_falta_y_vuelve() {
    let casa = Casa::nueva("falta");
    let mut s = casa.abrir();
    let mut suyas = Vec::new();
    for motor in [EngineKind::Directa, EngineKind::Video] {
        let ruta = casa.bajadas().join(format!("{motor:?}.txt"));
        std::fs::write(&ruta, "hola").expect("archivo");
        let id = format!("{motor:?}");
        let store = s.entorno.motores.store();
        store.alta(&ficha(motor, &id, &ruta)).expect("alta");
        suyas.push((id, ruta));
    }
    let en_su_sitio = |s: &State, id: &str| {
        s.fila_por_id(id).is_some_and(|f| {
            descarga::situacion(s, &f) == DeDescarga::Terminada
                && descarga::acceso(s, &f) != descarga::Acceso::No
        })
    };
    hasta(&mut s, "analizarlas", |s| {
        suyas.iter().all(|(id, _)| en_su_sitio(s, id))
    });
    let aparte = casa.base.join("aparte");
    std::fs::create_dir_all(&aparte).expect("aparte");
    for (id, ruta) in &suyas {
        std::fs::rename(ruta, aparte.join(id)).expect("mover");
    }
    hasta(&mut s, "echarlas en falta", |s| {
        suyas
            .iter()
            .all(|(id, _)| s.en_disco.get(id) == Some(&EnDisco::Falta))
    });
    for (id, _) in &suyas {
        let f = s.fila_por_id(id).expect("fila");
        assert_eq!(descarga::acceso(&s, &f), descarga::Acceso::No);
        let hay = descarga::opciones(&s, &f);
        assert!(descarga::ofrece(&hay, descarga::Que::OtraVez).is_some());
        assert!(descarga::ofrece(&hay, descarga::Que::Finder).is_none());
    }
    for (id, ruta) in &suyas {
        std::fs::rename(aparte.join(id), ruta).expect("volver");
    }
    hasta(&mut s, "verlas volver", |s| {
        suyas.iter().all(|(id, _)| en_su_sitio(s, id))
    });
}
