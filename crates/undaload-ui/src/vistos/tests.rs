use std::sync::Arc;

use undaload_engines::store::Elemento;

use super::*;
use crate::biblioteca::{self, avance, lectura::Lectura};
use crate::continuar;

fn con(rutas: &[&str]) -> State {
    let mut s = State::default();
    let raices = [PathBuf::from("/v")];
    let fichas = rutas
        .iter()
        .enumerate()
        .map(|(i, ruta)| {
            let e = Elemento {
                id: i as i64 + 1,
                ruta: Path::new("/v").join(ruta),
                en_carpeta: true,
                ..Elemento::default()
            };
            let l = Lectura::de(&e.ruta, false, &raices);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.pantalla = crate::state::Pantalla::Biblioteca;
    s
}

fn serie() -> State {
    con(&[
        "Silo.S01E01.mkv",
        "Silo.S01E02.mkv",
        "Silo.S01E03.mkv",
        "Silo.S01E04.mkv",
        "Metropolis.1927.mkv",
        "Quijote.epub",
    ])
}

fn avances(s: &State) -> Vec<Option<f32>> {
    let fichas = s.biblioteca.fichas.clone();
    fichas.iter().map(|f| avance(s, f)).collect()
}

const SI: Option<f32> = Some(1.0);

#[test]
fn se_marca_uno_de_en_medio_sin_tocar_los_demas() {
    let mut s = serie();
    marcar(&mut s, &[3], true);
    // De una serie, los de antes del último visto se dan por vistos.
    assert_eq!(avances(&s)[..4], [SI, SI, SI, None]);
    marcar(&mut s, &[2], false);
    assert_eq!(avances(&s)[..4], [SI, None, SI, None]);
    acciones::deshacer(&mut s);
    assert_eq!(avances(&s)[..4], [SI, SI, SI, None]);
    acciones::deshacer(&mut s);
    assert_eq!(avances(&s)[..4], [None; 4]);
}

#[test]
fn quitar_el_ultimo_no_deja_sin_ver_los_de_antes() {
    let mut s = serie();
    marcar(&mut s, &[3], true);
    marcar(&mut s, &[3], false);
    assert_eq!(avances(&s)[..4], [SI, SI, None, None]);
}

#[test]
fn una_pelicula_y_un_libro_tambien_se_marcan() {
    let mut s = serie();
    marcar(&mut s, &[5, 6], true);
    assert_eq!(avances(&s)[4..], [SI, SI]);
    let verbos: Vec<_> = s.biblioteca.fichas.iter().map(|f| verbo(f, None)).collect();
    assert_eq!(verbos[0], Some("visto"));
    assert_eq!(verbos[5], Some("leído"));
    assert_eq!(opcion("leído", true), "Marcar como no leído");
    marcar(&mut s, &[5, 6], false);
    assert_eq!(avances(&s)[4..], [None, None]);
}

#[test]
fn la_lista_va_por_fechas_y_quitar_de_ella_no_lo_deja_sin_ver() {
    let mut s = serie();
    marcar(&mut s, &[1, 2], true);
    let lista: Vec<String> = s
        .vistos
        .por_fecha(false)
        .iter()
        .map(|(_, v)| v.titulo.clone())
        .collect();
    assert_eq!(lista, ["Silo · T1 · E2", "Silo · T1 · E1"]);
    let clave = s.vistos.por_fecha(false)[0].0.to_owned();
    quitar_de_la_lista(&mut s, &clave);
    assert_eq!(s.vistos.por_fecha(false).len(), 1);
    vaciar_la_lista(&mut s);
    assert!(s.vistos.por_fecha(false).is_empty());
    assert_eq!(avances(&s)[..2], [SI, SI]);
}

#[test]
fn en_privado_se_marca_pero_no_queda_la_fecha() {
    let mut s = serie();
    s.preferencias.privada = true;
    marcar(&mut s, &[5], true);
    assert_eq!(avances(&s)[4], SI);
    assert!(s.vistos.por_fecha(false).is_empty());
}

#[test]
fn acabar_de_ver_algo_lo_apunta_una_vez_y_volver_a_empezarlo_quita_el_no_visto() {
    let mut s = serie();
    let ruta = PathBuf::from("/v/Metropolis.1927.mkv");
    let id = identificador(None, &ruta);
    let visto = |segundo, acabado| continuar::Visto {
        segundo,
        duracion: Some(5_000.0),
        de_audio: false,
        acabado,
    };
    marcar(&mut s, &[5], false);
    continuar::apuntar(&mut s, &id, 0, &ruta, visto(400.0, false));
    assert_eq!(
        avances(&s)[4],
        Some(0.08),
        "ya no consta que no se ha visto"
    );
    continuar::apuntar(&mut s, &id, 0, &ruta, visto(4_990.0, false));
    continuar::apuntar(&mut s, &id, 0, &ruta, visto(5_000.0, true));
    assert_eq!(s.vistos.por_fecha(false).len(), 1);
    assert_eq!(s.undine.hecho(crate::vista::undine::Cosa::Visto), 1);
}

#[test]
fn lo_que_cambia_de_nombre_sigue_marcado() {
    let mut s = con(&["Vacaciones en la playa.mp4"]);
    marcar(&mut s, &[1], true);
    let e = Elemento {
        ruta: "/v/Verano.mp4".into(),
        ..s.biblioteca.fichas[0].e.clone()
    };
    let otra = Ficha::nueva(e, s.biblioteca.fichas[0].l.clone());
    seguir_a_los_movidos(&mut s, &[Arc::new(otra.clone())]);
    s.biblioteca.poner_fichas(Arc::new(vec![otra]));
    assert_eq!(avances(&s), [SI]);
}

#[test]
fn el_filtro_de_lo_visto_enseña_lo_visto() {
    let mut s = serie();
    marcar(&mut s, &[5], true);
    biblioteca::filtrar(&mut s, biblioteca::Filtro::Visto);
    let titulos: Vec<_> = s.biblioteca.entradas.iter().map(|e| &*e.titulo).collect();
    assert_eq!(titulos, ["Metropolis (1927)"]);
}

#[test]
fn con_el_atajo_se_marca_lo_que_se_esta_viendo() {
    let mut s = serie();
    let ruta = Path::new("/v/Silo.S01E02.mkv");
    let mut v = reproduccion::Viendo::nuevo(7, &identificador(None, ruta), 0, ruta);
    v.mostrar(100.0, 3_000.0, 0.5);
    s.viendo = Some(v);
    alternar(&mut s);
    assert_eq!(avances(&s)[..3], [SI, SI, None]);
    alternar(&mut s);
    assert_eq!(avances(&s)[..3], [SI, None, None]);
}

/// Desde «Continuar viendo» se da por visto lo de su tarjeta, y el aviso lo deshace.
#[test]
fn una_que_se_sigue_se_da_por_vista_y_se_deshace() {
    let mut s = State::default();
    let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == "continuar");
    (escena.expect("la escena").1)(&mut s);
    let se_puede = |t: &&continuar::Tarjeta| t.sitio.is_some() && !t.de_audio;
    let t = continuar::a_la_vista(&s).into_iter().find(se_puede);
    let t = t.expect("un vídeo a medias").clone();
    let sitio = t.sitio.expect("está aquí");
    let clave = continuar::clave_de_visto(&sitio.id, &sitio.ruta);
    let visto = |s: &State| s.vistos.dicho(&clave).is_some_and(|v| v.visto);
    assert!(!visto(&s));

    marcar_la_que_se_sigue(&mut s, &t.obra);
    assert!(visto(&s));
    let lleva = s.aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva, Some(crate::errores::Lleva::Deshacer));

    assert!(acciones::deshacer_aqui(&mut s));
    assert!(!visto(&s));
}
