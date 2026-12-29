use super::*;
use crate::runtime::Entorno;
use crate::temas::deriva::Siete;
use crate::temas::suyo::Mandos;

fn uno(nombre: &str, acento: u32) -> TemaSuyo {
    let c = |h: u32| rune::Color::srgb(h);
    let de = |pagina, tinta| Siete {
        pagina: c(pagina),
        tinta: c(tinta),
        acento: c(acento),
        aguas: [c(0xc9a45a), c(0x6fae5c), c(0x2f8f7a), c(0x4b7fb0)],
    };
    TemaSuyo::nuevo(
        "",
        nombre,
        [de(0xe3ecd8, 0x17241a), de(0x0a120c, 0xe6efe2)],
        Mandos::DE_SERIE,
    )
    .expect("vale")
}

/// Una carpeta que se va con la prueba.
struct Casa(PathBuf);

impl Casa {
    fn path(&self) -> &Path {
        &self.0
    }
}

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
    let base = std::env::temp_dir().join(format!("undaload-temas-{}-{otra}", std::process::id()));
    std::fs::create_dir_all(&base).expect("carpeta");
    let d = Casa(base.canonicalize().expect("ruta"));
    let datos = d.path().join("Library/Application Support/Undaload");
    std::fs::create_dir_all(&datos).unwrap();
    let s = State {
        entorno: Entorno::en(&datos, &d.path().join("Downloads"))
            .expect("entorno")
            .con_llavero_en_memoria(),
        ..State::default()
    };
    (d, s)
}

fn nombres(s: &State) -> Vec<&str> {
    s.mis_temas
        .todos
        .iter()
        .map(|t| t.nombre.as_str())
        .collect()
}

#[test]
fn se_anade_se_pone_y_al_deshacer_no_queda_ni_el_archivo() {
    let (_d, mut s) = estado();
    elegir_de_serie(&mut s, Identidad::Coral);
    let t = anadir(&mut s, uno("Musgo", 0x35691f)).expect("se añade");
    assert_eq!(s.preferencias.identidad, "suyo-musgo");
    assert_eq!(s.apariencia.cual(), &Cual::Suyo(t));
    let archivo = sitio(&s, "musgo").unwrap();
    al_disco(&s);
    assert!(archivo.is_file());
    volver(&mut s);
    al_disco(&s);
    assert_eq!(s.apariencia.cual(), &Cual::DeSerie(Identidad::Coral));
    assert_eq!(s.preferencias.identidad, "coral");
    assert!(!archivo.exists() && s.mis_temas.todos.is_empty());
}

fn elegir_de_serie(s: &mut State, i: Identidad) {
    crate::vista::elegir_identidad(s, i);
}

#[test]
fn se_encuentran_otra_vez_al_abrir_la_app() {
    let (_d, mut s) = estado();
    anadir(&mut s, uno("Musgo", 0x35691f)).unwrap();
    anadir(&mut s, uno("Brasa", 0xb02020)).unwrap();
    al_disco(&s);
    let datos = s.entorno.donde_vive().unwrap().0;
    let otra = MisTemas::leer(&datos);
    assert_eq!(otra.todos, s.mis_temas.todos);
    let a = crate::apariencia::Apariencia::de(&s.preferencias, &otra);
    assert_eq!(a.cual(), s.apariencia.cual());
}

#[test]
fn dos_iguales_no_se_confunden_y_ninguno_se_llama_como_los_de_serie() {
    let (_d, mut s) = estado();
    for _ in 0..2 {
        anadir(&mut s, uno("Brasa", 0xb02020)).unwrap();
    }
    anadir(&mut s, uno("marea", 0x087375)).unwrap();
    assert_eq!(nombres(&s), ["Brasa", "Brasa 2", "marea 2"]);
}

#[test]
fn quitar_el_puesto_deja_marea_y_se_puede_volver() {
    let (_d, mut s) = estado();
    let t = anadir(&mut s, uno("Musgo", 0x35691f)).unwrap();
    quitar(&mut s, "musgo");
    al_disco(&s);
    assert_eq!(s.apariencia.cual(), &Cual::default());
    assert!(nombres(&s).is_empty() && !sitio(&s, "musgo").unwrap().exists());
    volver(&mut s);
    assert_eq!(s.apariencia.cual(), &Cual::Suyo(t));
    al_disco(&s);
    assert!(sitio(&s, "musgo").unwrap().is_file());
}

#[test]
fn si_falta_o_esta_roto_entra_marea_y_los_demas_siguen() {
    let (_d, mut s) = estado();
    anadir(&mut s, uno("Musgo", 0x35691f)).unwrap();
    anadir(&mut s, uno("Brasa", 0xb02020)).unwrap();
    al_disco(&s);
    std::fs::write(sitio(&s, "brasa").unwrap(), "{ a medias").unwrap();
    let datos = s.entorno.donde_vive().unwrap().0;
    let otra = MisTemas::leer(&datos);
    assert_eq!(otra.todos.len(), 1);
    let a = crate::apariencia::Apariencia::de(&s.preferencias, &otra);
    assert_eq!(a.cual(), &Cual::default());
    // Lo roto no se borra: puede ser de una versión más nueva.
    assert!(sitio(&s, "brasa").unwrap().is_file());
}

#[test]
fn lo_que_llega_de_fuera_no_puede_ser_enorme_ni_un_enlace_ni_escribir_en_otro_sitio() {
    let (d, mut s) = estado();
    let fuera = d.path().join("llega.tema");
    std::fs::write(&fuera, "x".repeat(TOPE as usize + 1)).unwrap();
    assert!(atender(&mut s, std::slice::from_ref(&fuera)).is_empty());
    std::fs::remove_file(&fuera).unwrap();
    let bueno = d.path().join("bueno.txt");
    std::fs::write(&bueno, uno("../../fuera", 0x35691f).escribir()).unwrap();
    std::os::unix::fs::symlink(&bueno, &fuera).unwrap();
    atender(&mut s, std::slice::from_ref(&fuera));
    assert!(s.mis_temas.todos.is_empty(), "un enlace no se sigue");
    std::fs::remove_file(&fuera).unwrap();
    std::fs::rename(&bueno, &fuera).unwrap();
    atender(&mut s, &[fuera]);
    assert_eq!(s.mis_temas.todos[0].id, "fuera");
    assert_eq!(s.mis_temas.todos[0].nombre, "../../fuera");
}

#[test]
fn abrir_dos_veces_el_mismo_no_lo_repite() {
    let (d, mut s) = estado();
    let ruta = d.path().join("Musgo.TEMA");
    std::fs::write(&ruta, uno("Musgo", 0x35691f).escribir()).unwrap();
    let otro = d.path().join("algo.torrent");
    for _ in 0..2 {
        assert_eq!(
            atender(&mut s, &[ruta.clone(), otro.clone()]),
            std::slice::from_ref(&otro)
        );
    }
    assert_eq!(nombres(&s), ["Musgo"]);
}

#[test]
fn mover_la_transparencia_con_uno_suyo_puesto_cambia_el_suyo_y_no_la_de_los_demas() {
    let (_d, mut s) = estado();
    let de_siempre = s.apariencia.nivel();
    let mut t = uno("Musgo", 0x35691f);
    t.mandos.transparencia = Some(0.2);
    anadir(&mut s, t).unwrap();
    assert_eq!(s.apariencia.nivel(), 0.2);
    crate::vista::transparentar(&mut s, 0.9, true);
    assert_eq!(s.mis_temas.todos[0].mandos.transparencia, Some(0.9));
    elegir_de_serie(&mut s, Identidad::Marea);
    assert_eq!(s.apariencia.nivel(), de_siempre);
}

#[test]
fn a_otro_mac_van_con_el_puesto_y_no_pisan_a_los_de_alli() {
    let (_a, mut de) = estado();
    anadir(&mut de, uno("Brasa", 0xb02020)).unwrap();
    anadir(&mut de, uno("Musgo", 0x35691f)).unwrap();
    let lleva = de.mis_temas.para_llevar();
    let (_b, mut a) = estado();
    anadir(&mut a, uno("Musgo", 0x204090)).unwrap();
    let puesto = a.apariencia.cual().clone();
    let id = traer(&mut a, &lleva, &de.preferencias.identidad);
    assert_eq!(id.as_deref(), Some("suyo-musgo-2"));
    assert_eq!(nombres(&a), ["Brasa", "Musgo", "Musgo 2"]);
    assert_eq!(a.apariencia.cual(), &puesto, "se pone al acabar de traer");
    // Otra vez no los repite, y lo roto no estorba.
    let mut lleva = lleva;
    lleva.push(("suyo-x".into(), "roto".into()));
    traer(&mut a, &lleva[..1], "");
    assert_eq!(nombres(&a).len(), 3);
}

#[test]
fn probando_varios_se_vuelve_al_de_antes_de_empezar() {
    let (_d, mut s) = estado();
    elegir_de_serie(&mut s, Identidad::Coral);
    for (n, c) in [
        ("Musgo", 0x35691f),
        ("Brasa", 0xb02020),
        ("Niebla", 0x506070),
    ] {
        anadir(&mut s, uno(n, c)).unwrap();
    }
    volver(&mut s);
    assert_eq!(s.apariencia.cual(), &Cual::DeSerie(Identidad::Coral));
    assert_eq!(nombres(&s), ["Brasa", "Musgo"], "solo se va el del aviso");
    // Elegir uno a mano es quedárselo: desde ahí se empieza otra vez.
    elegir(&mut s, "musgo");
    anadir(&mut s, uno("Niebla", 0x506070)).unwrap();
    volver(&mut s);
    assert!(es_ese(s.apariencia.cual(), "musgo"));
}

#[test]
fn si_se_cierra_la_app_con_uno_recien_puesto_se_queda() {
    let (_d, mut s) = estado();
    anadir(&mut s, uno("Musgo", 0x35691f)).unwrap();
    let datos = s.entorno.donde_vive().unwrap().0;
    al_disco(&s);
    drop(s);
    let otra = Entorno::en(&datos, &datos.join("bajadas"))
        .expect("se abre")
        .preferencias();
    assert_eq!(otra.identidad, "suyo-musgo");
    let a = crate::apariencia::Apariencia::de(&otra, &MisTemas::leer(&datos));
    assert!(es_ese(a.cual(), "musgo"));
}
