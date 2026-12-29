use std::sync::Mutex;

use undaload_engines::store::Elemento;
use undaload_engines::textos::Trozo;

use super::*;
use crate::biblioteca::{Lectura, Sitio, textos};

fn ficha(id: i64, ruta: &str) -> Ficha {
    let e = Elemento {
        id,
        ruta: PathBuf::from("/yo").join(ruta),
        en_carpeta: true,
        adulto: Some(false),
        tamano: 1_000,
        modificado: id,
        ..Elemento::default()
    };
    let l = Lectura::de(&e.ruta, false, &["/yo".into()]);
    Ficha::nueva(e, l)
}

fn con(fichas: Vec<Ficha>) -> State {
    let mut s = State::default();
    s.preferencias.leer_por_dentro = true;
    s.biblioteca.cargada = true;
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s
}

fn hallado(tipo: TipoFuente, elemento: i64, sitio: u32) -> HalladoRecuerdo {
    HalladoRecuerdo {
        tipo,
        clave: elemento.to_string(),
        elemento: Some(elemento),
        sitio,
        trozo: "Las tarifas de envío de este año son otras".into(),
        literal: true,
        afinidad: 1.0,
        mas_sitios: 0,
    }
}

fn guardar(db: &Recuerdos, tipo: TipoFuente, clave: &str, dice: &str) {
    let suya = RegistroFuente {
        tipo,
        clave: clave.to_owned(),
        elemento: clave.parse().ok(),
        modificado: 1,
        tamano: 1,
        marca: String::new(),
    };
    let trozo = TrozoNuevo::nuevo(0, dice).expect("trozo");
    db.guardar_fuente(&suya, &[trozo]).expect("guardar");
}

fn hay(db: &Recuerdos, que: &str) -> usize {
    db.buscar(que, None, 10).expect("buscar").len()
}

#[test]
fn lo_que_no_puede_salir_ni_entra_ni_se_ensena() {
    let mut adulta = ficha(2, "Documentos/Otro.pdf");
    adulta.e.adulto = Some(true);
    let mut privada = ficha(3, "Libros/Privado.epub");
    privada.e.privado = true;
    let mut tirada = ficha(4, "Libros/Tirado.epub");
    tirada.e.tirado = 1;
    let mut s = con(vec![
        ficha(1, "Documentos/Tarifas.pdf"),
        adulta,
        privada,
        tirada,
        ficha(5, "Vídeos/Escondido.mkv"),
        ficha(6, "Documentos/.oculto.pdf"),
    ]);
    let clase = s.biblioteca.ficha(5).expect("está").l.clase;
    s.preferencias
        .biblioteca
        .ocultas
        .insert(clase.id().to_owned());
    let entran: Vec<String> = las_que_pueden(&s).into_iter().map(|f| f.clave).collect();
    assert_eq!(entran, ["1"]);
    // Aunque se preparara antes de serlo, al enseñarlo se vuelve a mirar.
    let viejos: Vec<_> = (1..=6).map(|id| hallado(TipoFuente::Pdf, id, 4)).collect();
    let salen = se_ensena(&s, "el PDF que mencionaba tarifas", &viejos);
    assert_eq!(salen.len(), 1);
    assert_eq!((salen[0].elemento, &*salen[0].donde), (Some(1), "Página 5"));
    assert_eq!(salen[0].buscado, "tarifas", "eso se busca al abrirlo");
}

#[test]
fn las_conversaciones_no_salen_en_privado_ni_despues_de_borrarlas() {
    let mut s = con(Vec::new());
    s.conversaciones.poner_de_muestra(&[("Un viaje", 100, 2)]);
    let id = s.conversaciones.lista[0].id.clone();
    let db = Arc::new(Recuerdos::en_memoria().expect("base"));
    guardar(&db, TipoFuente::Conversacion, &id, "Tarifas de tren");
    con_base(&mut s, Arc::clone(&db));
    let suyos = db.buscar("tarifas", None, 10).expect("buscar");
    assert_eq!(se_ensena(&s, "tarifas", &suyos).len(), 1);
    s.preferencias.privada = true;
    assert!(se_ensena(&s, "tarifas", &suyos).is_empty());
    assert_eq!(hay(&db, "tarifas"), 1, "apagarlo no obliga a rehacerlo");
    s.preferencias.privada = false;
    olvidar_conversaciones(&mut s, vec![id]);
    s.entorno.fin_de_la_fila().recv().expect("borrado");
    assert_eq!(hay(&db, "tarifas"), 0);
}

#[test]
fn se_abre_por_su_pagina_su_segundo_o_su_mensaje() {
    let mut s = con(vec![
        ficha(1, "Documentos/Tarifas.pdf"),
        ficha(2, "Vídeos/Eclipses.mkv"),
    ]);
    let mut tx = Tx::default();
    let pdf = hallado(TipoFuente::Pdf, 1, 11);
    let h = se_ensena(&s, "tarifas", std::slice::from_ref(&pdf)).remove(0);
    abrir(&mut s, &h, &mut tx);
    let ruta = PathBuf::from("/yo/Documentos/Tarifas.pdf");
    let va = Some((ruta.clone(), "tarifas".to_owned(), 11));
    assert_eq!(s.visor.por_buscar, va);
    // Lo que lo dice con otras palabras se busca con las suyas.
    let otras = HalladoRecuerdo {
        literal: false,
        ..pdf
    };
    let h = se_ensena(&s, "precios", &[otras]).remove(0);
    abrir(&mut s, &h, &mut tx);
    let va = Some((ruta, "Las tarifas de envío de".to_owned(), 11));
    assert_eq!(s.visor.por_buscar, va);

    let sub = [hallado(TipoFuente::Subtitulo, 2, 185)];
    let h = se_ensena(&s, "tarifas", &sub).remove(0);
    assert_eq!(h.donde, "3:05");
    abrir(&mut s, &h, &mut tx);
    let pedido = s.por_abrir.as_ref().expect("se abre");
    assert_eq!(pedido.en_segundo, Some(185));
}

/// Un hilo de verdad, con todo lo que tarda: lo de una clase que aún no se ha leído no se toca.
#[test]
fn al_abrir_la_app_no_se_pierde_lo_de_lo_que_aun_no_se_ha_leido() {
    let db = Arc::new(Recuerdos::en_memoria().expect("base"));
    guardar(&db, TipoFuente::Conversacion, "de-ayer", "Tarifas de tren");
    guardar(&db, TipoFuente::Pdf, "7", "Tarifas que ya no están");
    let mut s = con(vec![ficha(1, "Documentos/Tarifas.pdf")]);
    con_base(&mut s, Arc::clone(&db));
    poner_al_dia(&mut s);
    latir(&mut s);
    let hasta = Instant::now() + Duration::from_secs(90);
    while hay(&db, "tarifas") > 1 {
        assert!(Instant::now() < hasta, "no se pone al día");
        std::thread::sleep(Duration::from_millis(10));
    }
    let queda = db.buscar("tarifas", None, 10).expect("buscar");
    assert_eq!(queda[0].tipo, TipoFuente::Conversacion);
}

fn taller(s: &State, db: &Arc<Recuerdos>, a_solas: impl Fn() -> bool + Send + 'static) -> Taller {
    Taller {
        db: Arc::clone(db),
        ruta: None,
        buzon: s.entorno.buzon(),
        hilos: s.entorno.runtime.handle().clone(),
        en_uso: Arc::default(),
        a_solas: Box::new(a_solas),
        energia: Some((Instant::now(), true)),
        contado: None,
        faena: None,
    }
}

#[test]
fn se_prepara_a_solas_y_al_acabar_no_se_despierta_mas() {
    let base = std::env::temp_dir().join(format!("undaload-aquello-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let video = base.join("Corto.mkv");
    std::fs::write(&video, b"v").expect("vídeo");
    let srt = "1\n00:01:12,000 --> 00:01:15,000\nMira, un eclipse.\n";
    std::fs::write(base.join("Corto.es.srt"), srt).expect("subtítulos");
    let textos = Textos::en_memoria().expect("textos");
    let dice = Trozo {
        sitio: 3,
        texto: "Las tarifas de este año".into(),
    };
    textos.guardar(1, 1, 1_000, &[dice]).expect("leído");

    let mut suyo = ficha(2, "x");
    suyo.e.ruta = video;
    suyo.l = Lectura::de(&suyo.e.ruta, false, std::slice::from_ref(&base));
    let s = con(vec![ficha(1, "Documentos/Tarifas.pdf"), suyo]);
    let db = Arc::new(Recuerdos::en_memoria().expect("base"));
    let faena = || Faena {
        fuentes: las_que_pueden(&s),
        ..Faena::default()
    };
    // Con alguien delante no se hace nada, y se vuelve a mirar más tarde.
    let solo = Arc::new(Mutex::new(false));
    let mirar = Arc::clone(&solo);
    let mut t = taller(&s, &db, move || *mirar.lock().expect("solo"));
    t.faena = Some(Faena {
        textos: Some(crate::perezosa::Perezosa::ya(Arc::new(textos))),
        ..faena()
    });
    assert_eq!(t.un_rato(), Some(ESPERA));
    assert_eq!(hay(&db, "eclipse"), 0);
    *solo.lock().expect("solo") = true;
    let mut vueltas = 0;
    while t.un_rato().is_some() {
        vueltas += 1;
        assert!(vueltas < 10, "no acaba");
    }
    assert!(t.faena.is_none(), "sin nada pendiente espera sin despertar");
    let sale = db.buscar("eclipse", None, 5).expect("buscar");
    assert_eq!((sale[0].tipo, sale[0].sitio), (TipoFuente::Subtitulo, 72));
    assert_eq!(db.buscar("tarifas", None, 5).expect("buscar")[0].sitio, 3);

    // Con su disco fuera se queda lo que se sabía.
    std::fs::rename(&base, base.with_extension("fuera")).expect("desconectar");
    t.faena = Some(faena());
    while t.un_rato().is_some() {}
    assert_eq!(hay(&db, "eclipse"), 1);
    let _ = std::fs::remove_dir_all(base.with_extension("fuera"));
}

#[test]
fn sin_bateria_ni_corriente_se_espera() {
    let s = con(vec![ficha(1, "Documentos/Tarifas.pdf")]);
    let db = Arc::new(Recuerdos::en_memoria().expect("base"));
    let mut t = taller(&s, &db, || true);
    t.energia = Some((Instant::now(), false));
    t.faena = Some(Faena {
        fuentes: las_que_pueden(&s),
        ..Faena::default()
    });
    assert_eq!(t.un_rato(), Some(ESPERA));
}

#[test]
fn por_una_orden_de_la_paleta_no_se_pone_en_marcha_el_modelo() {
    let paleta = |texto, en_marcha| merece_la_pena(Origen::Paleta, texto, en_marcha);
    assert!(!paleta("ajustes", true));
    assert!(!paleta("modo tranquilo", false));
    assert!(paleta("eclipse solar", true));
    assert!(paleta("cuando hablan de eclipses", false));
    assert!(merece_la_pena(Origen::Biblioteca, "eclipse solar", false));
}

#[test]
fn undine_contesta_con_lo_suyo_y_si_no_lo_tiene_sigue_el_modelo() {
    let mut s = con(vec![ficha(1, "Documentos/Tarifas.pdf")]);
    let db = Arc::new(Recuerdos::en_memoria().expect("base"));
    guardar(&db, TipoFuente::Pdf, "1", "Las tarifas de este año");
    con_base(&mut s, db);
    assert!(!preguntado(&mut s, "¿qué peli me recomiendas?"));
    assert!(s.mensajes.is_empty());
    assert!(preguntado(&mut s, "el PDF que mencionaba tarifas"));
    let (vuelta, i) = (s.mensajes.vuelta(), s.mensajes.len() - 1);
    contestar(&mut s, vuelta, i, &[hallado(TipoFuente::Pdf, 1, 4)], true);
    let m = &s.mensajes[i];
    assert_eq!(m.texto, "Sale en «Tarifas» (página 5).");
    assert_eq!(m.salen.len(), 1);
    let eco = m.eco.as_ref().expect("eco").para_modelo(&[]);
    assert!(!eco.contains("Tarifas"), "sale del Mac: {eco}");

    // Aún puede llegar más: mientras, se espera.
    assert!(preguntado(&mut s, "¿dónde salía un faro?"));
    let i = s.mensajes.len() - 1;
    contestar(&mut s, vuelta, i, &[], false);
    assert_eq!(s.mensajes.len(), i + 1);
    contestar(&mut s, vuelta, i, &[], true);
    assert!(
        s.mensajes.iter().all(|m| m.texto != "Miro en lo tuyo…"),
        "lo coge el modelo"
    );
    // Lo de otra conversación no se pone en esta.
    let antes = s.mensajes.len();
    contestar(&mut s, vuelta + 1, 1, &[], true);
    assert_eq!(s.mensajes.len(), antes);
}

#[test]
fn en_la_biblioteca_sale_una_vez_y_solo_donde_se_esta() {
    let mut s = con(vec![
        ficha(1, "Documentos/Tarifas.pdf"),
        ficha(2, "Vídeos/Eclipses.mkv"),
    ]);
    let pone = |s: &mut State| {
        s.biblioteca.textos.pedido = "tarifas".into();
        s.recuerdos.biblioteca = Buscado {
            numero: 1,
            texto: "tarifas".into(),
            hallados: vec![
                hallado(TipoFuente::Pdf, 1, 0),
                hallado(TipoFuente::Subtitulo, 2, 5),
            ],
        };
    };
    pone(&mut s);
    assert_eq!(textos::salen_ademas(&s).len(), 2);
    s.biblioteca.textos.hallados = vec![undaload_engines::textos::Hallado {
        elemento: 1,
        sitio: 0,
        fragmento: "tarifas".into(),
        veces: 1,
    }];
    let ademas = textos::salen_ademas(&s);
    assert_eq!(ademas.len(), 1, "el PDF ya sale por lo que dice");
    assert_eq!(ademas[0].elemento, Some(2));
    s.biblioteca.sitio = Sitio::Adultos;
    assert!(textos::salen_ademas(&s).is_empty());
}

/// Con una Biblioteca grande, repasarla no se puede notar.
#[test]
fn repasar_veinte_mil_no_se_nota() {
    let fichas = (0..20_000).map(|i| ficha(i, &format!("Documentos/Papel {i}.pdf")));
    let s = con(fichas.collect());
    let antes = Instant::now();
    assert_eq!(las_que_pueden(&s).len(), 20_000);
    let tarda = antes.elapsed();
    println!("repasar 20.000: {tarda:?}");
    assert!(tarda < Duration::from_secs(1), "{tarda:?}");
}

/// Abrir las dos bases crea y repasa archivos: la ventana solo las pasa a quien va a leerlas.
#[test]
fn repasar_no_abre_las_bases_en_la_ventana() {
    let mut s = State::default();
    let base = la_base(&mut s);
    let indice = crate::biblioteca::textos::el_indice(&mut s);
    assert!(!base.esta_abierta() && !indice.esta_abierta());
    assert!(base.usar().is_some() && indice.usar().is_some());
    assert!(Arc::ptr_eq(&base, &la_base(&mut s)), "siempre la misma");
}
