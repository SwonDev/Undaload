//! Lo que se sabe de cada compra, qué se guardaría y qué pasa al llegar, sin red ni Llavero.

use std::path::Path;

use undaload_sources::compras::{Tipo, Version};
use undaload_sources::cuentas::Clave;

use super::guardar::{Estado, cuenta, estado, nuevas};
use super::*;
use crate::state::Verificacion;

const SECRETA: &str = "itch-muysecreta";

pub(crate) fn compra(juego: u64, titulo: &str, para: &[Para]) -> Compra {
    Compra {
        llave: juego + 1_000,
        juego,
        titulo: titulo.to_owned(),
        autor: "Ola".to_owned(),
        web: format!("https://ola.itch.io/{juego}"),
        caratula: None,
        es_juego: true,
        para: para.to_vec(),
        cuando: Some(1_700_000_000),
    }
}

pub(crate) fn archivo(id: u64, nombre: &str, para: &[Para], version: u64) -> Archivo {
    Archivo {
        id,
        nombre: nombre.to_owned(),
        titulo: None,
        tamano: Some(4),
        para: para.to_vec(),
        tipo: Tipo::Principal,
        demo: false,
        fuera: false,
        version: Version::Numerada {
            id: version,
            numero: version,
            dicha: None,
        },
    }
}

pub(crate) fn copia(juego: u64, a: Archivo, ruta: &Path) -> Copia {
    Copia {
        juego,
        archivo: a,
        ruta: ruta.to_owned(),
        descarga: "directa:una".to_owned(),
        tamano: 4,
        sha256: undaload_engines::hash::sha256_bytes(b"hola"),
        cuando: 1_700_000_000,
        salud: Salud::Bien,
    }
}

/// Con la sesión abierta y dos juegos: uno de Mac y Windows, y otro del que nadie dice nada.
pub(crate) fn con_dos() -> State {
    let mut s = State::default();
    s.compras.cliente = Some("de-prueba");
    s.preferencias
        .cuentas
        .insert("itch".to_owned(), "ola".to_owned());
    s.entorno
        .cuentas()
        .poner(Sitio::Itch, Clave::nueva(SECRETA).unwrap());
    s.compras.registro.lista = vec![
        compra(1, "El faro", &[Para::Mac, Para::Windows]),
        compra(2, "Sin decir", &[]),
    ];
    s.compras.registro.leida = Some(crate::consultor::ahora());
    s
}

pub(crate) fn con_archivos(s: &mut State) {
    let mut extra = archivo(12, "musica.zip", &[], 1);
    extra.tipo = Tipo::Extra;
    let mut demo = archivo(13, "demo.zip", &[Para::Mac], 1);
    demo.demo = true;
    s.compras.registro.archivos.insert(
        1,
        vec![
            archivo(10, "faro-mac.zip", &[Para::Mac], 7),
            archivo(11, "faro-win.zip", &[Para::Windows], 7),
            extra,
            demo,
        ],
    );
    s.compras
        .registro
        .archivos
        .insert(2, vec![archivo(20, "algo.zip", &[], 1)]);
}

fn carpeta(nombre: &str) -> PathBuf {
    let c = std::env::temp_dir().join(format!("undaload-compras-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).expect("carpeta");
    c
}

#[test]
fn sin_registrar_la_app_no_se_ofrece_nada() {
    assert!(!se_ofrece(&State::default()) || CLIENTE.is_some());
    let mut s = con_dos();
    assert!(se_ofrece(&s) && dentro(&s) && hay(&s));
    s.compras.cliente = None;
    assert!(!se_ofrece(&s));
}

#[test]
fn se_filtra_por_sistema_por_copia_y_por_nombre() {
    let mut s = con_dos();
    let ve = |s: &State| a_la_vista(s).iter().map(|c| c.juego).collect::<Vec<_>>();
    assert_eq!(ve(&s), [1, 2]);
    s.compras.filtro = Filtro::ParaMac;
    assert_eq!(ve(&s), [1], "de lo que nadie dice no se presume");
    // Al mirar sus archivos se sabe más que por su página.
    s.compras
        .registro
        .archivos
        .insert(2, vec![archivo(20, "algo.dmg", &[Para::Mac], 1)]);
    assert_eq!(ve(&s), [1, 2]);
    s.compras
        .registro
        .copias
        .push(copia(1, archivo(10, "x", &[Para::Mac], 7), Path::new("/x")));
    s.compras.filtro = Filtro::SinGuardar;
    assert_eq!(ve(&s), [2]);
    s.compras.filtro = Filtro::Todo;
    s.compras.buscar = TextEdit::new("FARÓ ola");
    assert_eq!(ve(&s), [1]);
}

#[test]
fn se_guarda_lo_de_los_sistemas_marcados_y_la_demo_solo_si_no_hay_otra_cosa() {
    let mut s = con_dos();
    let c = cuenta(&s, &[1, 2]);
    assert_eq!((c.por_saber, c.archivos.len()), (2, 0));
    con_archivos(&mut s);
    // De serie, lo de Mac; y lo que no dice de qué es, que puede serlo.
    assert_eq!(cuenta(&s, &[1, 2]).archivos, [(1, 10), (2, 20)]);
    guardar::alternar(&mut s, Para::Windows);
    s.preferencias.compras.extras = true;
    let c = cuenta(&s, &[1]);
    assert_eq!(c.archivos, [(1, 10), (1, 11), (1, 12)]);
    assert_eq!(c.ocupan, 12);
    // Lo guardado no se cuenta otra vez, y lo que ya no vale, sí.
    let suya = copia(1, archivo(10, "x", &[Para::Mac], 7), Path::new("/x"));
    s.compras.registro.copias.push(suya);
    assert_eq!(cuenta(&s, &[1]).archivos, [(1, 11), (1, 12)]);
    s.compras.registro.copias[0].salud = Salud::Falta;
    assert_eq!(cuenta(&s, &[1]).archivos.len(), 3);
    // Solo la demo es para Linux.
    s.compras.registro.archivos.get_mut(&1).unwrap()[3].para = vec![Para::Linux];
    s.preferencias.compras.para = BTreeSet::from([Para::Linux]);
    s.preferencias.compras.extras = false;
    assert_eq!(cuenta(&s, &[1]).archivos, [(1, 13)]);
}

#[test]
fn se_sabe_que_hay_otra_version_aunque_hayan_cambiado_el_archivo_por_otro() {
    let mut s = con_dos();
    con_archivos(&mut s);
    let nueva = |s: &State| nuevas(s, 1).iter().map(|a| a.id).collect::<Vec<_>>();
    assert!(
        nueva(&s).is_empty(),
        "sin copia no hay nada que poner al día"
    );
    let suya = copia(1, archivo(10, "x", &[Para::Mac], 6), Path::new("/x"));
    s.compras.registro.copias.push(suya);
    assert_eq!(nueva(&s), [10]);
    let a = s.compras.archivos(1).unwrap()[0].clone();
    assert!(matches!(estado(&s, 1, &a), Estado::Vieja(_)));
    // El de antes ya no está y en su lugar hay otro para lo mismo.
    s.compras.registro.copias[0].archivo.id = 9;
    assert_eq!(nueva(&s), [10]);
    // Con la nueva ya guardada, la vieja no la vuelve a pedir.
    let otra = copia(1, a, Path::new("/y"));
    s.compras.registro.copias.push(otra);
    assert!(nueva(&s).is_empty());
}

#[test]
fn al_llegar_se_apunta_con_lo_que_mide_y_si_no_cuadra_se_dice() {
    let dir = carpeta("llegar");
    let ruta = dir.join("faro-mac.zip");
    std::fs::write(&ruta, b"hola").unwrap();
    for (dice, salud) in [(4, Salud::Bien), (5, Salud::NoMide)] {
        let mut s = con_dos();
        let mut a = archivo(10, "faro-mac.zip", &[Para::Mac], 7);
        a.tamano = Some(dice);
        s.compras.registro.encargos.push(Encargo {
            juego: 1,
            archivo: a,
            descarga: "directa:una".to_owned(),
        });
        let huella = undaload_engines::hash::sha256_bytes(b"hola");
        s.verificaciones
            .insert("directa:una".to_owned(), Verificacion::Analizando);
        recibir(
            &mut s,
            Noticia::Medida("directa:una".to_owned(), Ok((ruta.clone(), 4, huella))),
        );
        let [c] = s.compras.registro.copias.as_slice() else {
            panic!("una copia")
        };
        // Sin veredicto limpio delante no se presume.
        let esperada = if salud == Salud::Bien {
            Salud::ConDudas
        } else {
            salud
        };
        assert_eq!((c.tamano, c.salud), (4, esperada));
        assert!(s.compras.registro.encargos.is_empty());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn comprobar_distingue_la_cambiada_la_que_falta_y_la_de_un_disco_quitado() {
    let dir = carpeta("comprobar");
    let mut s = con_dos();
    for (nombre, dentro) in [
        ("bien", Some("hola")),
        ("otra", Some("adiós")),
        ("no", None),
    ] {
        let ruta = dir.join(nombre);
        if let Some(dentro) = dentro {
            std::fs::write(&ruta, dentro).unwrap();
        }
        let a = archivo(10, nombre, &[Para::Mac], 7);
        s.compras.registro.copias.push(copia(1, a, &ruta));
    }
    let fuera = Path::new("/Volumes/UndaloadDiscoInexistente99999/x");
    let a = archivo(10, "x", &[Para::Mac], 7);
    s.compras.registro.copias.push(copia(1, a, fuera));
    let como: Vec<(PathBuf, Result<Salud, String>)> = s
        .compras
        .registro
        .copias
        .iter()
        .map(|c| (c.ruta.clone(), guardar::como_esta(c)))
        .collect();
    assert_eq!(
        como.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>(),
        [
            Ok(Salud::Bien),
            Ok(Salud::Cambiada),
            Ok(Salud::Falta),
            Err("UndaloadDiscoInexistente99999".to_owned())
        ]
    );
    recibir(&mut s, Noticia::Comprobadas(como));
    assert_eq!(s.compras.registro.copias[1].salud, Salud::Cambiada);
    assert_eq!(s.compras.registro.copias[3].salud, Salud::SinDisco);
    assert!(s.aviso.as_ref().unwrap().texto.contains('2'));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sin_el_disco_se_dice_cual_y_no_se_olvida_lo_malo_que_se_sabia() {
    let mut s = con_dos();
    for (nombre, salud) in [("x", Salud::Bien), ("y", Salud::ConDudas)] {
        let ruta = Path::new("/Volumes/UndaloadDiscoInexistente99999").join(nombre);
        let a = archivo(10, nombre, &[Para::Mac], 7);
        let mut c = copia(1, a, &ruta);
        c.salud = salud;
        s.compras.registro.copias.push(c);
    }
    let copias = &s.compras.registro.copias;
    let como = copias
        .iter()
        .map(|c| (c.ruta.clone(), guardar::como_esta(c)))
        .collect();
    recibir(&mut s, Noticia::Comprobadas(como));
    let copias = &s.compras.registro.copias;
    assert_eq!(
        copias.iter().map(|c| c.salud).collect::<Vec<_>>(),
        [Salud::SinDisco, Salud::ConDudas]
    );
    assert_eq!(
        s.aviso.as_ref().unwrap().texto,
        "Conecta el disco «UndaloadDiscoInexistente99999» y vuelve a comprobar"
    );
}

#[test]
fn lo_quitado_de_descargas_se_sigue_pudiendo_encontrar() {
    let s = con_dos();
    let a = archivo(10, "x.zip", &[Para::Mac], 7);
    let mut c = copia(1, a, Path::new("/copias/x.zip"));
    let (por, que, _) = guardar::que_toca(&s, &c).expect("algo que hacer");
    assert_eq!(por, guardar::Por::Ruta(c.ruta.clone()));
    assert_eq!(que, crate::descarga::Que::Finder);
    c.salud = Salud::Falta;
    assert!(guardar::que_toca(&s, &c).is_none());
}

#[test]
fn sin_su_disco_no_se_guarda_en_otro_sitio() {
    let mut s = con_dos();
    con_archivos(&mut s);
    s.preferencias.compras.carpeta =
        PathBuf::from("/Volumes/UndaloadDiscoInexistente99999/itch.io");
    let que = cuenta(&s, &[1]);
    let no = guardar::guardar(&mut s, &que).unwrap_err();
    assert!(no.contains("UndaloadDiscoInexistente99999"), "{no}");
    assert!(s.compras.registro.encargos.is_empty());
    // Tampoco se pregunta sola por versiones que no habría dónde dejar.
    s.preferencias.compras.solas = true;
    let a = archivo(10, "x", &[Para::Mac], 6);
    s.compras.registro.copias.push(copia(1, a, Path::new("/x")));
    assert!(!guardar::al_dia_sola(&mut s) && s.compras.mirando.is_none());
}

#[test]
fn si_la_carpeta_aun_no_existe_se_mira_igual_si_cabe() {
    let dir = carpeta("cabe");
    let nueva = dir.join("Copias/itch.io");
    assert_eq!(guardar::la_que_hay(&nueva), dir);
    let mut s = con_dos();
    con_archivos(&mut s);
    s.preferencias.compras.carpeta = nueva;
    let mut que = cuenta(&s, &[1]);
    que.ocupan = u64::MAX / 2;
    assert!(guardar::guardar(&mut s, &que).is_err());
    assert!(s.compras.registro.encargos.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn con_la_busqueda_privada_no_se_usa_la_cuenta() {
    let mut s = con_dos();
    con_archivos(&mut s);
    s.preferencias.privada = true;
    let que = cuenta(&s, &[1]);
    assert!(guardar::guardar(&mut s, &que).is_err());
    leer(&mut s);
    assert!(!s.compras.leyendo);
    guardar::proponer(&mut s, vec![1]);
    assert!(s.dialogo.is_none());
}

#[test]
fn al_salir_se_olvida_todo_menos_lo_guardado_y_la_clave_no_queda() {
    let mut s = con_dos();
    con_archivos(&mut s);
    s.preferencias.compras.solas = true;
    let a = archivo(10, "x", &[Para::Mac], 7);
    s.compras.registro.copias.push(copia(1, a, Path::new("/x")));
    let escrito = format!(
        "{}{}{:?}",
        serde_json::to_string(&s.compras.registro).unwrap(),
        serde_json::to_string(&s.preferencias).unwrap(),
        s.compras
    );
    assert!(!escrito.contains(SECRETA));
    // Sin red en las pruebas: se quita igual de este Mac.
    s.preferencias.privada = true;
    s.entorno.cuentas().callar(true);
    cuentas::quitar(&mut s, Sitio::Itch);
    s.entorno.cuentas().callar(false);
    assert!(!dentro(&s) && s.entorno.cuentas().clave_de(Sitio::Itch).is_none());
    assert!(!s.preferencias.compras.solas);
    let quedan: Vec<u64> = s.compras.registro.lista.iter().map(|c| c.juego).collect();
    assert_eq!((quedan, s.compras.registro.archivos.len()), (vec![1], 1));
    assert!(hay(&s), "lo guardado se sigue viendo");
}

#[test]
fn una_lista_que_llega_tarde_no_resucita_la_de_quien_salio() {
    let mut s = con_dos();
    s.preferencias.cuentas.clear();
    s.compras.registro.lista.clear();
    recibir(&mut s, Noticia::Lista(Ok(vec![compra(1, "x", &[])])));
    assert!(s.compras.registro.lista.is_empty());
}

#[test]
fn lo_que_ya_no_sale_en_itch_pero_esta_guardado_sigue_en_la_lista() {
    let mut s = con_dos();
    let a = archivo(10, "x", &[Para::Mac], 7);
    s.compras.registro.copias.push(copia(1, a, Path::new("/x")));
    recibir(&mut s, Noticia::Lista(Ok(vec![compra(3, "Otro", &[])])));
    let hay: Vec<u64> = s.compras.registro.lista.iter().map(|c| c.juego).collect();
    assert_eq!(hay, [3, 1]);
}

#[test]
fn lo_vetado_no_entra_en_la_lista() {
    assert!(!vetada(&compra(1, "El faro", &[])));
    // Las palabras exactas son cosa de `veto`: aquí solo que se le pregunta por el título y por su autor.
    let c = compra(1, "x", &[]);
    assert_eq!(
        vetada(&c),
        veto::vetado(&format!("{} {}", c.titulo, c.autor), Donde::Corriente)
    );
}

#[test]
fn el_registro_se_lee_como_se_escribio() {
    let mut s = con_dos();
    con_archivos(&mut s);
    let a = archivo(10, "x", &[Para::Mac], 7);
    s.compras.registro.copias.push(copia(1, a, Path::new("/x")));
    let texto = serde_json::to_string(&s.compras.registro).unwrap();
    let leido: Registro = serde_json::from_str(&texto).unwrap();
    assert_eq!(leido, s.compras.registro);
    assert_eq!(
        serde_json::from_str::<Registro>("{}").unwrap(),
        Registro::default()
    );
}

/// Lo mismo que oye el asistente lo lee la persona: sin preguntar por nada no se dice que está al día.
#[test]
fn sin_nadie_por_quien_preguntar_no_se_dice_que_es_lo_ultimo() {
    let avisa = |en_la_lista: bool| {
        let mut s = con_dos();
        con_archivos(&mut s);
        let a = archivo(10, "x", &[Para::Mac], 7);
        s.compras.registro.copias.push(copia(1, a, Path::new("/x")));
        if !en_la_lista {
            s.compras.registro.lista.retain(|c| c.juego != 1);
        }
        s.compras.mirando = Some(ParaQue::Avisar);
        recibir(&mut s, Noticia::Mirados(ParaQue::Avisar));
        s.aviso.as_ref().expect("dice algo").texto.clone()
    };
    assert_eq!(avisa(true), "Lo que tienes guardado es lo último");
    assert!(avisa(false).contains("no se sabe si hay otra versión"));
}
