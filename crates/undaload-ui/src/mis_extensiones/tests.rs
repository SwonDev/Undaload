use serde_json::json;
use undaload_engines::Transferencia;

use super::*;
use crate::runtime::Entorno;

const MIRA: &str = "nombre: Compartido\nclase: medidor\nlee: compartido\nhace: nada\nred: nada\npara: 1\n---\nfunction haz(e) { return { piezas: [{ tipo: \"cifra\", titulo: \"Hoy\", valor: 1 }] }; }\n";
const PARA: &str = "nombre: Para todo\nclase: regla\nlee: descargas\nhace: pausar, avisar\nred: nada\npara: 1\n---\nfunction haz(e) { return { ordenes: [] }; }\n";

/// Una carpeta que se va con la prueba.
struct Casa(PathBuf);

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Espera a que esté en el disco lo que se ha mandado: se escribe por detrás.
fn al_disco(s: &State) {
    s.entorno.fin_de_la_fila().recv().expect("la fila sigue");
}

fn estado() -> (Casa, State) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static OTRA: AtomicU32 = AtomicU32::new(0);
    let otra = OTRA.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("undaload-ext-{}-{otra}", std::process::id()));
    std::fs::create_dir_all(&base).expect("carpeta");
    let d = Casa(base.canonicalize().expect("ruta"));
    let datos = d.0.join("Library/Application Support/Undaload");
    std::fs::create_dir_all(&datos).unwrap();
    let s = State {
        entorno: Entorno::en(&datos, &d.0.join("Downloads"))
            .expect("entorno")
            .con_llavero_en_memoria(),
        ..State::default()
    };
    (d, s)
}

fn leida(archivo: &str) -> Extension {
    Extension::leer(archivo).expect("vale")
}

/// Como si la persona la hubiera leído y dicho que sí.
fn puesta(s: &mut State, archivo: &str) -> String {
    let (id, _) = dejar(s, None, Arc::new(leida(archivo))).expect("se pone");
    id
}

fn otra_vez(s: &State) -> MisExtensiones {
    al_disco(s);
    MisExtensiones::leer(&s.entorno.donde_vive().unwrap().0)
}

#[test]
fn se_guarda_y_al_abrir_sigue_encendida_con_lo_que_recordaba() {
    let (_d, mut s) = estado();
    let id = puesta(&mut s, MIRA);
    let salida = Salida {
        recuerda: json!({"mejor": 12}).as_object().cloned(),
        ..Salida::default()
    };
    recibir(&mut s, Noticia::Dice(id.clone(), String::new(), Ok(salida)));
    let p = otra_vez(&s);
    let p = p.una(&id).expect("está");
    assert!(p.encendida && p.motivo.is_none());
    assert_eq!(p.recuerda.get("mejor"), Some(&json!(12)));
}

#[test]
fn si_alguien_cambia_el_archivo_no_corre_hasta_que_se_lea_otra_vez() {
    let (_d, mut s) = estado();
    let id = puesta(&mut s, MIRA);
    let ruta = carpeta(&s).unwrap().join(format!("{id}.{EXTENSION}"));
    let otro = MIRA.replace("valor: 1", "valor: 2");
    al_disco(&s);
    std::fs::write(&ruta, otro).unwrap();
    s.mis_extensiones = otra_vez(&s);
    let p = s.mis_extensiones.una(&id).expect("está");
    assert!(!p.encendida && p.motivo.is_some());
    // Encenderla no la enciende: enseña el cuadro.
    alternar(&mut s, &id);
    assert!(!s.mis_extensiones.una(&id).unwrap().encendida);
    assert!(matches!(&s.dialogo, Some(Dialogo::Extension(c)) if c.cambia.as_ref() == Some(&id)));
}

#[test]
fn nada_se_pone_sin_haberlo_probado_ni_con_el_codigo_tocado() {
    let (_d, mut s) = estado();
    proponer(&mut s, leida(MIRA), None);
    poner(&mut s);
    assert!(s.mis_extensiones.todas.is_empty(), "aún se prueba");
    let Some(Dialogo::Extension(c)) = &mut s.dialogo else {
        panic!("sin cuadro")
    };
    let numero = c.numero;
    c.paso = Paso::Lista(Vec::new());
    c.texto = TextEdit::new(PARA.replace("lee: descargas", "lee: descargas, disco"));
    poner(&mut s);
    assert!(
        s.mis_extensiones.todas.is_empty(),
        "lo escrito no es lo probado"
    );
    let Some(Dialogo::Extension(c)) = &mut s.dialogo else {
        panic!("sin cuadro")
    };
    c.texto = TextEdit::new(MIRA);
    poner(&mut s);
    assert_eq!(s.mis_extensiones.todas.len(), 1);
    assert!(s.dialogo.is_none());
    // Una prueba que llega tarde no abre ni cambia nada.
    recibir(&mut s, Noticia::Ensayada(numero, Err("tarde".into())));
    assert!(s.dialogo.is_none());
}

#[test]
fn deshacer_quita_la_nueva_y_devuelve_la_quitada() {
    let (_d, mut s) = estado();
    proponer(&mut s, leida(MIRA), None);
    if let Some(Dialogo::Extension(c)) = &mut s.dialogo {
        c.paso = Paso::Lista(Vec::new());
    }
    poner(&mut s);
    let id = s.mis_extensiones.todas[0].id.clone();
    volver(&mut s);
    assert!(s.mis_extensiones.todas.is_empty() && otra_vez(&s).todas.is_empty());
    let id_2 = puesta(&mut s, MIRA);
    assert_eq!(id, id_2);
    quitar(&mut s, &id);
    assert!(otra_vez(&s).todas.is_empty());
    volver(&mut s);
    assert!(otra_vez(&s).una(&id).is_some_and(|p| p.encendida));
}

#[test]
fn a_los_tres_fallos_suyos_se_apaga_y_lo_dice_una_vez() {
    let (_d, mut s) = estado();
    let id = puesta(&mut s, MIRA);
    let falla = |suya| Noticia::Dice("compartido".into(), String::new(), Err(("x".into(), suya)));
    // Que no arranque el programa no es culpa de ella.
    (0..9).for_each(|_| recibir(&mut s, falla(false)));
    (0..2).for_each(|_| recibir(&mut s, falla(true)));
    assert!(s.mis_extensiones.una(&id).unwrap().encendida);
    recibir(&mut s, falla(true));
    assert!(!s.mis_extensiones.una(&id).unwrap().encendida);
    assert_eq!(
        s.aviso.as_ref().and_then(|a| a.lleva),
        Some(Lleva::VerLaExtension)
    );
    s.aviso = None;
    recibir(&mut s, falla(true));
    assert!(s.aviso.is_none());
}

fn bajando(id: &str, nombre: &str) -> Transferencia {
    crate::escenas::bajada(id, nombre, 40.0)
}

#[test]
fn lo_privado_y_lo_de_adultos_no_les_llega() {
    let (_d, mut s) = estado();
    s.transferencias = vec![
        bajando("a", "Sintel"),
        bajando("b", "Faro"),
        bajando("c", "Algo XXX 1080p"),
    ];
    crate::fuera::marcar_privada(&mut s, "b");
    let ficha = leida(PARA).ficha;
    let ven = |s: &State| -> Vec<String> {
        let e = datos::entrada(s, &ficha);
        e.descargas.unwrap().into_iter().map(|d| d.id).collect()
    };
    assert_eq!(ven(&s), ["a"]);
    assert!(datos::de_la_fila(&s, "b").is_none() && datos::de_la_fila(&s, "c").is_none());
    let e = datos::entrada(&s, &ficha);
    assert!(e.biblioteca.is_none() && e.disco.is_none() && e.compartido.is_none());
}

#[test]
fn con_la_busqueda_privada_puesta_no_corre_ninguna() {
    let (_d, mut s) = estado();
    let id = puesta(&mut s, PARA);
    s.transferencias = vec![bajando("a", "Sintel")];
    s.preferencias.privada = true;
    assert!(paradas(&s));
    let salida = Salida {
        ordenes: vec![Orden::Avisar("hola".into())],
        ..Salida::default()
    };
    recibir(&mut s, Noticia::Dice(id, String::new(), Ok(salida)));
    assert!(s.aviso.is_none(), "lo que llega tarde tampoco se hace");
}

#[test]
fn pasarse_de_ordenes_la_apaga_sin_hacer_ninguna() {
    let (_d, mut s) = estado();
    let id = puesta(&mut s, PARA);
    let muchas = |n: usize| (0..n).map(|i| Orden::Avisar(i.to_string())).collect();
    hacer(&mut s, &id, muchas(200));
    hacer(&mut s, &id, muchas(200));
    hacer(&mut s, &id, muchas(200));
    assert!(s.mis_extensiones.una(&id).unwrap().encendida);
    hacer(&mut s, &id, muchas(1));
    assert!(!s.mis_extensiones.una(&id).unwrap().encendida);
}

#[test]
fn lo_que_llega_de_fuera_se_lee_y_no_se_pone_solo() {
    let (d, mut s) = estado();
    let buena = d.0.join("llega.EXTENSION");
    std::fs::write(&buena, PARA).unwrap();
    let otro = d.0.join("algo.torrent");
    assert_eq!(atender(&mut s, &[buena.clone(), otro.clone()]), [otro]);
    assert!(matches!(s.dialogo, Some(Dialogo::Extension(_))));
    assert!(s.mis_extensiones.todas.is_empty());
    s.dialogo = None;
    // Un enlace a otro archivo no se sigue, y una que pide leer y salir no se abre.
    let enlace = d.0.join("enlace.extension");
    std::os::unix::fs::symlink(&buena, &enlace).unwrap();
    atender(&mut s, &[enlace]);
    std::fs::write(&buena, PARA.replace("red: nada", "red: malo.example")).unwrap();
    atender(&mut s, &[buena]);
    assert!(s.dialogo.is_none() && s.aviso.is_some());
}

#[test]
fn a_otro_mac_llegan_apagadas_y_una_sola_vez() {
    let (_a, mut de) = estado();
    puesta(&mut de, MIRA);
    puesta(&mut de, PARA);
    let mut lleva = para_llevar(&de);
    lleva.push("rota".to_owned());
    let (_b, mut a) = estado();
    puesta(&mut a, MIRA);
    for _ in 0..2 {
        traer(&mut a, &lleva);
    }
    let todas = otra_vez(&a).todas;
    let como: Vec<_> = todas.iter().map(|p| (p.nombre(), p.encendida)).collect();
    assert_eq!(como, [("Compartido", true), ("Para todo", false)]);
    assert!(todas[1].motivo.is_some(), "se lee antes de encenderla");
}

/// Con el programa de verdad, encerrado: `UNDALOAD_EXTENSION` dice dónde está.
#[test]
#[ignore = "necesita undaload-extension compilado"]
fn de_verdad_se_prueba_se_pregunta_y_contesta() {
    let (_d, mut s) = estado();
    runtime::conectar(&mut s, Arc::new(|| ()));
    let muestras = obrero::ensayar(&leida(MIRA)).expect("va");
    assert_eq!(muestras[0].salida.piezas.len(), 1);
    let malo = MIRA.replace("return {", "return x + {");
    assert!(obrero::ensayar(&leida(&malo)).is_err());
    let id = puesta(&mut s, MIRA);
    s.pantalla = Pantalla::Descargas;
    lo_que_se_ve(&mut s);
    let hasta = Instant::now() + Duration::from_secs(20);
    while s.mis_extensiones.una(&id).unwrap().piezas.is_empty() {
        assert!(Instant::now() < hasta, "no contesta");
        std::thread::sleep(Duration::from_millis(20));
        while let Some(e) = s.entorno.siguiente_evento() {
            runtime::aplicar(&mut s, e);
        }
    }
}
