//! Lo que hace la app con lo que le piden los móviles y los aparatos.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::oneshot;
use undaload_casa::pagina::{Donde, Miniatura, Pide, Servible};
use undaload_engines::store::Elemento;

use super::movil::{Pregunta, atender};
use super::{Cuadro, Lejos, Suceso, que_piden, recibir};
use crate::biblioteca::{CON_MALWARE, Ficha, LIMPIO, SIN_GARANTIAS, lectura::Lectura};
use crate::runtime::Entorno;
use crate::state::{Dialogo, State};

/// Una Biblioteca con lo que un móvil puede ver y lo que no.
fn con_biblioteca() -> (State, PathBuf) {
    let base = std::env::temp_dir().join(format!(
        "undaload-movil-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&base).unwrap();
    let base = base.canonicalize().unwrap();
    let nuevo = |id, nombre: &str, cambia: fn(&mut Elemento)| {
        let ruta = base.join(nombre);
        std::fs::write(&ruta, nombre).unwrap();
        let mut e = Elemento {
            id,
            tamano: nombre.len() as u64,
            anadido: id,
            bajado: true,
            acceso: LIMPIO,
            en_carpeta: true,
            ruta,
            ..Elemento::default()
        };
        cambia(&mut e);
        let l = Lectura::de(&e.ruta, false, &[]);
        Ficha::nueva(e, l)
    };
    let fichas = vec![
        nuevo(1, "Metropolis (1927) 1080p.mp4", |_| {}),
        nuevo(2, "Nina Simone - Feeling Good.mp3", |_| {}),
        nuevo(3, "Drácula.epub", |_| {}),
        nuevo(4, "Con trampa.mp4", |e| e.acceso = CON_MALWARE),
        nuevo(5, "Sin mirar.mp4", |e| e.acceso = SIN_GARANTIAS),
        nuevo(6, "De mayores.mp4", |e| e.adulto = Some(true)),
        nuevo(7, "En la papelera.mp4", |e| e.tirado = 9),
        nuevo(8, "Ya no está.mp4", |e| e.falta = true),
        nuevo(9, "En iCloud.mp4", |e| e.en_nube = true),
    ];
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    s.biblioteca.poner_fichas(Arc::new(fichas));
    (s, base)
}

fn escena(s: &mut State, cual: &str) {
    let suya = crate::escenas::ESCENAS.iter().find(|e| e.0 == cual);
    (suya.expect("la escena").1)(s);
}

fn pide(s: &mut State, que: Pide) -> Result<Value, String> {
    let (contesta, mut dicho) = oneshot::channel();
    atender(s, Pregunta::Hacer(que, contesta));
    dicho.try_recv().expect("contesta en el momento")
}

fn archivo(s: &mut State, id: i64) -> Option<Servible> {
    let (contesta, mut dicho) = oneshot::channel();
    atender(s, Pregunta::Archivo(id, contesta));
    dicho.try_recv().unwrap()
}

fn biblioteca(s: &mut State, clase: Option<&str>, texto: &str) -> Value {
    let que = Pide::Biblioteca {
        clase: clase.map(str::to_owned),
        texto: texto.to_owned(),
        desde: 0,
    };
    pide(s, que).unwrap()
}

fn titulos(v: &Value) -> Vec<&str> {
    let fichas = v["fichas"].as_array().unwrap();
    fichas
        .iter()
        .map(|f| f["titulo"].as_str().unwrap())
        .collect()
}

/// Añadir una carpeta es verla en este Mac. Desde el móvil, solo cuando se dice.
#[test]
fn una_carpeta_anadida_no_sale_al_movil_hasta_que_se_dice() {
    let (mut s, base) = con_biblioteca();
    let suyas = s.biblioteca.fichas.iter().take(3).map(|f| {
        let mut f = (**f).clone();
        // La tercera la bajó la app a esa misma carpeta: se ve como siempre.
        f.e.bajado = f.e.id == 3;
        f
    });
    let suyas = Arc::new(suyas.collect());
    s.biblioteca.poner_fichas(suyas);
    s.preferencias.biblioteca.solo_aqui.insert(base.clone());
    assert_eq!(biblioteca(&mut s, None, "")["total"], 1);
    assert!(archivo(&mut s, 1).is_none(), "ni pidiéndolo por su número");
    crate::biblioteca::acciones::desde_el_movil(&mut s, &base, true);
    assert_eq!(biblioteca(&mut s, None, "")["total"], 3);
    assert!(archivo(&mut s, 1).is_some());
    let _ = std::fs::remove_dir_all(base);
}

/// Ni al dejar de mirarla, que sus favoritos se quedan, ni al decir dónde está ahora empieza a verse desde el móvil.
#[test]
fn lo_de_una_carpeta_solo_de_aqui_sigue_sin_salir_si_se_quita_o_cambia_de_sitio() {
    let (mut s, base) = con_biblioteca();
    let en = |s: &mut State, donde: &Path| {
        let suyas = s.biblioteca.fichas.iter().take(3).map(|f| {
            let mut f = (**f).clone();
            f.e.bajado = false;
            f.e.ruta = donde.join(f.e.ruta.file_name().unwrap());
            f
        });
        let suyas = Arc::new(suyas.collect());
        s.biblioteca.poner_fichas(suyas);
    };
    en(&mut s, &base);
    s.preferencias.biblioteca.solo_aqui.insert(base.clone());
    crate::biblioteca::acciones::quitar_carpeta(&mut s, &base);
    assert_eq!(biblioteca(&mut s, None, "")["total"], 0, "al quitarla");
    assert!(archivo(&mut s, 1).is_none());
    let nueva = base.with_extension("otro disco");
    crate::biblioteca::acciones::pasar_carpeta(&mut s, base.clone(), nueva.clone());
    en(&mut s, &nueva);
    assert_eq!(biblioteca(&mut s, None, "")["total"], 0, "al cambiar");
    assert!(archivo(&mut s, 1).is_none());
    // La que sí se veía sigue viéndose en su sitio nuevo.
    s.preferencias.biblioteca.solo_aqui.clear();
    crate::biblioteca::acciones::pasar_carpeta(&mut s, nueva, base.clone());
    en(&mut s, &base);
    assert_eq!(biblioteca(&mut s, None, "")["total"], 3);
    let _ = std::fs::remove_dir_all(base);
}

/// Lo que se recuerda por su sitio va con la carpeta: por dónde iba, si está visto y las reglas que llevan a ella.
#[test]
fn lo_que_se_recuerda_de_una_carpeta_va_con_ella() {
    use crate::reglas::{Cuando, Limite, Regla};
    let (mut s, base) = con_biblioteca();
    let nueva = base.with_extension("otro disco");
    let id = |c: &Path| format!("{}{}/playa.mp4", undaload_engines::store::SUYO, c.display());
    let archivo = |c: &Path| c.join("playa.mp4");
    let obra = |c: &Path| crate::continuar::obra_de(&id(c), &archivo(c));
    assert!(
        obra(&base).contains(base.to_str().unwrap()),
        "va por su sitio"
    );
    let mirada = undaload_engines::store::Mirada {
        obra: obra(&base),
        ruta: archivo(&base).to_string_lossy().into_owned(),
        segundo: 90.0,
        ..Default::default()
    };
    s.continuar.miradas.insert(obra(&base), mirada);
    let regla = Regla {
        cuando: Cuando::Clase(crate::biblioteca::Clase::Peliculas),
        carpeta: base.join("Cine"),
        idioma: None,
        limite: Limite::default(),
    };
    s.preferencias.reglas.todas = vec![regla];
    crate::biblioteca::acciones::pasar_carpeta(&mut s, base.clone(), nueva.clone());
    let hecha = crate::biblioteca::Noticia::Pasada(Ok((base.clone(), nueva.clone(), 0)));
    crate::biblioteca::recibir(&mut s, hecha);
    let suya = s
        .continuar
        .miradas
        .get(&obra(&nueva))
        .expect("sigue por ahí");
    assert_eq!(
        (suya.segundo, Path::new(&suya.ruta)),
        (90.0, &*archivo(&nueva))
    );
    assert_eq!(s.preferencias.reglas.todas[0].carpeta, nueva.join("Cine"));
    assert!(s.preferencias.destinos.contains(&nueva.join("Cine")));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn al_movil_solo_le_llega_lo_analizado_y_a_la_vista() {
    let (mut s, base) = con_biblioteca();
    let v = biblioteca(&mut s, None, "");
    assert_eq!(v["total"], 3, "{v}");
    assert!(titulos(&v).iter().any(|t| t.starts_with("Metropolis")));
    // Nada de lo que se manda dice dónde está en el disco.
    assert!(!v.to_string().contains(base.to_str().unwrap()));
    for id in 1..=3 {
        assert!(archivo(&mut s, id).is_some(), "{id}");
    }
    // Pedirlo por su número, sin que salga en la lista, tampoco vale.
    for id in [4, 5, 6, 7, 8, 9, 0, -1, 99] {
        assert!(archivo(&mut s, id).is_none(), "{id}");
    }
    let uno = biblioteca(&mut s, None, "dracula");
    assert_eq!(
        (titulos(&uno).len(), &uno["fichas"][0]["forma"]),
        (1, &json!("otro"))
    );
    let clase = uno["fichas"][0].clone();
    assert!(clase["avance"].is_null());
    let _ = std::fs::remove_dir_all(base);
}

/// El catálogo para otro aparato lleva los libros, y ninguno de los que no se enseñan en el móvil.
#[test]
fn el_catalogo_lleva_solo_los_libros_que_se_pueden_ver() {
    let (mut s, base) = con_biblioteca();
    let mut fichas: Vec<Ficha> = s
        .biblioteca
        .fichas
        .iter()
        .map(|f| Ficha::clone(f))
        .collect();
    let nuevo = |id: i64, nombre: &str, cambia: fn(&mut Elemento)| {
        let mut e = Elemento {
            id,
            ruta: base.join(nombre),
            anadido: id,
            ..fichas[2].e.clone()
        };
        std::fs::write(&e.ruta, nombre).unwrap();
        cambia(&mut e);
        let l = Lectura::de(&e.ruta, false, &[]);
        Ficha::nueva(e, l)
    };
    let mas = [
        nuevo(20, "Frankenstein.pdf", |_| {}),
        nuevo(24, "Factura de la luz.pdf", |e| e.bajado = false),
        nuevo(21, "Reservado.epub", |e| e.privado = true),
        nuevo(22, "De mayores.epub", |e| e.adulto = Some(true)),
        nuevo(23, "Sin mirar.epub", |e| e.acceso = SIN_GARANTIAS),
    ];
    fichas.extend(mas);
    s.biblioteca.poner_fichas(Arc::new(fichas));
    let mut libros = |texto: &str, desde: usize, cuantos: usize| {
        let (contesta, mut dicho) = oneshot::channel();
        atender(
            &mut s,
            Pregunta::Libros(texto.to_owned(), desde, cuantos, contesta),
        );
        let hay = dicho.try_recv().expect("contesta en el acto");
        let ids: Vec<i64> = hay.libros.iter().map(|l| l.id).collect();
        (ids, hay.total)
    };
    let (mut todos, total) = libros("", 0, 50);
    todos.sort_unstable();
    assert_eq!((todos, total), (vec![3, 20], 2));
    let (uno, total) = libros("", 1, 50);
    assert_eq!((uno.len(), total), (1, 2));
    assert_eq!(libros("drácula", 0, 50), (vec![3], 1));
    assert_eq!(libros("mayores", 0, 50), (vec![], 0));

    // Saber su número no basta: ni lo que se calla, ni lo que no es un libro.
    let mut uno = |id| {
        let (contesta, mut dicho) = oneshot::channel();
        atender(&mut s, Pregunta::Libro(id, contesta));
        dicho.try_recv().expect("contesta en el acto").is_some()
    };
    for (id, se_da) in [(3, true), (20, true), (1, false), (21, false), (22, false)] {
        assert_eq!(uno(id), se_da, "{id}");
    }
    for id in [23, 24, 99] {
        assert!(!uno(id), "{id}");
    }
    std::fs::remove_dir_all(base).unwrap();
}

/// Como en el Mac: una serie es una tarjeta con lo suyo dentro, y de varias copias se da la mejor.
#[test]
fn lo_que_va_junto_en_el_mac_es_una_tarjeta_en_el_movil() {
    let (mut s, base) = con_biblioteca();
    let mut fichas: Vec<Ficha> = s.biblioteca.fichas.iter().map(|f| (**f).clone()).collect();
    let nuevas = [
        (20, "Silo/Silo S01E01.mkv", None),
        (21, "Silo/Silo S01E02.mkv", None),
        (22, "Silo/Silo S01E03.mkv", Some(true)),
        (23, "Metropolis (1927) 2160p mas grande.mkv", None),
    ];
    for (id, nombre, adulto) in nuevas {
        let ruta = base.join(nombre);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, nombre).unwrap();
        let e = Elemento {
            id,
            tamano: 1_000 * id as u64,
            anadido: id,
            bajado: true,
            acceso: LIMPIO,
            en_carpeta: true,
            adulto,
            ruta,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[]);
        fichas.push(Ficha::nueva(e, l));
    }
    s.biblioteca.poner_fichas(Arc::new(fichas));
    crate::biblioteca::poner_al_dia_ya(&mut s);
    let v = biblioteca(&mut s, None, "");
    let en_el_mac: Vec<&str> = s.biblioteca.entradas.iter().map(|e| &*e.titulo).collect();
    // Lo que no se da al móvil sale en el Mac y aquí no: lo demás, con el mismo nombre y en el mismo orden.
    let mut del_mac = en_el_mac.iter();
    let suyos = titulos(&v);
    assert!(
        suyos.iter().all(|t| del_mac.any(|m| m == t)),
        "{suyos:?} no va como {en_el_mac:?}"
    );
    let tarjetas = v["fichas"].as_array().unwrap();
    let serie = tarjetas.iter().find(|f| f["forma"] == "grupo").unwrap();
    assert_eq!(serie["titulo"], "Silo");
    let ids: Vec<_> = serie["dentro"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].clone())
        .collect();
    assert_eq!(ids, [20, 21], "la de adultos no va dentro: {serie}");
    assert!(serie["pie"].as_str().unwrap().starts_with("2 capítulos"));
    let pelis: Vec<_> = tarjetas
        .iter()
        .filter(|f| f["titulo"].as_str().unwrap().starts_with("Metropolis"))
        .collect();
    assert_eq!(pelis.len(), 1, "dos copias son una");
    assert_eq!(pelis[0]["id"], 23);
    assert!(pelis[0]["pie"].as_str().unwrap().ends_with("2 copias"));
    // Al buscar salen sueltas, como en el Mac.
    assert_eq!(biblioteca(&mut s, None, "silo")["total"], 2);
    assert_eq!(biblioteca(&mut s, Some("no-existe"), "")["total"], 0);
    let _ = std::fs::remove_dir_all(base);
}

fn miniatura(s: &mut State, de: Miniatura) -> Option<bool> {
    let (contesta, mut dicho) = oneshot::channel();
    atender(s, Pregunta::Miniatura(de, true, contesta));
    let (suelta, paleta) = dicho.try_recv().ok()??;
    let (ancho, alto, rgb) = suelta.acabar(&paleta, true, [64.0, 46.0], 2.0)?;
    assert_eq!((ancho, alto, rgb.len()), (128, 92, 128 * 92 * 3));
    let fondo = &rgb[..3];
    Some(
        rgb.chunks(3)
            .any(|p| p.iter().zip(fondo).any(|(a, b)| a.abs_diff(*b) > 60)),
    )
}

#[test]
fn el_movil_ve_la_miniatura_de_la_app_y_solo_de_lo_que_se_le_da() {
    let (mut s, base) = con_biblioteca();
    for id in 1..=3 {
        assert_eq!(miniatura(&mut s, Miniatura::Ficha(id)), Some(true), "{id}");
    }
    for id in [4, 5, 6, 7, 8, 9, 0, 99] {
        assert_eq!(miniatura(&mut s, Miniatura::Ficha(id)), None, "{id}");
        assert_eq!(miniatura(&mut s, Miniatura::Grupo(id)), None, "{id}");
    }
    s.altas.insert(
        "a".into(),
        crate::state::Alta {
            titulo: "Sintel".to_owned(),
            ..Default::default()
        },
    );
    let de = |id: &str| Miniatura::Descarga(id.to_owned());
    assert_eq!(miniatura(&mut s, de("alta:a")), Some(true));
    assert_eq!(miniatura(&mut s, de("alta:no")), None);
    assert_eq!(miniatura(&mut s, de("no está")), None);
    let _ = std::fs::remove_dir_all(base);
}

/// Con hilos de verdad no está al momento: el móvil la espera, y le llega al componerse.
#[test]
fn una_miniatura_que_se_esta_componiendo_llega_despues() {
    let (mut s, base) = con_biblioteca();
    s.casa.web.direcciones = vec![([127, 0, 0, 1].into(), 1)];
    let buzon = s.entorno.buzon();
    s.estampas = crate::estampas::Estampas::default();
    s.estampas.encender(buzon);
    let (contesta, mut dicho) = oneshot::channel();
    atender(
        &mut s,
        Pregunta::Miniatura(Miniatura::Ficha(3), false, contesta),
    );
    assert!(dicho.try_recv().is_err(), "aún no está");
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let hecha = loop {
        assert!(std::time::Instant::now() < limite, "no llega");
        std::thread::sleep(std::time::Duration::from_millis(10));
        while let Some(e) = s.entorno.siguiente_evento() {
            if let crate::runtime::Evento::Estampas(e) = e {
                crate::estampas::recibir(&mut s, e);
            }
        }
        super::movil::dar_laminas(&mut s);
        if let Ok(hecha) = dicho.try_recv() {
            break hecha;
        }
    };
    assert!(hecha.is_some());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn lo_que_se_ve_en_el_movil_sigue_en_el_mac_y_al_reves() {
    let (mut s, base) = con_biblioteca();
    let ver = |segundo| Pide::Visto {
        id: 1,
        segundo,
        dura: 9_000.0,
    };
    pide(&mut s, ver(1_830.0)).unwrap();
    let v = biblioteca(&mut s, None, "metropolis");
    assert_eq!(v["fichas"][0]["segundo"], 1_830.0);
    let avance = v["fichas"][0]["avance"].as_f64().unwrap();
    assert!((avance - 0.203).abs() < 0.01, "{avance}");
    // Donde lo mira el reproductor.
    let ruta = base.join("Metropolis (1927) 1080p.mp4");
    let suyo = (
        format!("{}{}", crate::reproduccion::SUYO, ruta.display()),
        0,
    );
    assert!((s.por_donde_iba[&suyo].segundo - 1_830.0).abs() < 0.1);
    // Y si se sigue allí, el móvil lo sabe.
    s.por_donde_iba.get_mut(&suyo).unwrap().segundo = 4_000.0;
    assert_eq!(
        biblioteca(&mut s, None, "metropolis")["fichas"][0]["segundo"],
        4_000.0
    );
    // Lo que no puede ser no se apunta.
    for (segundo, dura) in [
        (f64::NAN, 10.0),
        (-1.0, 10.0),
        (5.0, 0.0),
        (5.0, f64::INFINITY),
    ] {
        let malo = Pide::Visto {
            id: 1,
            segundo,
            dura,
        };
        pide(&mut s, malo).unwrap();
        assert!((s.por_donde_iba[&suyo].segundo - 4_000.0).abs() < 0.1);
    }
    let _ = std::fs::remove_dir_all(base);
}

/// Saber su número no basta: lo que no se enseña en el móvil tampoco cambia desde él por dónde se iba.
#[test]
fn el_movil_no_cambia_por_donde_se_iba_en_lo_que_no_ve() {
    let (mut s, base) = con_biblioteca();
    let mut fichas: Vec<Ficha> = s.biblioteca.fichas.iter().map(|f| (**f).clone()).collect();
    // Lo pedido en privado.
    let mut privada = fichas[0].clone();
    (privada.e.id, privada.e.privado) = (10, true);
    privada.e.ruta = base.join("Reservada (1950).mp4");
    fichas.push(privada);
    s.biblioteca.poner_fichas(Arc::new(fichas));
    let ver = |id| Pide::Visto {
        id,
        segundo: 1_830.0,
        dura: 9_000.0,
    };
    for id in [4, 5, 6, 7, 8, 9, 10, 99] {
        pide(&mut s, ver(id)).unwrap();
        assert!(s.por_donde_iba.is_empty(), "{id}");
        assert!(s.continuar.miradas().is_empty(), "{id}");
    }
    pide(&mut s, ver(1)).unwrap();
    assert_eq!((s.por_donde_iba.len(), s.continuar.miradas().len()), (1, 1));
    let _ = std::fs::remove_dir_all(base);
}

/// De un torrent que su motor aún no conoce no se sabe qué número lleva cada archivo: no se apunta en otro. Lo que
/// llega en una carpeta sin ser un torrent va cada cosa por su cuenta.
#[test]
fn lo_visto_en_el_movil_no_se_apunta_en_otro_archivo() {
    use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
    let (mut s, base) = con_biblioteca();
    let mut fichas = Vec::new();
    for (id, de, nombre) in [
        (20, "aa", "Uno (1950).mp4"),
        (21, "aa", "Dos (1951).mp4"),
        (30, "casa:7", "Tres (1952).mp4"),
        (31, "casa:7", "Cuatro (1953).mp4"),
    ] {
        let ruta = base.join(de).join(nombre);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(&ruta, nombre).unwrap();
        let e = Elemento {
            id,
            tamano: 10,
            anadido: id,
            bajado: true,
            acceso: LIMPIO,
            en_carpeta: true,
            descarga: Some(de.to_owned()),
            ruta,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[]);
        fichas.push(Ficha::nueva(e, l));
    }
    s.biblioteca.poner_fichas(Arc::new(fichas));
    for (id, motor) in [("aa", EngineKind::Rqbit), ("casa:7", EngineKind::Directa)] {
        s.transferencias.push(Transferencia {
            infohash: id.into(),
            nombre: "Varias".into(),
            progreso: 100.0,
            estado: EstadoDescarga::Completada,
            tamano: Some(20),
            motor,
            velocidad: None,
            restante: None,
            ruta: Some(base.join(id)),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        });
        let limpia = undaload_engines::verificacion::Resumen {
            analizados: 2,
            motores: vec!["ClamAV".into()],
            ..Default::default()
        };
        s.verificaciones
            .insert(id.into(), crate::state::Verificacion::Hecha(limpia));
    }
    assert_eq!(
        biblioteca(&mut s, None, "")["total"],
        4,
        "se ven en el móvil"
    );
    let ver = |id, segundo| Pide::Visto {
        id,
        segundo,
        dura: 9_000.0,
    };
    pide(&mut s, ver(20, 1_000.0)).unwrap();
    pide(&mut s, ver(21, 2_000.0)).unwrap();
    assert!(s.por_donde_iba.is_empty(), "{:?}", s.por_donde_iba);
    pide(&mut s, ver(30, 3_000.0)).unwrap();
    pide(&mut s, ver(31, 4_000.0)).unwrap();
    assert_eq!(s.por_donde_iba.len(), 2);
    // Donde lo mira el reproductor del Mac.
    let en_el_mac = (
        "casa:7".to_owned(),
        crate::reproduccion::indice_en_su_carpeta(&base.join("casa:7/Tres (1952).mp4")),
    );
    assert_eq!(s.por_donde_iba[&en_el_mac].segundo, 3_000.0);
    for (texto, segundo) in [("tres", 3_000.0), ("cuatro", 4_000.0)] {
        assert_eq!(
            biblioteca(&mut s, None, texto)["fichas"][0]["segundo"],
            segundo
        );
    }
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn desde_el_movil_no_se_abre_nada_del_disco_ni_lo_que_no_es_un_enlace() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    for malo in [
        "/etc/passwd",
        "/Users/ana/x.torrent",
        "file:///etc/passwd",
        "hola",
        "",
        "javascript:alert(1)",
    ] {
        let texto = malo.to_owned();
        assert!(pide(&mut s, Pide::Enlace { texto }).is_err(), "{malo}");
    }
    assert!(s.altas.is_empty());
    for id in ["no", "../x"] {
        let id = id.to_owned();
        assert!(pide(&mut s, Pide::Pausar { id: id.clone() }).is_err());
        assert!(pide(&mut s, Pide::Bajar { id }).is_err());
    }
}

/// En privado, un torrent del móvil espera en el Mac, en el cuadro que dice que no va por Tor. Lo de una web va por él.
#[test]
fn en_privado_un_enlace_del_movil_se_decide_en_el_mac() {
    const URL: &str = "https://v.example/watch?v=faro";
    const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Una";
    for (privada, texto, espera) in [
        (true, IMAN, true),
        (true, URL, false),
        (false, IMAN, false),
        (false, URL, false),
    ] {
        let mut s = State::default();
        s.preferencias.privada = privada;
        let texto = texto.to_owned();
        let dicho = pide(&mut s, Pide::Enlace { texto }).expect("se entiende");
        let dicho = dicho["dicho"].as_str().expect("lo dice");
        assert_eq!(dicho.contains("Te espera en el Mac"), espera, "{dicho}");
        assert_eq!(s.altas.is_empty(), espera, "{dicho}");
        assert_eq!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })), espera);
    }
}

/// Recién pedida todavía no es una descarga; y si no se ha podido, se dice donde se ha pedido.
#[test]
fn lo_que_se_acaba_de_pedir_desde_el_movil_ya_se_ve_en_el() {
    let mut s = State::default();
    let alta = |titulo: &str, fallo: Option<&str>| crate::state::Alta {
        titulo: titulo.to_owned(),
        con_su_nombre: true,
        fallo: fallo.map(str::to_owned),
        ..Default::default()
    };
    s.altas.insert("a".into(), alta("Sintel", None));
    s.altas
        .insert("b".into(), alta("Metropolis", Some("No lo comparte nadie")));
    let vista = super::movil::como_va_todo(&s);
    let dicho: Vec<_> = vista
        .descargas
        .iter()
        .map(|d| (d.titulo.as_str(), d.detalle.as_str(), d.tono))
        .collect();
    assert_eq!(
        dicho,
        [
            ("Sintel", "Buscando quién lo comparte", None),
            ("Metropolis", "No lo comparte nadie", Some("mal")),
        ]
    );
}

#[test]
fn cerrar_una_pregunta_sin_contestar_es_que_no() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-piden");
    super::latir(&mut s, 0.0, true, &mut rune::Tx::default());
    let foto = s.casa.gente.clone();
    // Con otra cosa delante no salta: espera en su sección.
    s.dialogo = Some(Dialogo::AcercaDe);
    recibir(&mut s, Suceso::Gente(Box::new(foto.clone())));
    super::latir(&mut s, 0.0, true, &mut rune::Tx::default());
    assert!(matches!(s.dialogo, Some(Dialogo::AcercaDe)));
    s.dialogo = None;
    recibir(&mut s, Suceso::Gente(Box::new(foto.clone())));
    assert!(matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Piden(7)))));
    // El enlace de quien manda algo dice que se acepte aquí: no lo tapa.
    escena(&mut s, "casa-recibir-de-un-navegador");
    recibir(&mut s, Suceso::Gente(Box::new(foto)));
    assert!(matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Piden(7)))));
    // Si quien pide se cansa, el cuadro se va con él.
    recibir(&mut s, Suceso::Gente(Box::default()));
    assert!(s.dialogo.is_none());
}

#[test]
fn el_codigo_se_queda_hasta_que_alguien_entra_con_el() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-emparejar-movil");
    let Some(Dialogo::Casa(Cuadro::Movil(enlace))) = s.dialogo.clone() else {
        panic!("no hay código");
    };
    let mut web = s.casa.web.clone();
    // La foto de antes de pedirlo no lo quita.
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    assert!(s.dialogo.is_some());
    web.codigo = Some(enlace);
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    assert!(s.dialogo.is_some());
    web.codigo = None;
    recibir(&mut s, Suceso::Web(Box::new(web)));
    assert!(s.dialogo.is_none());
}

fn donde(ip: [u8; 4], nombre: &str, red: Option<&str>) -> Donde {
    Donde {
        ip: ip.into(),
        puerto: 53_380,
        nombre: nombre.to_owned(),
        red: red.map(str::to_owned),
    }
}

fn enlace_del_cuadro(s: &State) -> String {
    match &s.dialogo {
        Some(Dialogo::Casa(Cuadro::Invitado { enlace, .. } | Cuadro::Movil(enlace))) => {
            enlace.url.clone()
        }
        otro => panic!("no hay enlace: {otro:?}"),
    }
}

/// Con dos redes de verdad se elige; el secreto es el mismo, y si la elegida se va, vuelve a la primera.
#[test]
fn el_enlace_se_puede_ensenar_por_otra_red() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-invitacion-viva");
    let wifi = donde([192, 168, 1, 23], "Wi-Fi", Some("casa"));
    let cable = donde([10, 0, 0, 5], "Ethernet", Some("oficina"));
    s.casa.web.ofrecidas = vec![wifi.clone(), cable.clone()];
    super::ensenar_invitacion(&mut s);
    let antes = enlace_del_cuadro(&s);
    assert!(antes.starts_with("https://192.168.1.23:53380/#"), "{antes}");
    super::elegir_red(&mut s, cable.ip);
    let otra = enlace_del_cuadro(&s);
    assert!(otra.starts_with("https://10.0.0.5:53380/#"), "{otra}");
    let secreto = |u: &str| u.split_once('#').unwrap().1.to_owned();
    assert_eq!(secreto(&antes), secreto(&otra));
    let mut web = s.casa.web.clone();
    web.ofrecidas = vec![wifi];
    recibir(&mut s, Suceso::Web(Box::new(web)));
    assert_eq!(enlace_del_cuadro(&s), antes);
}

/// Se ve cómo comparar la huella donde aún no ha entrado nadie. Después, plegado.
#[test]
fn la_huella_sale_desplegada_la_primera_vez_en_cada_red() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-invitacion-viva");
    s.casa.web.invitados = 0;
    s.casa.web.ofrecidas = vec![donde([192, 168, 1, 23], "Wi-Fi", Some("casa"))];
    super::ensenar_invitacion(&mut s);
    assert!(s.casa.huella_a_la_vista);
    let mut web = s.casa.web.clone();
    web.invitados = 1;
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    assert!(s.casa.huella_a_la_vista, "no se pliega mientras se lee");
    super::ensenar_invitacion(&mut s);
    assert!(!s.casa.huella_a_la_vista);
    // Otra red, y una que no se puede reconocer.
    for otra in [Some("hotel"), None] {
        web.ofrecidas = vec![donde([192, 168, 1, 23], "Wi-Fi", otra)];
        recibir(&mut s, Suceso::Web(Box::new(web.clone())));
        super::ensenar_invitacion(&mut s);
        assert!(s.casa.huella_a_la_vista, "{otra:?}");
    }
    assert_eq!(s.casa.recuerdo.redes, ["casa"]);
}

/// Encendida solo para un invitado, no se apaga dejando a nadie a medias.
#[test]
fn con_el_enlace_caducado_sigue_encendida_hasta_que_terminan() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-invitacion-viva");
    s.casa.solo_invitado = true;
    let mut web = s.casa.web.clone();
    web.direcciones = vec![([192, 168, 1, 23].into(), 53_380)];
    web.invitacion = None;
    web.rezagados = 1;
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    assert!(s.casa.solo_invitado, "uno sigue bajando");
    web.rezagados = 0;
    recibir(&mut s, Suceso::Web(Box::new(web)));
    assert!(!s.casa.solo_invitado);
}

#[test]
fn quien_trae_el_codigo_espera_un_si_viendo_que_aparato_es() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-emparejar-movil");
    let Some(Dialogo::Casa(Cuadro::Movil(enlace))) = s.dialogo.clone() else {
        panic!("no hay código");
    };
    let mut web = s.casa.web.clone();
    web.codigo = Some(enlace);
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    web.codigo = None;
    web.esperando = Some(crate::escenas::casa::un_movil_que_espera());
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    let Some(Dialogo::Casa(Cuadro::Aceptar(e))) = s.dialogo.clone() else {
        panic!("no pregunta: {:?}", s.dialogo);
    };
    assert_eq!(Some(&e), web.esperando.as_ref());
    assert_eq!(s.casa.web.moviles.len(), 2, "aún no está");
    // Cerrarlo sin contestar es que no.
    super::latir(&mut s, 0.0, true, &mut rune::Tx::default());
    s.dialogo = None;
    super::latir(&mut s, 0.0, true, &mut rune::Tx::default());
    assert!(s.casa.web.esperando.is_none());
    // Si se cansa de esperar, el cuadro se va con él.
    recibir(&mut s, Suceso::Web(Box::new(web.clone())));
    assert!(matches!(s.dialogo, Some(Dialogo::Casa(Cuadro::Aceptar(_)))));
    web.esperando = None;
    recibir(&mut s, Suceso::Web(Box::new(web)));
    assert!(s.dialogo.is_none());
}

#[test]
fn se_dice_lo_que_mandan_en_una_frase() {
    let mut s = State::default();
    escena(&mut s, "casa-piden");
    let mut p = s.casa.gente.peticiones[0].clone();
    assert_eq!(que_piden(&p), "38 archivos · 412 MB");
    (p.archivos, p.muestra) = (1, vec!["Viaje/una.jpg".to_owned()]);
    assert_eq!(que_piden(&p), "una.jpg · 412 MB");
}

#[test]
fn los_colores_de_la_pagina_son_los_del_tema() {
    let s = State::default();
    let css = super::movil::colores(&s);
    let papel = s.apariencia.cual().paleta(true);
    assert!(css.contains(&papel.acento.hex()));
    for clave in ["pagina", "texto", "relleno", "agua-4", "borde", "mal"] {
        assert_eq!(css.matches(&format!("--{clave}:")).count(), 2, "{clave}");
    }
}

#[test]
fn lo_recordado_se_lee_aunque_falten_cosas_y_un_archivo_roto_no_enciende_nada() {
    let ruta = std::env::temp_dir().join(format!("undaload-casa-{}.json", std::process::id()));
    let leer = |texto: &str| {
        std::fs::write(&ruta, texto).unwrap();
        super::montaje::leer(&ruta)
    };
    assert!(leer(r#"{"aparatos":true}"#).aparatos);
    for roto in ["", "{", "[]", r#"{"aparatos":"si"}"#] {
        assert_eq!(leer(roto), super::Recuerdo::default(), "{roto}");
    }
    assert_eq!(
        super::montaje::leer(Path::new("/no/existe")),
        super::Recuerdo::default()
    );
    let _ = std::fs::remove_file(ruta);
}

/// El puerto se recuerda, y solo se dice algo cuando cambia: es cuando Sonarr deja de llegar.
#[test]
fn si_cambia_el_puerto_se_dice_y_se_recuerda_el_nuevo() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    s.casa.recuerdo.api_qb_local = true;
    let en = |s: &mut State, puerto: Option<u16>| {
        let mut web = s.casa.web.clone();
        web.direcciones = puerto
            .map(|p| ([127, 0, 0, 1].into(), p))
            .into_iter()
            .collect();
        recibir(s, Suceso::Web(Box::new(web)));
        s.aviso.take().map(|a| a.texto)
    };
    assert_eq!(
        en(&mut s, Some(53_380)),
        None,
        "la primera vez no hay nada que cambiar"
    );
    assert_eq!(en(&mut s, None), None);
    assert_eq!(en(&mut s, Some(53_380)), None, "apagarla no lo olvida");
    let dicho = en(&mut s, Some(53_381)).expect("se dice");
    assert!(
        dicho.contains("53380") && dicho.contains("53381"),
        "{dicho}"
    );
    assert_eq!(s.casa.recuerdo.puerto, Some(53_381));
    assert_eq!(en(&mut s, Some(53_381)), None, "una vez");
}

fn emparejando(paso: Option<undaload_casa::vecindad::Paso>) -> undaload_casa::vecindad::Foto {
    use undaload_casa::vecindad::{Estado, Foto, Pareja};
    let con = el_mini();
    Foto {
        estado: Estado::Encendida(Vec::new()),
        aparatos: vec![con.clone()],
        pareja: paso.map(|paso| Pareja { con, paso }),
        ..Foto::default()
    }
}

fn el_mini() -> undaload_casa::vecindad::Aparato {
    undaload_casa::vecindad::Aparato {
        huella: undaload_casa::Huella::leer(&"4C".repeat(32)).unwrap(),
        nombre: "Mac mini".into(),
        modelo: String::new(),
        clase: undaload_casa::vecindad::Clase::Ordenador,
        undaload: true,
        de_confianza: false,
        presente: true,
        cifrado: true,
    }
}

fn aislada() -> State {
    State {
        entorno: Entorno::aislado(),
        ..State::default()
    }
}

fn el_cuadro(s: &mut State) -> &mut super::Emparejar {
    match &mut s.dialogo {
        Some(Dialogo::Casa(Cuadro::Numero(e))) => e,
        otro => panic!("{otro:?}"),
    }
}

/// Quien escribe ve en el mismo cuadro en qué ha quedado. Si el otro lo deja, el cuadro se va y se dice.
#[test]
fn a_quien_escribe_el_numero_se_le_dice_en_que_ha_quedado() {
    use undaload_casa::vecindad::{Acabada, Como, Paso};
    for como in [Como::Hecha, Como::Agotada, Como::Caducada, Como::Dejada] {
        let mut s = aislada();
        let quedan = 3;
        recibir(
            &mut s,
            Suceso::Gente(Box::new(emparejando(Some(Paso::Escribe { quedan })))),
        );
        assert!(el_cuadro(&mut s).escribe);
        let mut acaba = emparejando(None);
        acaba.acabada = Some(Acabada {
            cual: 1,
            con: el_mini(),
            como,
        });
        recibir(&mut s, Suceso::Gente(Box::new(acaba)));
        if como == Como::Dejada {
            assert!(s.dialogo.is_none());
            assert!(s.aviso.is_some_and(|a| a.texto.contains("Mac mini")));
        } else {
            assert_eq!(el_cuadro(&mut s).fin, Some(como));
            assert!(s.aviso.is_none(), "ya está en el cuadro");
        }
    }
}

/// Quien lo enseña lo sabe por su lado, que llega después de que se quite la pareja.
#[test]
fn quien_ensena_el_numero_ve_como_acaba_y_puede_sacar_otro() {
    use undaload_casa::Fallo;
    use undaload_casa::vecindad::{Como, Numero, Paso};
    let numero = Numero::de_muestra([0, 1, 2, 3, 4, 5]);
    for (fin, queda) in [
        (Ok(()), Some(Como::Hecha)),
        (Err(Fallo::Agotado), Some(Como::Agotada)),
        (Err(Fallo::Caducado), Some(Como::Caducada)),
        (Err(Fallo::Parado), None),
        (Err(Fallo::Rechazado), None),
    ] {
        let mut s = aislada();
        let paso = Paso::Ensena {
            numero: numero.clone(),
            quedan: 3,
        };
        recibir(&mut s, Suceso::Gente(Box::new(emparejando(Some(paso)))));
        recibir(
            &mut s,
            Suceso::Gente(Box::new(emparejando(Some(Paso::Confirma)))),
        );
        assert_eq!(s.foco, Some("confirmar-pareja"));
        recibir(&mut s, Suceso::Gente(Box::new(emparejando(None))));
        assert_eq!(el_cuadro(&mut s).fin, None, "espera a saberlo");
        let se_dice = fin == Err(Fallo::Rechazado);
        recibir(&mut s, Suceso::Emparejado(el_mini(), fin));
        match queda {
            Some(como) => assert_eq!(el_cuadro(&mut s).fin, Some(como)),
            None => assert!(s.dialogo.is_none()),
        }
        assert_eq!(s.aviso.is_some(), se_dice);
    }
    // Con uno de antes no llega a haber número: se dice y ya está.
    let mut s = aislada();
    let anterior = Fallo::Otro("lleva una versión anterior de Undaload".into());
    recibir(&mut s, Suceso::Emparejado(el_mini(), Err(anterior)));
    assert!(s.dialogo.is_none() && s.aviso.is_some_and(|a| a.texto.contains("anterior")));
}

#[test]
fn el_numero_se_escribe_o_se_pega_como_sea() {
    use undaload_casa::vecindad::Paso;
    for (dice, queda) in [
        ("482913", "482 913"),
        ("482-913", "482 913"),
        (" 482 913\n", "482 913"),
        ("Número: 4 8 2 9 1 3.", "482 913"),
        ("４８２９１３", "482 913"),
        ("482", "482"),
        ("4829", "482 9"),
        ("abc", ""),
        ("482 913 7", "482 9137"),
    ] {
        let mut s = aislada();
        let paso = Paso::Escribe { quedan: 3 };
        recibir(&mut s, Suceso::Gente(Box::new(emparejando(Some(paso)))));
        el_cuadro(&mut s).texto = rune::TextEdit::new(dice);
        super::al_escribir_numero(&mut s);
        assert_eq!(el_cuadro(&mut s).texto.text, queda, "{dice}");
    }
}

/// Si no era, el campo queda listo para escribirlo otra vez.
#[test]
fn si_no_era_se_escribe_de_nuevo_desde_el_principio() {
    use undaload_casa::vecindad::Paso;
    let mut s = aislada();
    for paso in [Paso::Escribe { quedan: 3 }, Paso::Comprueba] {
        recibir(&mut s, Suceso::Gente(Box::new(emparejando(Some(paso)))));
        el_cuadro(&mut s).texto = rune::TextEdit::new("482 913");
    }
    s.foco = None;
    let paso = Paso::Escribe { quedan: 2 };
    recibir(&mut s, Suceso::Gente(Box::new(emparejando(Some(paso)))));
    assert_eq!(el_cuadro(&mut s).texto.text, "");
    assert_eq!(s.foco, Some(super::NUMERO));
}

/// El nombre lo pone el otro: con un número dentro podría hacer que se escribiera ese.
#[test]
fn un_nombre_que_lleva_un_numero_no_se_ensena_donde_se_escribe() {
    use undaload_casa::vecindad::{Pareja, Paso};
    let llama = |nombre: &str| {
        let con = undaload_casa::vecindad::Aparato {
            nombre: nombre.into(),
            ..el_mini()
        };
        let paso = Paso::Escribe { quedan: 3 };
        super::Emparejar::nuevo(&Pareja { con, paso }).el_otro()
    };
    for bien in [
        "Mac mini",
        "MacBook Pro 14 de 2024",
        "iMac 27",
        "Mac de Luis 2",
    ] {
        assert_eq!(llama(bien), bien);
    }
    for malo in [
        "Escribe 482 913",
        "Luis 482-913",
        "4.8.2.9.1.3",
        "４８２９１３",
    ] {
        assert_eq!(llama(malo), "el otro Mac");
    }
}

/// Por qué no se puede con uno anterior, y una sola vez.
#[test]
fn si_llama_uno_anterior_se_dice_que_se_actualice() {
    let mut s = aislada();
    let viejo = undaload_casa::vecindad::Foto {
        anterior: Some((1, "Mac viejo".into())),
        ..emparejando(None)
    };
    recibir(&mut s, Suceso::Gente(Box::new(viejo.clone())));
    let dicho = s.aviso.take().expect("se dice").texto;
    assert!(
        dicho.contains("Mac viejo") && dicho.contains("actualízala"),
        "{dicho}"
    );
    recibir(&mut s, Suceso::Gente(Box::new(viejo)));
    assert!(s.aviso.is_none(), "una vez");
}

/// Lejos se manda una sola cosa: un archivo, una vez; una carpeta, con sus invitaciones. Varias a la vez, no.
#[test]
fn lejos_va_un_archivo_o_una_carpeta() {
    let (mut s, base) = con_biblioteca();
    let archivo = base.join("Drácula.epub");
    for (rutas, va) in [
        (vec![archivo.clone()], Some(Lejos::Archivo)),
        (vec![base.clone()], Some(Lejos::Carpeta)),
        (vec![archivo.clone(), base.clone()], None),
        (vec![base.join("no está")], None),
    ] {
        super::proponer_enviar(&mut s, rutas.clone(), None, None);
        let Some(Dialogo::Casa(Cuadro::Enviar { lejos, .. })) = &s.dialogo else {
            panic!("no pregunta a quién");
        };
        assert_eq!(*lejos, va, "{rutas:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Desde el móvil se abre en el Mac un vídeo de los que él ve. De los demás, ni sabiendo su número.
#[test]
fn un_movil_abre_en_el_mac_solo_lo_que_se_le_ensena() {
    let (mut s, base) = con_biblioteca();
    for (id, puede) in [
        (1, true),
        (2, false),
        (3, false),
        (4, false),
        (5, false),
        (6, false),
        (7, false),
        (99, false),
    ] {
        let (contesta, mut dicho) = oneshot::channel();
        atender(&mut s, Pregunta::Hacer(Pide::Abrir { id }, contesta));
        super::movil::latir(&mut s, 0.0, &mut rune::Tx::default());
        let dicho = dicho.try_recv().expect("contesta");
        assert_eq!(dicho.is_ok(), puede, "{id}: {dicho:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// El código de un móvil lleva al nombre del Mac, que no cambia con la dirección. El de un invitado y el catálogo de un lector,
/// a la dirección: la abre cualquiera.
#[test]
fn un_movil_se_empareja_por_el_nombre_y_se_puede_elegir_la_direccion() {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    escena(&mut s, "casa-emparejar-por-nombre");
    let lleva = |s: &State| match &s.dialogo {
        Some(Dialogo::Casa(Cuadro::Movil(e))) => e.clone(),
        otro => panic!("{otro:?}"),
    };
    let antes = lleva(&s);
    assert!(antes.url.starts_with("https://mac-de-ana.local:53380/#"));
    let en_la_red = "https://192.168.1.40:53380";
    assert_eq!(s.casa.por_su_red(&antes).direccion, en_la_red, "un lector");
    super::elegir_red(&mut s, [192, 168, 1, 40].into());
    assert_eq!(lleva(&s).direccion, en_la_red);
    assert!(lleva(&s).es_el_mismo(&antes));
    super::elegir_nombre(&mut s);
    assert_eq!(lleva(&s), antes);
    // Al cambiar de dirección, el nombre sigue valiendo.
    let mut web = s.casa.web.clone();
    web.ofrecidas = vec![donde([10, 0, 0, 9], "Wi-Fi", Some("casa"))];
    recibir(&mut s, Suceso::Web(Box::new(web)));
    assert_eq!(lleva(&s), antes);
}

/// Otro aparato no puede señalar un archivo de este Mac como si fuera un enlace: aceptándolo se abriría el de la persona.
#[test]
fn un_mensaje_de_otro_aparato_no_abre_un_archivo_del_mac() {
    let base = std::env::temp_dir().join(format!("undaload-mensaje-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let suyo = base.join("mío.torrent");
    std::fs::write(&suyo, crate::escenas::torrent_de_muestra("Serie.S01")).unwrap();
    let suyo = suyo.to_string_lossy().into_owned();
    let abre = |texto: &str| {
        let mut s = State {
            entorno: Entorno::aislado(),
            ..State::default()
        };
        escena(&mut s, "casa-mandan-un-enlace");
        s.casa.gente.peticiones[0].texto = Some(texto.to_owned());
        super::responder(&mut s, 7, undaload_casa::vecindad::Respuesta::Si);
        matches!(s.dialogo, Some(Dialogo::Anadir { .. }))
    };
    assert!(!abre(&suyo));
    assert!(!abre(&format!("  {suyo}\n")));
    assert!(abre("https://archive.org/details/metropolis-1927"));
    let _ = std::fs::remove_dir_all(base);
}
