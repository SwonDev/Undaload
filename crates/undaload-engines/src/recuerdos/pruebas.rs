use super::partir::{
    de_conversacion, de_foto, formatear_segundo, leer_subtitulos, limpiar_texto, los_del_video,
    partir_subtitulos, partir_texto, subtitulos_de,
};
use super::*;

fn reg(tipo: TipoFuente, clave: &str, elemento: Option<i64>) -> RegistroFuente {
    RegistroFuente {
        tipo,
        clave: clave.to_owned(),
        elemento,
        modificado: 10,
        tamano: 100,
        marca: String::new(),
    }
}

#[test]
fn cuantizacion_i8_preserva_coseno_y_ahorra_4x() {
    let mut a = vec![0.0_f32; 768];
    let mut b = vec![0.0_f32; 768];
    for i in 0..768 {
        a[i] = ((i as f32) * 0.13).sin();
        b[i] = ((i as f32) * 0.13 + 0.35).sin();
    }
    let norm = |v: &mut [f32]| {
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        for x in v {
            *x /= n;
        }
    };
    norm(&mut a);
    norm(&mut b);
    let exacto: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    let (blob, dim) = cuantizar_i8(&b);
    assert_eq!(dim, 768);
    assert_eq!(blob.len(), 772, "4 bytes de escala + 768 bytes i8");
    let aprox = coseno_cuantizado(&a, &blob);
    assert!(
        (exacto - aprox).abs() < 0.005,
        "exacto={exacto} aprox={aprox}"
    );
}

#[test]
fn subtitulos_srt_vtt_ass_y_windows_1252_guardan_segundo_exacto() {
    let srt = "1\n00:01:12,400 --> 00:01:15,000\n<i>Mira el eclipse</i> en el cielo.\n\n\
               2\n00:01:16,000 --> 00:01:19,000\nLa luna tapa el sol.\n";
    let trozos = partir_subtitulos(srt, "srt");
    assert_eq!(trozos.len(), 1);
    assert_eq!(trozos[0].sitio, 72);
    assert!(!trozos[0].contenido.contains("<i>"));
    assert!(trozos[0].contenido.contains("eclipse"));
    assert_eq!(formatear_segundo(72), "1:12");
    assert_eq!(formatear_segundo(3665), "1:01:05");

    let ass = "[Script Info]\nTitle: Prueba\n[Events]\n\
               Dialogue: 0,0:02:05.50,0:02:08.00,Default,,0,0,0,,{\\an8\\pos(10,10)}Tarifas\\Nactualizadas\n";
    let trozos_ass = partir_subtitulos(ass, "ass");
    assert_eq!(trozos_ass.len(), 1);
    assert_eq!(trozos_ass[0].sitio, 125);
    assert_eq!(trozos_ass[0].contenido, "Tarifas actualizadas");

    // Windows-1252: «niña» y «acción» en bytes Latin-1/CP1252.
    let base = std::env::temp_dir().join(format!("undaload-rec-sub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("Subs")).expect("mkdir");
    let ruta = base.join("Subs/peli.es.srt");
    let mut cp1252 = b"1\n00:00:30,000 --> 00:00:35,000\nLa ni".to_vec();
    cp1252.push(0xF1);
    cp1252.extend_from_slice(b"a mira la acci");
    cp1252.push(0xF3);
    cp1252.extend_from_slice(b"n.\n");
    std::fs::write(&ruta, cp1252).expect("write");
    let enlace = base.join("peli.enlace.srt");
    std::os::unix::fs::symlink("/etc/hosts", &enlace).expect("symlink");
    std::fs::write(base.join("otra.es.srt"), b"1").expect("otra");
    let todos = subtitulos_de(&base).expect("se lee");
    assert_eq!(todos.len(), 2, "sin el enlace: {todos:?}");
    let hallados = los_del_video(&base.join("peli.mkv"), &todos);
    assert_eq!(hallados, vec![ruta.clone()]);
    let leidos = leer_subtitulos(&ruta);
    assert_eq!(leidos[0].sitio, 30);
    assert!(leidos[0].contenido.contains("niña"));
    assert!(leidos[0].contenido.contains("acción"));
    assert!(leer_subtitulos(&enlace).is_empty(), "nunca sigue enlaces");
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        subtitulos_de(&base).is_none(),
        "con su disco fuera no se sabe"
    );
}

#[test]
fn limpia_control_y_parte_libros_fotos_y_conversaciones() {
    let sucio = "Hola\u{2}falso\u{3}\n\t mundo   cruel";
    assert_eq!(limpiar_texto(sucio, 100), "Hola falso mundo cruel");

    let largo =
        "El farero vigilaba la costa mientras las olas rompían contra el acantilado. ".repeat(30);
    let trozos = partir_texto(4, &largo, 5);
    assert!(trozos.len() >= 2 && trozos.len() <= 5);
    assert!(trozos.iter().all(|t| t.sitio == 4));
    assert!(trozos.iter().all(|t| t.muestra.chars().count() <= 240));

    let foto = de_foto("faro-01", &["playa".into(), "mar".into()]).expect("foto");
    assert_eq!(foto.sitio, 0);
    assert!(foto.contenido.contains("playa"));

    let conv = de_conversacion(
        "Viaje",
        &[
            (true, "¿Dónde anoté las tarifas del tren?".into()),
            (false, "En el PDF de billetes de mayo.".into()),
        ],
    );
    assert_eq!(conv.len(), 1);
    assert_eq!(conv[0].sitio, 0);
    assert!(conv[0].contenido.contains("tarifas"));
}

#[test]
fn reanuda_por_trozo_ordena_literal_antes_y_corta_lo_flojo() {
    let db = Recuerdos::en_memoria().expect("mem");
    let r_lit = reg(TipoFuente::Pdf, "1", Some(1));
    let r_sem = reg(TipoFuente::Subtitulo, "2", Some(2));
    let r_ruido = reg(TipoFuente::Foto, "3", Some(3));
    db.guardar_fuente(
        &r_lit,
        &[TrozoNuevo::nuevo(11, "Cuadro de eclipses solares en 2026").expect("t")],
    )
    .expect("g1");
    db.guardar_fuente(
        &r_sem,
        &[TrozoNuevo::nuevo(185, "La luna cubre completamente al sol al mediodía").expect("t")],
    )
    .expect("g2");
    db.guardar_fuente(
        &r_ruido,
        &[TrozoNuevo::nuevo(0, "Receta de sopa de tomate casera").expect("t")],
    )
    .expect("g3");

    let pend1 = db.pendientes(2).expect("p1");
    assert_eq!(pend1.len(), 2);
    // Guarda solo el primero: simula corte y reanudación exacta.
    db.guardar_vectores(&[(pend1[0].trozo_id, vec![0.2, 0.9, 0.0])])
        .expect("v1");
    let pend2 = db.pendientes(10).expect("p2");
    assert_eq!(pend2.len(), 2, "reanuda en los dos que faltan");
    db.guardar_vectores(&[
        (pend2[0].trozo_id, vec![0.95, 0.1, 0.0]), // escena eclipse (alta afinidad)
        (pend2[1].trozo_id, vec![0.0, 0.0, 1.0]),  // ruido (coseno 0)
    ])
    .expect("v2");
    assert!(db.pendientes(10).expect("p3").is_empty());

    let consulta_vec = vec![1.0_f32, 0.0, 0.0];
    let hay = db
        .buscar("eclipses", Some(&consulta_vec), 10)
        .expect("buscar");
    assert_eq!(hay.len(), 2, "el ruido con coseno 0 no se enseña: {hay:?}");
    assert_eq!(hay[0].clave, "1", "lo literal va primero");
    assert!(hay[0].literal);
    assert_eq!(hay[0].sitio, 11);
    assert_eq!(hay[1].clave, "2", "lo semántico fuerte va detrás");
    assert!(!hay[1].literal);
    assert_eq!(hay[1].sitio, 185);

    // Lo que ya no puede estar sale; de lo que aún no se sabe qué hay, no se toca nada.
    let quedan = HashSet::from([ClaveFuente {
        tipo: TipoFuente::Foto,
        clave: "3".into(),
    }]);
    let sabidas = [TipoFuente::Subtitulo, TipoFuente::Foto];
    assert_eq!(db.dejar_solo(&quedan, &sabidas).expect("dejar"), 1);
    let hay = db.buscar("eclipses", Some(&consulta_vec), 10);
    assert_eq!(hay.expect("buscar").len(), 1);
    assert_eq!(db.resumen(None).expect("res").fuentes, 2);

    // vaciar lo deja limpio.
    db.vaciar().expect("vaciar");
    let res = db.resumen(None).expect("res");
    assert_eq!((res.fuentes, res.trozos, res.pendientes), (0, 0, 0));
}

/// Lo que se borra no se puede leer después en ninguno de sus archivos.
#[test]
fn lo_parecido_de_un_libro_es_solo_suyo_y_viene_entero() {
    let db = Recuerdos::en_memoria().expect("db");
    let largo = format!("La brújula señalaba al norte. {}", "Y llovía. ".repeat(60));
    for (clave, elemento) in [("1", 1), ("2", 2)] {
        let suyos = [
            TrozoNuevo::nuevo(7, &largo).expect("t"),
            TrozoNuevo::nuevo(9, "Receta de sopa de tomate").expect("t"),
        ];
        db.guardar_fuente(&reg(TipoFuente::Libro, clave, Some(elemento)), &suyos)
            .expect("guarda");
    }
    let vectores: Vec<_> = db
        .pendientes(10)
        .expect("pendientes")
        .into_iter()
        .map(|p| {
            let norte = p.texto.contains("norte");
            (
                p.trozo_id,
                if norte {
                    vec![1.0, 0.1]
                } else {
                    vec![0.0, 1.0]
                },
            )
        })
        .collect();
    db.guardar_vectores(&vectores).expect("vectores");
    let hay = db.parecidos_en(2, &[1.0, 0.0], 5).expect("busca");
    assert_eq!(hay.len(), 1, "ni el de otro libro ni la sopa: {hay:?}");
    assert_eq!(hay[0].0, 7);
    assert!(hay[0].1.len() > 600, "el trozo entero y no la muestra");
    assert!(
        db.parecidos_en(3, &[1.0, 0.0], 5)
            .expect("busca")
            .is_empty()
    );
}

#[test]
fn de_lo_olvidado_no_queda_rastro_en_el_disco() {
    let base = std::env::temp_dir().join(format!("undaload-rec-rastro-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir");
    let db = Recuerdos::abrir(&base.join("recuerdos.db")).expect("abrir");
    let hablada = |clave: &str, dice: &str| {
        let trozo = TrozoNuevo::nuevo(0, dice).expect("trozo");
        db.guardar_fuente(&reg(TipoFuente::Conversacion, clave, None), &[trozo])
            .expect("guardar");
    };
    hablada("a", "el ornitorrinco secreto");
    hablada("b", "otra cosa");
    let consta = |que: &str| {
        let archivos = std::fs::read_dir(&base).expect("carpeta").flatten();
        archivos.into_iter().any(|e| {
            let bytes = std::fs::read(e.path()).unwrap_or_default();
            bytes.windows(que.len()).any(|v| v == que.as_bytes())
        })
    };
    assert!(consta("ornitorrinco"));
    assert!(db.olvidar(TipoFuente::Conversacion, "a").expect("olvidar"));
    assert!(!consta("ornitorrinco"), "sigue en el disco");
    assert!(consta("otra"), "lo demás no se toca");
    drop(db);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn base_corrupta_se_recrea_sola() {
    let base = std::env::temp_dir().join(format!("undaload-rec-corrupt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir");
    let ruta = base.join("recuerdos.db");
    std::fs::write(&ruta, b"esto no es sqlite").expect("basura");
    let db = Recuerdos::abrir(&ruta).expect("recrea");
    assert_eq!(db.resumen(Some(&ruta)).expect("res").fuentes, 0);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mide_tamano_de_100_libros_y_200_subtitulos() {
    let base = std::env::temp_dir().join(format!("undaload-rec-size-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir");
    let ruta = base.join("recuerdos.db");
    let db = Recuerdos::abrir(&ruta).expect("abrir");
    // Vector realista de 768 dims normalizado.
    let mut vec_base = vec![0.0_f32; 768];
    for (i, x) in vec_base.iter_mut().enumerate() {
        *x = ((i as f32) * 0.071).sin();
    }
    let n = vec_base.iter().map(|x| x * x).sum::<f32>().sqrt();
    for x in &mut vec_base {
        *x /= n;
    }

    // 100 libros × 200 trozos = 20.000; 200 subtítulos × 120 trozos = 24.000; total = 44.000 trozos.
    let muestra_txt = "En la sala del observatorio hablaron durante horas sobre el próximo eclipse total, las lentes del telescopio y la sombra proyectada sobre el valle.";
    let t0 = std::time::Instant::now();
    let mut total_trozos = 0usize;
    for b in 0..100_i64 {
        let r = reg(TipoFuente::Libro, &format!("b{b}"), Some(b));
        let trozos: Vec<TrozoNuevo> = (0..200_u32)
            .filter_map(|s| TrozoNuevo::nuevo(s, &format!("Libro {b} cap {s}. {muestra_txt}")))
            .collect();
        total_trozos += trozos.len();
        db.guardar_fuente(&r, &trozos).expect("libro");
    }
    for s in 0..200_i64 {
        let r = reg(TipoFuente::Subtitulo, &format!("s{s}"), Some(1000 + s));
        let trozos: Vec<TrozoNuevo> = (0..120_u32)
            .filter_map(|i| TrozoNuevo::nuevo(i * 30, &format!("Escena {s}-{i}. {muestra_txt}")))
            .collect();
        total_trozos += trozos.len();
        db.guardar_fuente(&r, &trozos).expect("sub");
    }
    let t_txt = t0.elapsed();
    let mut guardados = 0usize;
    loop {
        let lote = db.pendientes(500).expect("pend");
        if lote.is_empty() {
            break;
        }
        let pares: Vec<(i64, Vec<f32>)> = lote
            .iter()
            .map(|p| (p.trozo_id, vec_base.clone()))
            .collect();
        guardados += pares.len();
        db.guardar_vectores(&pares).expect("vec");
    }
    let t_query0 = std::time::Instant::now();
    let _ = db
        .buscar("eclipse telescopio", Some(&vec_base), 10)
        .expect("query");
    let t_query = t_query0.elapsed();
    let res = db.resumen(Some(&ruta)).expect("res");
    assert_eq!(guardados, total_trozos);
    println!(
        "T211 MEDIDA 100 libros + 200 subs: fuentes={} trozos={} db={} bytes ({:.2} MiB) texto={:?} total={:?} query={:?}",
        res.fuentes,
        res.trozos,
        res.bytes_en_disco,
        res.bytes_en_disco as f64 / (1024.0 * 1024.0),
        t_txt,
        t0.elapsed(),
        t_query,
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// La versión 1 copiaba las conversaciones con las claves que llevaran: se van sin rastro, y los libros se quedan.
#[test]
fn de_la_que_copiaba_las_claves_solo_se_rehacen_las_conversaciones() {
    const CLAVE: &str = "PezAzul7731";
    let base = std::env::temp_dir().join(format!("undaload-rec-claves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir");
    let ruta = base.join("recuerdos.db");
    let trozo = |texto: &str| TrozoNuevo {
        sitio: 0,
        contenido: texto.to_owned(),
        muestra: texto.to_owned(),
    };
    {
        let r = Recuerdos::abrir(&ruta).expect("abre");
        let libro = reg(TipoFuente::Libro, "1", Some(1));
        r.guardar_fuente(&libro, &[trozo("El faro de la isla")])
            .expect("libro");
        let charla = reg(TipoFuente::Conversacion, "9-9-9", None);
        r.guardar_fuente(&charla, &[trozo(&format!("la clave es {CLAVE}"))])
            .expect("charla");
        r.db()
            .pragma_update(None, "user_version", CON_CLAVES)
            .expect("versión");
    }
    let r = Recuerdos::abrir(&ruta).expect("abre");
    assert_eq!(r.resumen(None).expect("resumen").fuentes, 1);
    let libro = reg(TipoFuente::Libro, "1", Some(1));
    assert!(r.al_dia(&libro).expect("al día"), "el libro sigue");
    for detras in ["", "-wal"] {
        let bytes = std::fs::read(base.join(format!("recuerdos.db{detras}"))).unwrap_or_default();
        let esta = |de: &str| {
            bytes
                .windows(de.len())
                .any(|v| v.eq_ignore_ascii_case(de.as_bytes()))
        };
        assert!(!esta(CLAVE), "queda en recuerdos.db{detras}");
    }
    let _ = std::fs::remove_dir_all(&base);
}
