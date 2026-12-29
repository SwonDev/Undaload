use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use undaload_sources::Category;

use super::*;
use crate::canales::Canal;
use crate::runtime::Entorno;

struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva(para: &str) -> Self {
        let ruta =
            std::env::temp_dir().join(format!("undaload-novedades-{para}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        std::fs::create_dir_all(&ruta).expect("carpeta");
        Self(ruta)
    }

    fn escrito(&self) -> String {
        std::fs::read_to_string(self.0.join("datos").join(ARCHIVO)).unwrap_or_default()
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// La app abierta con esos datos y ese Llavero.
fn abrir(base: &Path, llavero: &Credentials) -> State {
    let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
    let mut s = State {
        entorno: entorno.con_llavero(llavero.clone()),
        ..State::default()
    };
    empezar(&mut s);
    s
}

/// Espera a que el Llavero conteste.
fn leer(s: &mut State) {
    let limite = Instant::now() + Duration::from_secs(10);
    while !s.apuntes.esperan.is_empty() {
        assert!(Instant::now() < limite, "no contesta");
        if let Some(evento) = s.entorno.siguiente_evento() {
            runtime::aplicar(s, evento);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Espera a que esté escrito lo pedido.
fn escribir(s: &State) {
    let fin = s.entorno.fin_de_la_fila();
    fin.recv_timeout(Duration::from_secs(10)).expect("escrito");
}

fn de_un_canal(titulo: &str) -> Resultado {
    let mut r = crate::escenas::resultado(titulo, SourceKind::Torznab, Category::Tv, 1, 1);
    r.hit.infohash = None;
    r.hit.magnet = None;
    r.hit.torrent_url = Some(format!("https://sitio.prueba/{titulo}?clave=SECRETA"));
    r
}

fn de_todos(titulo: &str) -> Resultado {
    crate::escenas::resultado(
        titulo,
        SourceKind::DE_MUESTRA_CON_SERIES,
        Category::Tv,
        2,
        40,
    )
}

fn titulos(s: &State) -> Vec<&str> {
    s.novedades.iter().map(|r| r.hit.title.as_str()).collect()
}

#[test]
fn lo_que_no_se_ha_tocado_sigue_al_reabrir_y_su_clave_no_se_escribe() {
    let base = Carpeta::nueva("reabrir");
    let llavero = Credentials::memory();
    let mut s = abrir(&base.0, &llavero);
    let (publica, privada) = (de_todos("Silo S03E04"), de_un_canal("Mio"));
    assert_eq!(llegan(&mut s, &[publica.clone(), privada.clone()]).len(), 2);
    // La misma otra vez no es otra.
    assert!(llegan(&mut s, std::slice::from_ref(&privada)).is_empty());
    let (dice, dicho) = std::sync::mpsc::channel();
    let consta = guardar(&mut s, move || dice.send(()).expect("se espera"));
    dicho
        .recv_timeout(Duration::from_secs(10))
        .expect("se confirma cuando ya está en el Llavero");
    assert!(consta.ya());
    drop(s);
    assert!(!base.escrito().contains("SECRETA"));

    let mut s = abrir(&base.0, &llavero);
    leer(&mut s);
    assert_eq!(titulos(&s), ["Silo S03E04", "Mio"]);
    assert_eq!(s.novedades[1].clave(), privada.clave());
    assert_eq!(s.novedades[0].hit.size, publica.hit.size);
    // Abierta una y descartada la otra, no vuelve ninguna, y en el Llavero no queda nada.
    s.quitar_novedad(&publica.clave());
    descartar(&mut s, &privada.clave());
    escribir(&s);
    drop(s);
    assert!(abrir(&base.0, &llavero).novedades.is_empty());
    assert_eq!(llavero.read_account(LLAVERO, CUENTA).ok().flatten(), None);
}

#[test]
fn si_el_llavero_no_las_tiene_se_ensenan_igual() {
    let base = Carpeta::nueva("sin-llavero");
    let mut s = abrir(&base.0, &Credentials::memory());
    llegan(&mut s, &[de_un_canal("Mio")]);
    guardar(&mut s, || ());
    escribir(&s);
    drop(s);
    let mut s = abrir(&base.0, &Credentials::memory());
    leer(&mut s);
    assert_eq!(titulos(&s), ["Mio"]);
    assert!(!s.novedades[0].descargable());
}

#[test]
fn lo_que_no_se_puede_guardar_no_se_da_por_visto() {
    let base = Carpeta::nueva("estorbo");
    let mut s = abrir(&base.0, &Credentials::memory());
    llegan(&mut s, &[de_todos("Silo S03E04")]);
    std::fs::create_dir_all(base.0.join("datos").join(ARCHIVO).join("x")).expect("estorbo");
    let (dice, dicho) = std::sync::mpsc::channel();
    let consta = guardar(&mut s, move || {
        let _ = dice.send(());
    });
    escribir(&s);
    assert!(!consta.ya() && dicho.try_recv().is_err());
    while let Some(evento) = s.entorno.siguiente_evento() {
        runtime::aplicar(&mut s, evento);
    }
    assert!(s.aviso.is_some());
}

#[test]
fn caben_todas_y_descartarlas_se_deshace() {
    let mut s = State::default();
    let cien: Vec<Resultado> = (0..100).map(|i| de_todos(&format!("Obra {i}"))).collect();
    llegan(&mut s, &cien);
    assert_eq!(s.novedades.len(), 100);
    descartar_todas(&mut s);
    assert!(s.novedades.is_empty());
    assert_eq!(
        s.aviso.as_ref().and_then(|a| a.lleva),
        Some(Lleva::ReponerNovedades)
    );
    reponer(&mut s);
    assert_eq!(s.novedades, cien);
}

fn con_canal(bajar: bool) -> State {
    let mut s = State::default();
    s.preferencias.canales = vec![Canal {
        id: "c1".into(),
        bajar,
        ..Canal::default()
    }];
    s
}

#[test]
fn lo_que_no_cabia_se_pide_al_haber_sitio_y_se_dice_una_vez() {
    let mut s = con_canal(true);
    s.disco = Some((0, 1 << 40));
    let r = de_un_canal("Grande");
    llegan(&mut s, std::slice::from_ref(&r));
    bajar_sola(&mut s, &r, Some("c1"));
    let dicho = s.aviso.take().expect("se dice");
    assert!(dicho.texto.contains("cuando haya sitio"), "{}", dicho.texto);
    reintentar(&mut s, true);
    assert!(s.altas.is_empty() && s.aviso.is_none());
    s.disco = Some((1 << 39, 1 << 40));
    reintentar(&mut s, false);
    assert!(s.altas.contains_key(&r.clave()));
    // Cancelada por la persona, no se vuelve a pedir.
    runtime::cancelar_alta(&mut s, &r.clave());
    reintentar(&mut s, true);
    assert!(s.altas.is_empty());
}

#[test]
fn sin_bajar_solo_o_descartada_no_se_pide() {
    let r = de_un_canal("Grande");
    let mut s = con_canal(true);
    s.disco = Some((0, 1 << 40));
    llegan(&mut s, std::slice::from_ref(&r));
    bajar_sola(&mut s, &r, Some("c1"));
    s.disco = Some((1 << 39, 1 << 40));
    s.preferencias.canales[0].bajar = false;
    reintentar(&mut s, true);
    assert!(s.altas.is_empty(), "ya no baja solo");
    s.preferencias.canales[0].bajar = true;
    descartar(&mut s, &r.clave());
    reintentar(&mut s, true);
    assert!(s.altas.is_empty(), "no la quiere");
}

#[test]
fn la_semana_no_cuenta_lo_de_hace_un_mes() {
    let mut s = State::default();
    llegan(&mut s, &[de_todos("De hoy"), de_todos("De antes")]);
    let vieja = s.novedades[1].clave();
    let hoy = ahora();
    s.apuntes.de.get_mut(&vieja).expect("apuntada").cuando = hoy - 30 * 86_400;
    let de_la_semana: Vec<_> = episodios(&s, hoy).map(|r| &*r.hit.title).collect();
    assert_eq!(de_la_semana, ["De hoy"]);
}
