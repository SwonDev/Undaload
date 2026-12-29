use rune::Tx;

use super::*;
use crate::biblioteca::{self, Noticia, acciones};
use crate::runtime;
use crate::state::Pantalla;

fn escena(nombre: &str) -> State {
    let (_, montar) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("la escena");
    let mut s = State::default();
    montar(&mut s);
    // Sin ola: lo de aquí se tiene que ver igual.
    s.oceano.quieto.set(true);
    s.aviso = None;
    s
}

fn dicho(s: &State) -> (String, String) {
    let a = s.aviso_a_la_vista().expect("algo se dice");
    (a.texto.clone(), a.detalle.clone())
}

#[test]
fn al_confirmar_queda_apagado_y_dicho_antes_de_que_conteste_nadie() {
    let mut s = escena("biblioteca-lista");
    let ids: Vec<i64> = s.biblioteca.fichas.iter().take(7).map(|f| f.e.id).collect();
    acciones::tirar(&mut s, &ids);
    assert!(s.yendose.se_van(&ids) && s.biblioteca.elegidas.is_empty());
    assert_eq!(dicho(&s).0, "Moviendo 7 a la Papelera…");
    assert_eq!(dicho(&s).1, "", "el número no parpadea");
    // Medio segundo después se cuenta, y pedirlo dos veces no lo tira dos veces.
    acciones::tirar(&mut s, &ids);
    assert_eq!(dicho(&s).0, "Moviendo 7 a la Papelera…");
    latir(&mut s, 1.0, &mut Tx::default());
    assert_eq!(dicho(&s).1, "");
    assert!(latir(&mut s, 1.6, &mut Tx::default()));
    assert_eq!(dicho(&s).1, "Van 0 de 7");
    let numero = s.yendose.siguiente;
    let ruta = s.biblioteca.ficha(ids[0]).expect("está").e.ruta.clone();
    biblioteca::recibir(&mut s, Noticia::VaUnArchivo(numero, ruta));
    // Unos subtítulos que se van con ella no son otra.
    let ajena = Noticia::VaUnArchivo(numero, "/otra/cosa.srt".into());
    biblioteca::recibir(&mut s, ajena);
    assert_eq!(dicho(&s).1, "Van 1 de 7");
}

#[test]
fn en_descargas_el_que_no_se_puede_vuelve_y_se_dice_cual_y_por_que() {
    let mut s = escena("cola-larga");
    s.pantalla = Pantalla::Descargas;
    let ids: Vec<String> = s.filas().into_iter().take(3).map(|f| f.id).collect();
    let nombre = s.fila_por_id(&ids[2]).expect("está").titulo();
    runtime::quitar_varias(&mut s, ids.clone(), true);
    assert!(ids.iter().all(|id| s.yendose.se_va(id)));
    assert_eq!(dicho(&s).0, "Moviendo 3 a la Papelera…");
    let numero = s.yendose.siguiente;
    let habia = crate::lista::a_la_vista(&s).len();
    for id in &ids[..2] {
        biblioteca::recibir(&mut s, Noticia::VaUna(numero, id.clone(), Ok(true)));
    }
    // Su motor aún la cuenta, y ya no se ve.
    assert_eq!(crate::lista::a_la_vista(&s).len(), habia - 2);
    let no = Err("Aún se está descargando".to_owned());
    biblioteca::recibir(&mut s, Noticia::VaUna(numero, ids[2].clone(), no));
    biblioteca::recibir(&mut s, Noticia::Contestadas(numero));
    let fin = Noticia::Tiradas(ids[..2].to_vec(), vec![4, 5], None);
    biblioteca::recibir(&mut s, fin);
    assert!(!s.yendose.se_va(&ids[2]), "vuelve a su sitio");
    let aviso = s.aviso.clone().expect("se dice");
    assert_eq!(aviso.texto, "2 de 3 en la Papelera");
    assert_eq!(
        aviso.detalle,
        format!("Sigue en su sitio «{nombre}»: aún se está descargando")
    );
    assert_eq!(
        (aviso.tono.malo(), aviso.lleva),
        (true, Some(Lleva::Deshacer))
    );
    // Cuando el motor deja de contarlas, no queda nada apuntado.
    s.transferencias.retain(|t| !ids[..2].contains(&t.infohash));
    s.registro.retain(|d| !ids[..2].contains(&d.infohash));
    latir(&mut s, 2.0, &mut Tx::default());
    assert!(!s.yendose.esconde_filas());
}

/// Dos seguidas pueden acabar a la vez: cada una cuenta lo suyo, llegue antes la que llegue.
#[test]
fn dos_tandas_de_descargas_que_acaban_a_la_vez_no_se_confunden() {
    let mut s = escena("cola-larga");
    s.pantalla = Pantalla::Descargas;
    let ids: Vec<String> = s.filas().into_iter().take(4).map(|f| f.id).collect();
    let mut numeros = Vec::new();
    for suyas in ids.chunks(2) {
        runtime::quitar_varias(&mut s, suyas.to_vec(), true);
        numeros.push(s.yendose.siguiente);
    }
    // De la primera, una no se puede; la segunda se va entera.
    let mut fines = vec![
        Ok(true),
        Err("Aún se está descargando".to_owned()),
        Ok(true),
    ];
    fines.push(Ok(true));
    for (i, fin) in fines.into_iter().enumerate() {
        let una = Noticia::VaUna(numeros[i / 2], ids[i].clone(), fin);
        biblioteca::recibir(&mut s, una);
    }
    for n in &numeros {
        biblioteca::recibir(&mut s, Noticia::Contestadas(*n));
    }
    let fin = Noticia::Tiradas(ids[2..].to_vec(), vec![6, 7], None);
    biblioteca::recibir(&mut s, fin);
    let aviso = s.aviso.clone().expect("se dice");
    assert_eq!(aviso.texto, "2 descargas en la Papelera");
    s.aviso = None;
    s.avisos_detras.clear();
    let fin = Noticia::Tiradas(ids[..1].to_vec(), vec![4], None);
    biblioteca::recibir(&mut s, fin);
    let aviso = s.aviso.clone().expect("se dice");
    assert_eq!(aviso.texto, "1 de 2 en la Papelera");
}

#[test]
fn al_acabar_dice_cuantos_y_lo_que_ocupan() {
    assert_eq!(
        lo_que_ocupa(7, 3_500_000_000),
        "Ocupan 3,5 GB hasta que la vacíes"
    );
    assert!(lo_que_ocupa(1, 700_000_000).starts_with("Ocupa 7"));
    assert_eq!(lo_que_ocupa(2, 0), "");
}

fn acaba(s: &mut State, ids: &[i64], fin: undaload_engines::manager::HechoEnBiblioteca) {
    let ruta = |id: &i64| s.biblioteca.ficha(*id).expect("está").e.ruta.clone();
    let de_quien = ids.iter().map(|id| (ruta(id), *id)).collect();
    let acabado = acciones::Acabado::Tirado {
        numero: s.yendose.siguiente,
        de_quien,
        fin: Ok(fin),
    };
    biblioteca::recibir(s, Noticia::Acabado(acabado));
}

#[test]
fn del_que_ya_no_esta_no_se_dice_que_sigue_en_su_sitio_y_se_puede_quitar() {
    let mut s = escena("biblioteca-lista");
    let ids: Vec<i64> = s.biblioteca.fichas.iter().take(2).map(|f| f.e.id).collect();
    let rutas: Vec<_> = ids
        .iter()
        .map(|id| s.biblioteca.ficha(*id).expect("está").e.ruta.clone())
        .collect();
    acciones::tirar(&mut s, &ids);
    let fin = undaload_engines::manager::HechoEnBiblioteca {
        apunte: 4,
        quedan: vec!["/papelera/una".into()],
        faltan: vec![rutas[1].clone()],
        ..Default::default()
    };
    acaba(&mut s, &ids, fin);
    let aviso = s.aviso.clone().expect("se dice");
    assert!(
        aviso.texto.ends_with("ya no está en su carpeta"),
        "{}",
        aviso.texto
    );
    assert!(!aviso.detalle.contains("Sigue en su sitio"));
    let lleva = aviso.lleva.expect("se ofrece algo");
    assert_eq!(lleva.boton().0, "Quitar de la Biblioteca");
    // El que sí se ha ido se cuenta detrás, con su «Deshacer».
    let detras = s.avisos_detras.front().expect("espera su turno");
    assert_eq!(detras.lleva, Some(Lleva::Deshacer));
    // Pulsarlo lo quita de la vista y lo dice.
    crate::errores::seguir_aviso(&mut s, lleva, &mut Tx::default());
    assert!(s.biblioteca.ficha(ids[1]).is_none_or(|f| f.e.falta));
    let dichos: Vec<&str> = s
        .aviso
        .iter()
        .chain(&s.avisos_detras)
        .map(|a| a.texto.as_str())
        .collect();
    assert!(
        dichos.iter().any(|t| t.ends_with("fuera de la Biblioteca")),
        "{dichos:?}"
    );
}

/// Su motor la quita sin tener nada que mover: no está en la Papelera, y no se dice que esté.
#[test]
fn sin_nada_que_mover_no_se_dice_que_esta_en_la_papelera() {
    let mut s = escena("biblioteca-lista");
    let ids = [s.biblioteca.fichas[0].e.id];
    acciones::tirar(&mut s, &ids);
    acaba(&mut s, &ids, Default::default());
    assert_eq!(
        s.aviso.as_ref().map(|a| a.texto.as_str()),
        Some(*runtime::SIN_ARCHIVO)
    );
}
