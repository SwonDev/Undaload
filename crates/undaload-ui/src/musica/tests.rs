//! La música de principio a fin, con un reproductor de mentira que solo apunta lo que se le manda.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use undaload_engines::musica::Etiquetas;
use undaload_reproductor::{Capitulo, Orden, Suceso};

use super::*;
use crate::reproduccion::{Viendo, recibir_suceso};

const DURA: f64 = 200.0;

fn tema(n: usize) -> Tema {
    Tema {
        titulo: format!("Canción {n}"),
        artista: format!("Artista {n}"),
        dura: Some(DURA),
        ..Tema::suelto(Pieza {
            ruta: PathBuf::from(format!("/musica/{n}.flac")),
            ..Pieza::default()
        })
    }
}

/// Con tres canciones en la cola y la primera sonando de verdad.
fn sonando_tres() -> (State, Rc<RefCell<Vec<Orden>>>) {
    let mut s = State::default();
    s.musica.leida = true;
    s.musica.cola.poner((0..3).map(tema).collect(), 0);
    let ordenes = poner_a_sonar(&mut s);
    (s, ordenes)
}

fn poner_a_sonar(s: &mut State) -> Rc<RefCell<Vec<Orden>>> {
    let t = s.musica.cola.actual().cloned().expect("hay");
    let mut v = Viendo::nuevo(7, "suyo:/x", 0, &t.pieza.ruta);
    v.tema = Some(t.n);
    v.mostrar(0.0, DURA, 1.0);
    let ordenes = v.de_prueba();
    s.viendo = Some(v);
    ordenes
}

fn titulo(s: &State) -> &str {
    &s.viendo.as_ref().expect("suena").titulo
}

#[test]
fn el_siguiente_se_pide_solo_y_suena_sin_cortar_nada() {
    let (mut s, ordenes) = sonando_tres();
    let url = encadenar::de_prueba_detras(&mut s);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(DURA - 1.0));
    recibir_suceso(&mut s, 7, Suceso::Abierto(url));
    assert_eq!((titulo(&s), s.musica.cola.puesto()), ("Canción 1", 1));
    let v = s.viendo.as_ref().expect("sigue abierto");
    assert_eq!(
        (v.numero_de_prueba(), v.segundo_de_verdad()),
        (7, 0.0),
        "es el mismo proceso"
    );
    assert!(!v.pausa && !v.acabado);
    assert!(
        !ordenes
            .borrow()
            .iter()
            .any(|o| matches!(o, Orden::Abrir { .. } | Orden::Pausa(true))),
        "no se para ni se vuelve a abrir"
    );
}

#[test]
fn si_se_ordena_la_cola_lo_de_detras_cambia() {
    let (mut s, ordenes) = sonando_tres();
    let url = encadenar::de_prueba_detras(&mut s);
    let tercera = s.musica.cola.temas()[2].n;
    mover_tema(&mut s, tercera, 1);
    assert!(ordenes.borrow().contains(&Orden::SinDespues));
    let siguiente = s.viendo.as_ref().and_then(|v| v.siguiente.clone());
    assert_eq!(siguiente.map(|x| x.titulo).as_deref(), Some("Canción 2"));
    // Lo que llegue de la petición de antes ya no vale.
    recibir_suceso(&mut s, 7, Suceso::Abierto(url));
    assert_eq!(s.musica.cola.puesto(), 0);
}

#[test]
fn al_abrir_un_video_se_aparta_y_al_volver_sigue_por_donde_iba() {
    let (mut s, _) = sonando_tres();
    s.musica.sitio = Sitio::Entera;
    recibir_suceso(&mut s, 7, Suceso::Tiempo(61.0));
    ceder(&mut s);
    reproduccion::cerrar(&mut s);
    assert!(s.viendo.is_none() && s.musica.hay());
    assert_eq!((s.musica.segundo, s.musica.sitio), (61.0, Sitio::Barra));
    assert!(!sonando(&s), "no vuelve a sonar sola");
}

#[test]
fn escape_la_deja_abajo_y_cambiar_de_seccion_no_la_corta() {
    let (mut s, _) = sonando_tres();
    s.musica.sitio = Sitio::Entera;
    assert!(reproduccion::en_la_ventana(&s).is_some());
    s.ir_a(crate::state::Pantalla::Descargas);
    assert!(s.viendo.is_some() && sonando(&s));
    assert!(
        reproduccion::en_la_ventana(&s).is_none(),
        "ya no tapa la app"
    );
    cerrar(&mut s);
    assert!(s.viendo.is_none() && !s.musica.hay());
    assert_eq!(s.musica.cola.temas().len(), 3, "la cola se guarda");
}

#[test]
fn la_que_no_se_puede_oir_se_salta_y_se_dice() {
    let (mut s, _) = sonando_tres();
    let url = encadenar::de_prueba_detras(&mut s);
    recibir_suceso(
        &mut s,
        7,
        Suceso::NoAbre {
            url,
            motivo: "unrecognized file format".into(),
        },
    );
    assert_eq!(s.musica.cola.puesto(), 2);
    assert!(
        s.aviso
            .as_ref()
            .is_some_and(|a| a.texto.contains("Canción 1"))
    );
}

#[test]
fn quitar_una_descarga_la_saca_de_la_cola() {
    let (mut s, _) = sonando_tres();
    s.musica.cola.retocar(|t| {
        if t.titulo == "Canción 1" {
            t.pieza.descarga = Some("aa".into());
        }
    });
    reproduccion::soltar(&mut s, "aa");
    let quedan: Vec<_> = s
        .musica
        .cola
        .temas()
        .iter()
        .map(|t| t.titulo.clone())
        .collect();
    assert_eq!(quedan, ["Canción 0", "Canción 2"]);
    assert!(s.viendo.is_some(), "la que suena no era de esa");
}

#[test]
fn se_para_al_acabar_la_cancion_o_el_capitulo() {
    let (mut s, ordenes) = sonando_tres();
    dormir(&mut s, Some(Dormir::AlAcabar));
    recibir_suceso(&mut s, 7, Suceso::Tiempo(DURA - 0.1));
    recibir_suceso(&mut s, 7, Suceso::Final(true));
    assert_eq!((s.musica.dormir, s.musica.cola.puesto()), (None, 1));
    assert!(
        s.viendo.as_ref().is_none_or(|v| v.pausa),
        "la siguiente espera"
    );

    let (mut s, _) = {
        drop(ordenes);
        sonando_tres()
    };
    let capitulo = |desde| Capitulo {
        titulo: None,
        desde,
    };
    recibir_suceso(
        &mut s,
        7,
        Suceso::Capitulos([0.0, 50.0, 120.0].map(capitulo).to_vec()),
    );
    recibir_suceso(&mut s, 7, Suceso::Tiempo(60.0));
    assert_eq!(super::capitulo(&s).map(|(i, _)| i), Some(1));
    dormir_al_capitulo(&mut s);
    assert_eq!(s.musica.dormir, Some(Dormir::AlCapitulo(120.0)));
    recibir_suceso(&mut s, 7, Suceso::Tiempo(119.0));
    assert!(sonando(&s));
    recibir_suceso(&mut s, 7, Suceso::Tiempo(119.9));
    assert!(!sonando(&s) && s.musica.dormir.is_none());
}

#[test]
fn los_capitulos_se_recorren_y_hacia_atras_primero_el_principio_de_este() {
    let (mut s, _) = sonando_tres();
    let capitulos = [0.0, 50.0, 120.0].map(|desde| Capitulo {
        titulo: None,
        desde,
    });
    recibir_suceso(&mut s, 7, Suceso::Capitulos(capitulos.to_vec()));
    let en = |s: &State| s.viendo.as_ref().expect("suena").segundo_de_verdad();
    recibir_suceso(&mut s, 7, Suceso::Tiempo(70.0));
    saltar_capitulo(&mut s, -1);
    assert_eq!(en(&s), 50.0);
    saltar_capitulo(&mut s, -1);
    assert_eq!(en(&s), 0.0);
    saltar_capitulo(&mut s, 1);
    assert_eq!(en(&s), 50.0);
}

fn con_libro(segundo: f64, hace: i64) -> State {
    let (mut s, _) = sonando_tres();
    let ruta = s.musica.cola.actual().expect("hay").pieza.ruta.clone();
    s.musica.fichas = vec![Arc::new(Cancion {
        pieza: Pieza {
            ruta,
            ..Pieza::default()
        },
        e: Some(Etiquetas {
            genero: Some("Audiobook".into()),
            duracion: DURA,
            ..Etiquetas::default()
        }),
        oida: Oida {
            segundo,
            ultima: ahora_unix() - hace,
            velocidad: Some(1.5),
            ..Oida::default()
        },
        ..Cancion::default()
    })];
    reagrupar(&mut s);
    s
}

#[test]
fn con_miles_se_agrupan_aparte_y_manda_lo_ultimo() {
    let ruta = |n: usize| PathBuf::from(format!("/m/Disco/{n}.mp3"));
    let mut s = State::default();
    let cuantas = super::MUCHAS + 1;
    s.musica.fichas = (0..cuantas)
        .map(|n| {
            let ruta = ruta(n);
            let pieza = Pieza {
                ruta,
                ..Pieza::default()
            };
            Arc::new(Cancion {
                pieza,
                ..Cancion::default()
            })
        })
        .collect();
    let primero = Indice::nuevo(&s.musica.fichas);
    agrupadas(&mut s, primero);
    let quien = |s: &State| s.musica.indice.dicho[7].artista.clone();
    let antes = quien(&s);
    for artista in ["Ana", "Bea"] {
        let cambios = Cambios {
            artista: Some(artista.into()),
            ..Cambios::default()
        };
        poner_propio(&mut s, vec![(ruta(7), cambios)]);
        assert_eq!(quien(&s), antes, "no se para a agruparlas");
    }
    let limite = Instant::now() + Duration::from_secs(30);
    while s.musica.agrupando {
        assert!(Instant::now() < limite, "no acaban de agruparse");
        std::thread::sleep(Duration::from_millis(1));
        crate::runtime::poll(&mut s, 0.0, &mut Tx::default());
        assert_ne!(quien(&s), "Ana", "lo de antes no vale");
    }
    assert_eq!(quien(&s), "Bea");
}

#[test]
fn un_audiolibro_sigue_donde_se_dejo_y_repasa_lo_ultimo() {
    let s = con_libro(100.0, 5);
    assert!(es_libro(&s));
    assert_eq!((donde_se_dejo(&s), velocidad(&s)), (Some(100.0), 1.5));
    assert_eq!(donde_se_dejo(&con_libro(100.0, 200)), Some(94.0));
    assert_eq!(donde_se_dejo(&con_libro(100.0, 7_200)), Some(85.0));
    assert_eq!(donde_se_dejo(&con_libro(100.0, 900_000)), Some(70.0));
    assert_eq!(donde_se_dejo(&con_libro(10.0, 900_000)), Some(0.0));
    assert_eq!(donde_se_dejo(&con_libro(0.0, 5)), None);

    let mut s = con_libro(0.0, 5);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(90.0));
    apuntar_sitio(&mut s, false);
    assert_eq!(s.musica.fichas[0].oida.segundo, 90.0);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(DURA - 5.0));
    apuntar_sitio(&mut s, false);
    assert_eq!(
        s.musica.fichas[0].oida.segundo, 0.0,
        "acabado, vuelve al principio"
    );
    // Una canción no recuerda por dónde iba.
    Arc::make_mut(&mut s.musica.fichas[0]).oida.libro = Some(false);
    reagrupar(&mut s);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(90.0));
    apuntar_sitio(&mut s, false);
    assert_eq!(s.musica.fichas[0].oida.segundo, 0.0);
    assert_eq!(
        velocidad(&s),
        1.5,
        "la velocidad elegida para esa se respeta"
    );
}

#[test]
fn solo_cuenta_como_oida_la_que_se_ha_oido() {
    let mut s = con_libro(0.0, 5);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(20.0));
    siguiente(&mut s);
    assert_eq!(s.musica.fichas[0].oida.veces, 0);
    let mut s = con_libro(0.0, 5);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(150.0));
    let url = encadenar::de_prueba_detras(&mut s);
    recibir_suceso(&mut s, 7, Suceso::Abierto(url));
    assert_eq!(s.musica.fichas[0].oida.veces, 1);
}

#[test]
fn en_privado_no_queda_nada_de_lo_que_se_oye() {
    let mut s = con_libro(0.0, 5);
    s.preferencias.privada = true;
    recibir_suceso(&mut s, 7, Suceso::Tiempo(150.0));
    apuntar_oida(&mut s);
    apuntar_sitio(&mut s, false);
    assert_eq!(
        (
            s.musica.fichas[0].oida.veces,
            s.musica.fichas[0].oida.segundo
        ),
        (0, 0.0)
    );
    assert!(texto_de_la_cola(&s).is_none());
}

/// Entrar en privado, abrir, salir y cerrar, con una canción y con un audiolibro.
#[test]
fn lo_puesto_en_privado_no_se_apunta_ni_al_salir_ni_al_cerrar() {
    for libro in [true, false] {
        let mut s = con_libro(0.0, 5);
        Arc::make_mut(&mut s.musica.fichas[0]).oida.libro = Some(libro);
        reagrupar(&mut s);
        let antes = s.musica.fichas[0].oida.clone();
        s.sin_red = true;
        s.preferencias.privada = true;
        crate::reproduccion::al_apagar_privada(&mut s);
        s.preferencias.privada = false;

        recibir_suceso(&mut s, 7, Suceso::Tiempo(150.0));
        recordar_velocidad(&mut s, 2.0);
        apuntar_oida(&mut s);
        crate::reproduccion::cerrar(&mut s);
        assert_eq!(s.musica.fichas[0].oida, antes, "libro: {libro}");
        assert!(texto_de_la_cola(&s).is_none());

        // Al volver a poner algo ya fuera de lo privado, se apunta como siempre.
        let temas = s.musica.cola.temas().to_vec();
        tocar(&mut s, temas, 0);
        assert!(!en_privado(&s) && texto_de_la_cola(&s).is_some());
    }
}

#[test]
fn unos_ajustes_tocados_a_mano_no_rompen_nada() {
    let mut a: Ajustes =
        serde_json::from_str(r#"{"fundido": 900, "bandas": [99,-99,0,0,0,0,0,0,0,0]}"#)
            .expect("se lee");
    a.arreglar();
    assert_eq!((a.fundido, a.bandas[0], a.bandas[1]), (12.0, 12.0, -12.0));
    assert_eq!(curva_puesta(&Ajustes::default()), Some("Plana"));
}

#[test]
fn la_cola_guardada_vuelve_en_pausa_por_donde_iba() {
    let (mut s, _) = sonando_tres();
    let segunda = s.musica.cola.temas()[1].n;
    ir_a_tema(&mut s, segunda);
    s.musica.segundo = 42.0;
    let texto = texto_de_la_cola(&s).expect("se escribe");
    let guardado: Guardado = serde_json::from_str(&texto).expect("se lee");
    assert_eq!((guardado.segundo, guardado.cola.puesto()), (42.0, 1));
    assert_eq!(guardado.cola.temas().len(), 3);
}

/// Pulsar la que ya suena la para y la sigue por donde iba, sin volver a empezarla.
#[test]
fn la_que_ya_suena_se_para_y_sigue() {
    let (mut s, _) = sonando_tres();
    let (suena, otra) = (s.musica.cola.temas()[0].n, s.musica.cola.temas()[1].n);
    let antes = s.viendo.as_ref().expect("suena").ahora();
    for parada in [true, false] {
        ir_a_tema(&mut s, suena);
        let v = s.viendo.as_ref().expect("sigue abierta");
        assert_eq!((v.pausa, s.musica.cola.puesto()), (parada, 0));
        assert!((v.ahora() - antes).abs() < 1.0, "por donde iba");
    }
    ir_a_tema(&mut s, otra);
    assert_eq!(s.musica.cola.puesto(), 1);
}

#[test]
fn en_la_tele_la_cola_tambien_avanza() {
    use crate::reproduccion::{EnTele, FaseTele};
    let en_la_tele = || {
        let (mut s, _) = sonando_tres();
        let v = s.viendo.as_mut().expect("suena");
        v.tele = Some(EnTele::de_muestra(FaseTele::Viendose));
        assert!(!encadenar::acabada_en_la_tele(&s));
        s.viendo.as_mut().expect("suena").acabado = true;
        assert!(encadenar::acabada_en_la_tele(&s));
        s
    };
    let mut s = en_la_tele();
    encadenar::al_acabar(&mut s);
    assert_eq!(s.musica.cola.puesto(), 1);
    // Con «dormir al acabar esta», se queda en ella y no pone otra.
    let mut s = en_la_tele();
    s.musica.dormir = Some(Dormir::AlAcabar);
    encadenar::al_acabar(&mut s);
    assert_eq!(
        (s.musica.cola.puesto(), s.musica.dormir.is_none()),
        (0, true)
    );
}

/// Un libro de tres archivos, con el del medio sonando.
fn libro_de_tres() -> State {
    let (mut s, _) = sonando_tres();
    s.musica.cola.poner((0..3).map(tema).collect(), 1);
    drop(poner_a_sonar(&mut s));
    let fichas = s.musica.cola.temas().iter().enumerate().map(|(i, t)| {
        Arc::new(Cancion {
            pieza: t.pieza.clone(),
            e: Some(Etiquetas {
                genero: Some("Audiobook".into()),
                album: Some("Bruma".into()),
                pista: Some(i as u32 + 1),
                duracion: DURA,
                ..Etiquetas::default()
            }),
            ..Cancion::default()
        })
    });
    s.musica.fichas = fichas.collect();
    reagrupar(&mut s);
    s
}

/// Cerrarlo en los últimos segundos de una parte la daba por acabada sin estarlo, y al volver empezaba otra vez entera.
#[test]
fn cerca_del_final_de_una_parte_se_recuerda_por_donde_iba() {
    let mut s = libro_de_tres();
    recibir_suceso(&mut s, 7, Suceso::Tiempo(DURA - 5.0));
    apuntar_sitio(&mut s, false);
    assert_eq!(s.musica.fichas[1].oida.segundo, DURA - 5.0);
    assert_eq!(listas::por_donde_iba(&s, &[0, 1, 2]), 1);
}

/// La parte que sigue se dejó a medias otro día: al llegar a ella oyendo la de antes, empieza por el principio.
#[test]
fn al_pasar_de_parte_no_se_salta_nada() {
    let mut s = libro_de_tres();
    Arc::make_mut(&mut s.musica.fichas[2]).oida = Oida {
        segundo: 120.0,
        ultima: ahora_unix() - 5,
        ..Oida::default()
    };
    recibir_suceso(&mut s, 7, Suceso::Tiempo(DURA - 1.0));
    let url = encadenar::de_prueba_detras(&mut s);
    recibir_suceso(&mut s, 7, Suceso::Abierto(url));
    assert_eq!(s.musica.cola.puesto(), 2);
    let v = s.viendo.as_ref().expect("sigue");
    assert_eq!(v.segundo_de_verdad(), 0.0);
    assert_eq!(listas::por_donde_iba(&s, &[0, 1]), 0, "la segunda, acabada");
}

/// Con el temporizador al final del capítulo, saltar a otro lo paraba nada más llegar.
#[test]
fn el_temporizador_del_capitulo_sigue_al_que_se_salte() {
    let (mut s, _) = sonando_tres();
    let capitulo = |desde| Capitulo {
        titulo: None,
        desde,
    };
    let suyos = [0.0, 50.0, 120.0].map(capitulo).to_vec();
    recibir_suceso(&mut s, 7, Suceso::Capitulos(suyos));
    recibir_suceso(&mut s, 7, Suceso::Tiempo(10.0));
    dormir_al_capitulo(&mut s);
    recibir_suceso(&mut s, 7, Suceso::Tiempo(70.0));
    assert!(sonando(&s));
    assert_eq!(s.musica.dormir, Some(Dormir::AlCapitulo(120.0)));
    recibir_suceso(&mut s, 7, Suceso::Tiempo(119.9));
    assert!(!sonando(&s) && s.musica.dormir.is_none());
}
