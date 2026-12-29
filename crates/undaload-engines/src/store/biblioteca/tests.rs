use super::*;

fn visto(ruta: &str, inodo: u64) -> Visto {
    Visto {
        ruta: ruta.into(),
        tamano: 10,
        modificado: 1,
        creado: 1,
        inodo,
        ..Visto::default()
    }
}

fn rutas(s: &Store) -> Vec<(i64, String)> {
    let mut v: Vec<_> = s
        .elementos()
        .unwrap()
        .into_iter()
        .map(|e| (e.id, e.ruta.display().to_string()))
        .collect();
    v.sort();
    v
}

#[test]
fn uno_que_cambia_de_nombre_o_de_carpeta_sigue_siendo_el_mismo() {
    let s = Store::en_memoria().unwrap();
    let casa = Ambito::Carpeta(Path::new("/casa"));
    assert!(
        s.poner_vistos(
            &casa,
            &[visto("/casa/a.mkv", 1), visto("/casa/b.mkv", 2)],
            9
        )
        .unwrap()
    );
    let antes = rutas(&s);
    let a = antes[0].0;
    s.poner_favoritos(&[a], true, 5).unwrap();
    // Lo mismo otra vez no es ningún cambio.
    assert!(
        !s.poner_vistos(
            &casa,
            &[visto("/casa/a.mkv", 1), visto("/casa/b.mkv", 2)],
            9
        )
        .unwrap()
    );
    let movido = [visto("/casa/Cine/Otro.mkv", 1), visto("/casa/b.mkv", 2)];
    assert!(s.poner_vistos(&casa, &movido, 9).unwrap());
    let e = s.elemento(a).unwrap().unwrap();
    assert_eq!(e.ruta, Path::new("/casa/Cine/Otro.mkv"));
    assert!(e.favorito && !e.falta);
    assert_eq!(rutas(&s).len(), 2);
}

/// Lo apuntó una versión anterior: aunque fuera favorito, de aquí no sale a ninguna pantalla.
#[test]
fn lo_vetado_que_ya_estaba_en_el_indice_no_se_da() {
    let s = Store::en_memoria().unwrap();
    let casa = Ambito::Carpeta(Path::new("/casa"));
    let vetado = format!("{}{} {}yo", "po", "rn", 3 * 4);
    let suyo = visto(&format!("/casa/{vetado}.mkv"), 1);
    let en_su_carpeta = visto(&format!("/casa/{vetado}/a.mkv"), 2);
    let todos = [suyo, en_su_carpeta, visto("/casa/b.mkv", 3)];
    s.poner_vistos(&casa, &todos, 9).unwrap();
    let quedan: Vec<String> = rutas(&s).into_iter().map(|(_, r)| r).collect();
    assert_eq!(quedan, ["/casa/b.mkv"]);
}

#[test]
fn lo_que_desaparece_se_olvida_salvo_que_alguien_lo_eligiera() {
    let s = Store::en_memoria().unwrap();
    let casa = Ambito::Carpeta(Path::new("/casa"));
    let todos = [
        visto("/casa/a", 1),
        visto("/casa/b", 2),
        visto("/casa/c", 3),
        visto("/casas/d", 4),
    ];
    s.poner_vistos(&casa, &todos, 9).unwrap();
    let ids: Vec<i64> = rutas(&s).iter().map(|(id, _)| *id).collect();
    s.poner_favoritos(&ids[..1], true, 5).unwrap();
    let c = s.crear_coleccion("Esta noche").unwrap();
    s.guardar_coleccion(&Coleccion {
        id: c,
        nombre: "Hoy".into(),
        elementos: vec![ids[1]],
        regla: None,
    })
    .unwrap();
    assert!(s.poner_vistos(&casa, &[], 9).unwrap());
    let quedan = s.elementos().unwrap();
    let falta: Vec<_> = quedan.iter().filter(|e| e.falta).map(|e| e.id).collect();
    assert_eq!(falta, ids[..2]);
    // La carpeta «casas» no cuelga de «casa».
    assert!(quedan.iter().any(|e| e.ruta == Path::new("/casas/d")));
    assert!(!s.poner_vistos(&casa, &[], 9).unwrap(), "ya se sabía");
    // Si vuelve, es el de antes.
    s.poner_vistos(&casa, &[visto("/casa/a", 1)], 9).unwrap();
    assert!(!s.elemento(ids[0]).unwrap().unwrap().falta);
    assert_eq!(s.colecciones().unwrap()[0].nombre, "Hoy");
}

#[test]
fn una_descarga_que_sale_de_la_lista_deja_sus_archivos_y_lo_que_se_sabia() {
    let s = Store::en_memoria().unwrap();
    let suya = Ambito::Descarga("aa");
    s.poner_vistos(&suya, &[visto("/baja/a", 1), visto("/fuera/b", 2)], 9)
        .unwrap();
    s.poner_vistos(
        &Ambito::SoloEn(Path::new("/baja")),
        &[visto("/baja/a", 1)],
        9,
    )
    .unwrap();
    s.guardar_acceso("aa", 1).unwrap();
    s.quitar("aa").unwrap();
    let quedan = s.elementos().unwrap();
    assert_eq!(
        quedan.len(),
        1,
        "lo que no está en una carpeta que se mire, se olvida"
    );
    assert_eq!((quedan[0].acceso, &quedan[0].descarga), (1, &None));
    // Con otro contenido, lo que dijo el análisis ya no vale.
    let otro = Visto {
        tamano: 11,
        ..visto("/baja/a", 1)
    };
    s.poner_vistos(&Ambito::SoloEn(Path::new("/baja")), &[otro], 9)
        .unwrap();
    assert_eq!(s.elementos().unwrap()[0].acceso, 0);
}

#[test]
fn quitar_una_carpeta_no_se_lleva_lo_de_otra() {
    let s = Store::en_memoria().unwrap();
    for r in ["/uno", "/dos"] {
        s.poner_raiz(
            &Raiz {
                ruta: r.into(),
                aviso: None,
            },
            1,
        )
        .unwrap();
        s.poner_vistos(
            &Ambito::Carpeta(Path::new(r)),
            &[visto(&format!("{r}/a"), 1)],
            9,
        )
        .unwrap();
    }
    s.poner_raiz(
        &Raiz {
            ruta: "/uno".into(),
            aviso: Some(7),
        },
        2,
    )
    .unwrap();
    let uno = s
        .raices()
        .unwrap()
        .into_iter()
        .find(|r| r.ruta == Path::new("/uno"));
    assert_eq!(uno.unwrap().aviso, Some(7));
    s.quitar_raiz(Path::new("/uno")).unwrap();
    assert_eq!(s.raices().unwrap().len(), 1);
    assert_eq!(rutas(&s).len(), 1);
}

/// Deshacer busca por número: si el de algo borrado lo tuviera lo siguiente, se desharía otra cosa.
#[test]
fn un_numero_borrado_no_lo_vuelve_a_tener_nadie() {
    let store = Store::en_memoria().unwrap();
    let mut vistos = std::collections::HashSet::new();
    for i in 0..50 {
        let apunte = store.abrir_apunte("Mover", i).unwrap();
        assert!(vistos.insert(apunte), "{i}: {apunte}");
        store.borrar_apunte(apunte).unwrap();
        // El reloj puede no haber avanzado entre dos.
        std::thread::sleep(std::time::Duration::from_micros(5));
    }
}
