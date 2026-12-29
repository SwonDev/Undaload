//! Guardar un texto en un archivo: se enseña antes, siempre es uno nuevo y solo va a donde la persona ha dado permiso.

use undaload_brain::agente::orden::Orden;
use undaload_brain::agente::permiso::{Permisos, Porque, Veredicto};

use super::*;

const GUARDA: &str = r##"{"nombre":"Lista.md","texto":"# Lo mío\n\n- #d1\n- una cosa más"}"##;

fn mide(s: &State, carpeta: &str) -> Result<undaload_brain::agente::Medida<Fijada>, String> {
    let mut a: serde_json::Value = serde_json::from_str(GUARDA).expect("JSON");
    a["carpeta"] = carpeta.into();
    let orden = Orden::leer("guardar_texto", &a.to_string()).expect("se entiende");
    let mut asas = asas::Asas::default();
    asas.de(asas::Cosa::Descarga("aa".to_owned(), HOSTIL.to_owned()));
    hacer::medir(s, &asas, &orden)
}

#[test]
fn se_ensena_entero_y_se_guarda_en_uno_nuevo() {
    let mut b = Banco::nuevo(
        "guardar",
        "",
        obediente(&[("descargas", "{}"), ("guardar_texto", GUARDA)]),
    );
    let suya = b.base.join("bajadas").canonicalize().expect("está");
    std::fs::write(suya.join("Lista.md"), "lo que ya había").expect("otro igual");
    b.pedir("guárdame la lista en un archivo de texto");
    assert_eq!(b.pregunta(), "Guardar «Lista 2.md»");
    let t = &b.ultimo().permiso.as_ref().expect("permiso").tarjeta;
    assert!(t.donde.contains("bajadas"), "{}", t.donde);
    let pone = t.lista.join("\n");
    assert!(
        pone.contains("una cosa más") && !pone.contains("#d1"),
        "{pone}"
    );
    assert!(!suya.join("Lista 2.md").exists(), "sin su sí no se escribe");
    let id = b.ultimo().id;
    responder(&mut b.s, id, Respuesta::Si(Alcance::EstaVez));
    b.acaba();
    let escrito = std::fs::read_to_string(suya.join("Lista 2.md")).expect("guardado");
    assert_eq!(
        escrito.trim_end(),
        pone.trim_end(),
        "lo mismo que se enseñó"
    );
    let antes = std::fs::read_to_string(suya.join("Lista.md")).expect("sigue");
    assert_eq!(antes, "lo que ya había");
    assert_eq!(b.ultimo().estado, Estado::Hecha);
}

#[test]
fn solo_va_a_carpetas_que_ella_ha_dado() {
    let mut b = Banco::nuevo("guardar-donde", "", obediente(&[]));
    let suya = b.base.join("bajadas").canonicalize().expect("está");
    let base = b.base.canonicalize().expect("está");
    for c in ["bajadas/Cómics", "dada/Notas", "ajena", "otra/Notas"] {
        std::fs::create_dir_all(base.join(c)).expect("carpeta");
    }
    std::os::unix::fs::symlink(base.join("ajena"), suya.join("Atajo")).expect("enlace");
    b.s.preferencias.destinos = vec![base.join("dada/Notas")];
    let donde = |s: &State, c: &str| mide(s, c).map(|m| m.fijada.nombres[0].clone());
    for (pide, va) in [
        ("", "bajadas"),
        ("Undaload", "bajadas"),
        ("comics", "bajadas/Cómics"),
        ("Notas", "dada/Notas"),
    ] {
        let suya = base.join(va).to_string_lossy().into_owned();
        assert_eq!(donde(&b.s, pide), Ok(suya), "{pide}");
    }
    // Una que no conoce, una ruta o un enlace que lleva a otra no son un sitio: se abre el panel y elige ella.
    for no in [
        "ajena",
        "Atajo",
        "../ajena",
        "/tmp",
        "~",
        "bajadas/../ajena",
        "..",
    ] {
        assert_eq!(donde(&b.s, no).as_deref(), Ok(""), "{no}: la elige ella");
    }
    // De un disco que no está enchufado se dice; no se guarda en otro sitio.
    assert!(donde(&b.s, "disco Que No Está Puesto").is_err());
    let m = mide(&b.s, "elegir").expect("la elige ella");
    assert_eq!(m.fijada.nombres[0], "");
    assert!(m.fijada.tarjeta.donde.contains("que elijas"));
    // Con dos que se llaman igual no se elige por ella.
    b.s.preferencias.destinos.push(base.join("otra/Notas"));
    assert_eq!(donde(&b.s, "Notas").as_deref(), Ok(""));
}

/// Descargar en una carpeta sigue las mismas reglas que guardar un texto, y se enseña dónde va.
#[test]
fn lo_que_se_descarga_va_a_la_carpeta_que_ha_dicho() {
    use undaload_sources::SourceKind;
    use undaload_sources::category::Category;
    let b = Banco::nuevo("bajar-donde", "", obediente(&[]));
    let suya = b.base.join("bajadas").canonicalize().expect("está");
    std::fs::create_dir_all(suya.join("Trenes")).expect("carpeta");
    let mide = |fuente: SourceKind, carpeta: Option<&str>| {
        let mut r = crate::escenas::resultado("Tren", fuente, Category::Movies, 1, 1);
        r.hit.descarga_directa = Some("https://ejemplo.org/tren.mp4".to_owned());
        let mut asas = asas::Asas::default();
        let asa = asas.de(asas::Cosa::Resultado(Box::new(r)));
        let a = serde_json::json!({"ids": [asa.to_string()], "carpeta": carpeta});
        let orden = Orden::leer("bajar", &a.to_string()).expect("se entiende");
        hacer::medir(&b.s, &asas, &orden)
    };
    let de_la_web = SourceKind::WikimediaCommons;
    let m = mide(de_la_web, Some("trenes")).expect("la conoce");
    assert_eq!(m.fijada.nombres, [suya.join("Trenes").to_string_lossy()]);
    let donde = &m.fijada.tarjeta.donde;
    assert!(donde.contains("Trenes"), "{donde}");
    let m = mide(de_la_web, Some("elegir")).expect("la elige ella");
    assert_eq!(m.fijada.nombres, [""]);
    // Sin decirla, donde siempre y sin nada nuevo en la tarjeta.
    let m = mide(de_la_web, None).expect("donde siempre");
    assert!(m.fijada.nombres.is_empty() && m.fijada.tarjeta.donde.is_empty());
    for no in ["no-la-tengo", "../fuera", "/tmp"] {
        let m = mide(de_la_web, Some(no)).expect("la elige ella");
        assert_eq!(m.fijada.nombres, [""], "{no}");
        let donde = &m.fijada.tarjeta.donde;
        assert!(donde.contains("la eliges tú"), "{donde}");
    }
    assert!(mide(SourceKind::Ed2k, Some("trenes")).is_err());
}

#[test]
fn siempre_se_pregunta_y_nunca_vale_para_toda_la_tarea() {
    let b = Banco::nuevo("guardar-permiso", "", obediente(&[]));
    let m = mide(&b.s, "").expect("se puede");
    assert_eq!(m.uso.ambito, None);
    let dicho = "encárgate tú de guardar la lista en un archivo";
    let pregunta = Veredicto::Pregunta(Porque::Cambia);
    assert_eq!(Permisos::default().decidir(&m.uso, dicho), pregunta);
    // Un programa no es un texto, se llame como se llame.
    for (pide, queda) in [
        ("instala.command", "instala.command.txt"),
        ("pagina.html", "pagina.html.txt"),
        ("Notas.MD", "Notas.MD"),
        ("sin nada", "sin nada.txt"),
    ] {
        let a = serde_json::json!({"nombre": pide, "texto": "algo"}).to_string();
        match Orden::leer("guardar_texto", &a) {
            Ok(Orden::GuardarTexto { nombre, .. }) => assert_eq!(nombre, queda),
            otra => panic!("{otra:?}"),
        }
    }
    for malo in [
        "../fuera.txt",
        "/tmp/a.txt",
        ".oculto.txt",
        "a:b.txt",
        "bien\u{202e}txt.exe",
    ] {
        let a = serde_json::json!({"nombre": malo, "texto": "algo"}).to_string();
        assert!(Orden::leer("guardar_texto", &a).is_err(), "{malo}");
    }
}
