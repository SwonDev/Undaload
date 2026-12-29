use rune::Tx;

use super::*;
use crate::biblioteca::{self, Noticia, Preparado};

const PASO: f64 = 1.0 / 120.0;

/// Una escena, sin ventana ni motores.
fn escena(nombre: &str) -> State {
    let (_, montar) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("la escena");
    let mut s = State::default();
    montar(&mut s);
    s
}

/// El índice de la Biblioteca con esos tirados.
fn indice(s: &State, tirados: &[i64]) -> Noticia {
    let fichas = s.biblioteca.fichas.iter().map(|f| {
        let mut f = f.as_ref().clone();
        f.e.tirado = i64::from(tirados.contains(&f.e.id));
        f
    });
    Noticia::Indice(Box::new(Indice {
        preparado: Preparado::de(fichas),
        colecciones: vec![],
        carpetas: vec![],
        general: None,
        vueltas: vec![],
        vueltas_nuevas: false,
        saber: Default::default(),
        llevados: vec![],
        hasta: u64::MAX,
    }))
}

/// Deja pasar el tiempo como en la ventana, y mira cada fotograma.
fn pasar(s: &mut State, t: &mut f64, segundos: f64, mut mirar: impl FnMut(&State)) {
    let fin = *t + segundos;
    while *t < fin {
        *t += PASO;
        latir(s, *t, true, &mut Tx::default());
        biblioteca::poner_al_dia_ya(s);
        mirar(s);
    }
}

fn estan(s: &State, ids: &[i64]) -> bool {
    let hay = |id: &i64| s.biblioteca.entradas.iter().any(|e| e.ids.contains(id));
    ids.iter().all(hay)
}

/// Los seis primeros archivos de la escena, borrados: la ola sale ya y el índice nuevo ha llegado.
fn borrados() -> (State, Vec<i64>) {
    let mut s = escena("biblioteca-lista");
    let ids: Vec<i64> = s.biblioteca.fichas.iter().take(6).map(|f| f.e.id).collect();
    assert!(estan(&s, &ids));
    pedir(&mut s, &ids);
    acabar(&mut s, Some(7));
    let nuevo = indice(&s, &ids);
    biblioteca::recibir(&mut s, nuevo);
    (s, ids)
}

#[test]
fn lo_borrado_se_ve_hasta_que_la_cresta_pasa_por_encima() {
    let (mut s, ids) = borrados();
    let ancho = s.tsunami.ventana.get()[0];
    let (mut t, mut antes, mut paso) = (0.0, f32::MIN, false);
    pasar(&mut s, &mut t, 2.6, |s| {
        if let Some(cresta) = s.tsunami.se_lleva(&ids[..1]) {
            let cresta = cresta.paso.get()[0];
            assert!(cresta >= antes, "avanza siempre");
            antes = cresta;
        }
        if antes < ancho + DESHACERSE {
            assert!(estan(s, &ids), "aún no ha pasado: {antes}");
        }
        paso |= !estan(s, &ids[..1]);
    });
    assert!(paso && s.tsunami.ola.is_none());
    assert!(!ids.iter().any(|id| estan(&s, &[*id])));
    assert!(s.tsunami.tandas.is_empty(), "no queda nada por olvidar");
}

#[test]
fn dura_menos_de_dos_segundos_y_solo_pide_fotogramas_mientras_se_ve() {
    let (mut s, _) = borrados();
    let (mut t, mut dura) = (0.0, 0.0);
    pasar(&mut s, &mut t, 3.0, |s| {
        if s.tsunami.agua(s.pantalla).is_some() {
            dura += PASO;
        }
    });
    assert!((1.7..1.95).contains(&dura), "{dura}");
    let mut tx = Tx::default();
    assert!(!latir(&mut s, t + PASO, true, &mut tx));
}

#[test]
fn con_menos_de_cinco_con_calma_o_en_otra_pantalla_no_hay_ola() {
    type Pega = fn(&mut State);
    let pegas: [(&str, usize, Pega); 5] = [
        ("cuatro", 4, |_| {}),
        ("quieto", 6, |s| s.oceano.quieto.set(true)),
        ("tranquilo", 6, |s| s.tranquilo = true),
        ("papelera", 6, |s| s.biblioteca.sitio = Sitio::Papelera),
        ("otra", 6, |s| s.pantalla = Pantalla::Buscar),
    ];
    for (nombre, cuantos, poner) in pegas {
        let mut s = escena("biblioteca-lista");
        poner(&mut s);
        let ids: Vec<i64> = s
            .biblioteca
            .fichas
            .iter()
            .take(cuantos)
            .map(|f| f.e.id)
            .collect();
        pedir(&mut s, &ids);
        acabar(&mut s, Some(7));
        assert!(s.tsunami.ola.is_none(), "{nombre}");
        let nuevo = indice(&s, &ids);
        biblioteca::recibir(&mut s, nuevo);
        let quedan = s.biblioteca.fichas.iter().filter(|f| f.e.tirado == 0);
        assert_eq!(
            quedan.count(),
            s.biblioteca.fichas.len() - cuantos,
            "{nombre}"
        );
    }
}

#[test]
fn si_no_se_ha_podido_borrar_no_hay_ola_y_se_ve_lo_que_hay() {
    let mut s = escena("biblioteca-lista");
    let ids: Vec<i64> = s.biblioteca.fichas.iter().take(6).map(|f| f.e.id).collect();
    pedir(&mut s, &ids);
    let nuevo = indice(&s, &ids[..2]);
    biblioteca::recibir(&mut s, nuevo);
    assert!(estan(&s, &ids), "mientras se borra, no cambia nada");
    acabar(&mut s, None);
    biblioteca::poner_al_dia_ya(&mut s);
    assert!(s.tsunami.ola.is_none() && !estan(&s, &ids[..1]));
    assert!(estan(&s, &ids[4..]));
}

#[test]
fn deshacer_a_medias_retira_el_agua_y_no_falta_nada_nunca() {
    let (mut s, ids) = borrados();
    let mut t = 0.0;
    pasar(&mut s, &mut t, 0.6, |s| assert!(estan(s, &ids)));
    let alli = s.tsunami.se_lleva(&ids).expect("se los lleva").paso.get()[0];
    deshacer(&mut s, &[7]);
    pasar(&mut s, &mut t, 0.3, |s| assert!(estan(s, &ids)));
    let aqui = s.tsunami.se_lleva(&ids).expect("sigue").paso.get()[0];
    assert!(aqui < alli, "vuelve atrás: {aqui} desde {alli}");
    vuelto(&mut s, &[7], true);
    let nuevo = indice(&s, &[]);
    biblioteca::recibir(&mut s, nuevo);
    pasar(&mut s, &mut t, 2.6, |s| assert!(estan(s, &ids)));
    assert!(s.tsunami.ola.is_none() && s.tsunami.tandas.is_empty());
}

#[test]
fn si_no_se_puede_deshacer_el_agua_sigue_y_se_los_lleva() {
    let (mut s, ids) = borrados();
    let mut t = 0.0;
    pasar(&mut s, &mut t, 0.5, |_| {});
    deshacer(&mut s, &[7]);
    pasar(&mut s, &mut t, 0.2, |_| {});
    vuelto(&mut s, &[7], false);
    pasar(&mut s, &mut t, 2.5, |_| {});
    assert!(s.tsunami.ola.is_none() && !estan(&s, &ids[..1]));
}

#[test]
fn deshacer_despues_trae_el_agua_de_vuelta_y_los_rehace_de_derecha_a_izquierda() {
    let (mut s, ids) = borrados();
    let mut t = 0.0;
    pasar(&mut s, &mut t, 2.6, |_| {});
    // Deshacer otra cosa no mueve el agua.
    vuelto(&mut s, &[], true);
    vuelto(&mut s, &[3], true);
    assert!(s.tsunami.ola.is_none());

    deshacer(&mut s, &[7]);
    vuelto(&mut s, &[7], true);
    let nuevo = indice(&s, &[]);
    biblioteca::recibir(&mut s, nuevo);
    let (mut antes, mut vistos) = (f32::MAX, 0);
    pasar(&mut s, &mut t, 2.5, |s| {
        assert!(estan(s, &ids));
        if let Some(cresta) = s.tsunami.se_lleva(&ids) {
            let cresta = cresta.paso.get()[0];
            assert!(cresta <= antes);
            antes = cresta;
            vistos += 1;
        }
    });
    assert!(vistos > 60 && antes < 0.0, "{vistos}, hasta {antes}");
    assert!(s.tsunami.ola.is_none() && s.tsunami.tandas.is_empty());
}

#[test]
fn otra_tanda_va_detras_en_la_misma_ola_y_deshacerla_no_devuelve_la_primera() {
    for tarda in [0.3, 0.9, 1.5] {
        for deshecha in [false, true] {
            let (mut s, ids) = borrados();
            let mut t = 0.0;
            pasar(&mut s, &mut t, tarda, |_| {});
            let otros: Vec<i64> = s
                .biblioteca
                .fichas
                .iter()
                .skip(10)
                .take(6)
                .map(|f| f.e.id)
                .collect();
            pedir(&mut s, &otros);
            acabar(&mut s, Some(8));
            let todos: Vec<i64> = ids.iter().chain(&otros).copied().collect();
            let nuevo = indice(&s, &todos);
            biblioteca::recibir(&mut s, nuevo);
            let (mut olas, mut habia, mut a_la_vez) = (0, false, 0);
            let mut mirar = |s: &State| {
                let hay = s.tsunami.agua(s.pantalla).is_some();
                olas += usize::from(hay && !habia);
                habia = hay;
                a_la_vez = a_la_vez.max(s.tsunami.tandas.len());
            };
            pasar(&mut s, &mut t, 0.2, &mut mirar);
            if deshecha {
                deshacer(&mut s, &[8]);
                vuelto(&mut s, &[8], true);
                let nuevo = indice(&s, &ids);
                biblioteca::recibir(&mut s, nuevo);
            }
            pasar(&mut s, &mut t, 3.0, &mut mirar);
            assert_eq!(olas, 1, "una sola ola, a los {tarda} s");
            assert_eq!(a_la_vez, 2, "cada una con su agua");
            assert!(s.tsunami.ola.is_none());
            assert!(!estan(&s, &ids[..1]), "{tarda} {deshecha}");
            assert_eq!(estan(&s, &otros), deshecha, "{tarda} {deshecha}");
        }
    }
}

#[test]
fn irse_a_otra_parte_o_tapar_la_ventana_no_deja_nada_a_medias() {
    let (mut s, ids) = borrados();
    let mut t = 0.0;
    pasar(&mut s, &mut t, 0.3, |_| {});
    s.pantalla = Pantalla::Buscar;
    assert!(s.tsunami.agua(s.pantalla).is_none(), "ni un fotograma");
    latir(&mut s, t + PASO, true, &mut Tx::default());
    biblioteca::poner_al_dia_ya(&mut s);
    assert!(!estan(&s, &ids[..1]) && s.tsunami.ola.is_none());
    s.pantalla = Pantalla::Biblioteca;
    pasar(&mut s, &mut t, 0.1, |s| {
        assert!(s.tsunami.agua(s.pantalla).is_none(), "al volver, ya pasó");
    });

    let (mut s, ids) = borrados();
    pasar(&mut s, &mut t, 0.3, |_| {});
    latir(&mut s, t + PASO, false, &mut Tx::default());
    biblioteca::poner_al_dia_ya(&mut s);
    assert!(!estan(&s, &ids[..1]) && s.tsunami.ola.is_none());
}

#[test]
fn en_descargas_quitarlas_todas_no_vacia_la_pantalla_hasta_que_pasa() {
    let mut s = escena("cola-larga");
    let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
    assert!(ids.len() >= TANDA);
    quitar(&mut s, &ids);
    s.transferencias.clear();
    let a_la_vista = |s: &State| s.filas_a_la_vista().len();
    let mut t = 0.0;
    pasar(&mut s, &mut t, 0.3, |s| {
        assert!(
            s.tsunami.agua(s.pantalla).is_none(),
            "espera a que estén quitadas"
        );
        assert_eq!(a_la_vista(s), ids.len());
    });
    biblioteca::recibir(&mut s, Noticia::Tiradas(ids.clone(), vec![4, 5], None));
    assert!(s.tsunami.agua(s.pantalla).is_some());
    let aviso = s.aviso.as_ref().expect("a la vez que la ola");
    assert_eq!(aviso.lleva, Some(crate::errores::Lleva::Deshacer));
    pasar(&mut s, &mut t, 0.8, |s| {
        assert_eq!(a_la_vista(s), ids.len());
        assert!(!crate::vista::descargas::vacia(s));
    });
    pasar(&mut s, &mut t, 1.4, |_| {});
    assert_eq!(a_la_vista(&s), 0);
    assert!(crate::vista::descargas::vacia(&s));
}

#[test]
fn una_descarga_que_no_se_ha_podido_quitar_vuelve_a_salir() {
    let mut s = escena("cola-larga");
    let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
    quitar(&mut s, &ids);
    // El motor tarda: la ola le espera, y una no la quita.
    s.transferencias.retain(|t| t.infohash == ids[0]);
    let mut t = 0.0;
    pasar(&mut s, &mut t, 3.0, |s| {
        assert!(s.tsunami.agua(s.pantalla).is_none(), "aún no está hecho");
        assert_eq!(s.filas_a_la_vista().len(), ids.len());
    });
    quitadas(&mut s, ids.clone(), &[4]);
    assert!(s.tsunami.agua(s.pantalla).is_some());
    pasar(&mut s, &mut t, 1.7, |_| {});
    assert!(s.filas_a_la_vista().is_empty(), "todavía no ha contestado");
    contestada(&mut s, &ids[0]);
    pasar(&mut s, &mut t, 2.0, |_| {});
    let quedan: Vec<String> = s.filas_a_la_vista().into_iter().map(|f| f.id).collect();
    assert_eq!(quedan, ids[..1]);
}

#[test]
fn si_casi_ninguna_descarga_se_ha_podido_quitar_no_hay_ola() {
    let mut s = escena("cola-larga");
    let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
    quitar(&mut s, &ids);
    quitadas(&mut s, ids[..2].to_vec(), &[4]);
    s.transferencias.retain(|t| !ids[..2].contains(&t.infohash));
    let mut t = 0.0;
    pasar(&mut s, &mut t, 0.1, |s| {
        assert!(s.tsunami.agua(s.pantalla).is_none());
        assert_eq!(s.filas_a_la_vista().len(), ids.len() - 2);
    });
}

/// Lo que acaba cuando ya se mira otra cosa no saca la ola allí.
#[test]
fn la_ola_solo_sale_donde_estaba_lo_que_se_lleva() {
    // En Descargas, el motor tarda y mientras tanto se va a otra pantalla.
    for otra in [Pantalla::Buscar, Pantalla::Biblioteca] {
        let mut s = escena("cola-larga");
        let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
        quitar(&mut s, &ids);
        s.pantalla = otra;
        let mut t = 0.0;
        pasar(&mut s, &mut t, 2.0, |s| assert!(s.tsunami.ola.is_none()));
        quitadas(&mut s, ids, &[4]);
        assert!(s.tsunami.ola.is_none() && !s.tsunami.retiene_descargas());
    }
    // En la Biblioteca, se tiran, y al acabar o al deshacer se está en Descargas.
    let mut s = escena("biblioteca-lista");
    let ids: Vec<i64> = s.biblioteca.fichas.iter().take(6).map(|f| f.e.id).collect();
    pedir(&mut s, &ids);
    s.pantalla = Pantalla::Descargas;
    acabar(&mut s, Some(7));
    assert!(s.tsunami.ola.is_none());
    let (mut s, _) = borrados();
    pasar(&mut s, &mut 0.0, 2.6, |_| {});
    s.pantalla = Pantalla::Descargas;
    deshacer(&mut s, &[7]);
    vuelto(&mut s, &[7], true);
    assert!(s.tsunami.ola.is_none());
}

/// Esperar a que se quiten pide un solo despertar; con la ventana cerrada, ninguno.
#[test]
fn esperar_a_que_se_quiten_no_despierta_a_nadie_de_mas() {
    let mut s = escena("cola-larga");
    let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
    quitar(&mut s, &ids);
    let falta = |s: &mut State, ahora, visible| esperar_a_las_quitadas(s, ahora, visible);
    let (_, primera) = falta(&mut s, 10.0, true);
    assert_eq!(primera, Some(Duration::from_secs_f64(SIN_ESPERAR_MAS)));
    assert_eq!(falta(&mut s, 11.0, false), (true, None));
    assert!(s.tsunami.quitadas.is_none() && !s.tsunami.retiene_descargas());
    assert_eq!(falta(&mut s, 12.0, false), (false, None));
    assert_eq!(falta(&mut s, 13.0, true), (false, None));
}

#[test]
fn deshacer_en_descargas_trae_el_agua_y_las_filas() {
    let mut s = escena("cola-larga");
    let ids: Vec<String> = s.filas().into_iter().map(|f| f.id).collect();
    let estaban = s.transferencias.clone();
    quitar(&mut s, &ids);
    s.transferencias.clear();
    quitadas(&mut s, ids.clone(), &[4, 5]);
    let mut t = 0.0;
    pasar(&mut s, &mut t, 2.6, |_| {});
    assert!(s.filas_a_la_vista().is_empty());
    deshacer(&mut s, &[4, 5]);
    vuelto(&mut s, &[4, 5], true);
    pasar(&mut s, &mut t, 0.2, |_| {});
    s.transferencias = estaban;
    let mut vistos = 0;
    pasar(&mut s, &mut t, 2.8, |s| {
        assert_eq!(s.filas_a_la_vista().len(), ids.len());
        vistos += usize::from(s.tsunami.agua(s.pantalla).is_some());
    });
    assert!(vistos > 60 && s.tsunami.agua(s.pantalla).is_none());
}

/// Con el agua en otro hilo y el reloj de verdad, como en la app: la ola no adelanta a lo calculado, acaba, y lo que se
/// moja se sabe a tiempo. Si el hilo no llega nunca, lo borrado se va igual.
#[test]
fn el_otro_hilo_llega_a_tiempo_y_si_no_llega_se_va_igual() {
    let pedido = || Pedido {
        ventana: [1120.0, 740.0],
        lado: PUNTO,
        filas: vec![[300.0, 200.0, 500.0, 40.0]],
    };
    let parado = Agua {
        obra: Arc::new(Obra::nueva(pedido())),
        mojado: Pixels::new(),
        entero: Cell::new(false),
    };
    for (agua, llega) in [(Agua::calculada(pedido(), true), true), (parado, false)] {
        let mut s = escena("biblioteca-lista");
        let ids: Vec<i64> = s.biblioteca.fichas.iter().take(6).map(|f| f.e.id).collect();
        pedir(&mut s, &ids);
        s.tsunami.preparada = Some(agua.clone());
        acabar(&mut s, Some(7));
        let nuevo = indice(&s, &ids);
        biblioteca::recibir(&mut s, nuevo);
        let empieza = std::time::Instant::now();
        while s.tsunami.ola.is_some() {
            let va = empieza.elapsed().as_secs_f64();
            assert!(va < 20.0, "no acaba");
            latir(&mut s, 1.0 + va, true, &mut Tx::default());
            if let Some(tanda) = s.tsunami.tandas.first().filter(|_| llega) {
                assert!(
                    tanda.parada > SIN_DIBUJO || cuadro(tanda.t) <= agua.obra.hechos(),
                    "va por {} y solo hay {}",
                    cuadro(tanda.t),
                    agua.obra.hechos()
                );
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        biblioteca::poner_al_dia_ya(&mut s);
        assert!(!estan(&s, &ids[..1]));
        assert_eq!(agua.obra.hechos() > 0, llega);
    }
}

/// Los fotogramas de los dos efectos: `UNDALOAD_TIRAS=carpeta`.
mod tiras {
    use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};

    use super::super::*;
    use crate::delfin::Salto;
    use crate::theme::Tema;
    use crate::vista::Mar;

    type Visor = HeadlessStepper<State>;

    fn visor(escena: &str, [ancho, alto]: [f32; 2], tema: Tema) -> Visor {
        let ajustes = HeadlessStepperConfig::default()
            .size(ancho, alto)
            .scale(2.0)
            .fps(60.0)
            .scene(escena)
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        // Sin foco el delfín se aparta.
        visor.runtime_mut().window_focus(true);
        visor.update(|s, tx| {
            s.tema = tema;
            tx.instant();
        });
        visor.step_frames(40).expect("arranque");
        visor
    }

    fn grabar(visor: &mut Visor, nombre: &str, cuantos: usize, cada: usize) {
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        for n in 0..cuantos {
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            if n % cada == 0 {
                let ruta = format!("{salida}/{nombre}-{n:03}-{}x{}.rgba", f.width, f.height);
                std::fs::write(ruta, &f.bytes).expect("guardar");
            }
        }
    }

    const TEMAS: [(Tema, &str); 2] = [(Tema::Oscuro, "oscuro"), (Tema::Claro, "claro")];
    const TAMANOS: [[f32; 2]; 2] = [[1512.0, 866.0], [390.0, 780.0]];

    /// Los saltos que puede dar, uno de cada clase: ventana, escena, mar, dónde, hacia dónde, ola, largo y alto.
    type Caso = (
        &'static str,
        [f32; 2],
        &'static str,
        Mar,
        (f32, f32, usize, f32, f32),
    );
    const SALTOS: [Caso; 6] = [
        (
            "lado-derecha",
            TAMANOS[0],
            "inicio",
            Mar::Calma,
            (38.0, 1.0, 1, 140.0, 117.0),
        ),
        (
            "lado-izquierda",
            TAMANOS[0],
            "inicio",
            Mar::Calma,
            (1236.0, -1.0, 1, 140.0, 117.0),
        ),
        (
            "debajo",
            TAMANOS[0],
            "inicio",
            Mar::Calma,
            (560.0, 1.0, 3, 145.0, 78.0),
        ),
        (
            "continuar",
            TAMANOS[0],
            "continuar",
            Mar::Remanso,
            (38.0, 1.0, 0, 140.0, 117.0),
        ),
        (
            "estrecho",
            TAMANOS[1],
            "inicio",
            Mar::Calma,
            (290.0, -1.0, 4, 145.0, 78.0),
        ),
        (
            "el-menor",
            TAMANOS[0],
            "biblioteca-vacia",
            Mar::Calma,
            (200.0, 1.0, 1, 118.0, 99.0),
        ),
    ];

    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_del_delfin() {
        for (tema, nombre) in TEMAS {
            for (cual, medida, escena, mar, (x, hacia, ola, largo, alto)) in SALTOS {
                let mut visor = visor(escena, medida, tema);
                let salto = Salto::de_prueba(x, hacia, ola, largo, alto);
                visor.update(|s, _| s.delfin.a_mano(salto, mar, 1.0));
                let (_, cuantos) = salto.cuadros(60.0);
                grabar(&mut visor, &format!("delfin-{cual}-{nombre}"), cuantos, 1);
            }
        }
    }

    /// Con el delfín puesto pero sin que se le vea, la pantalla es la misma: ni un punto de más en el cielo, ni un
    /// punto fuera de sitio en el agua. Lo que lo enseña es solo él.
    #[test]
    fn el_agua_del_delfin_es_la_de_siempre() {
        for (escena, mar) in [("inicio", Mar::Calma), ("continuar", Mar::Remanso)] {
            for (tema, _) in TEMAS {
                let mut sin = visor(escena, [1120.0, 740.0], tema);
                let mut con = visor(escena, [1120.0, 740.0], tema);
                let ola = usize::from(mar == Mar::Calma);
                con.update(|s, _| {
                    let salto = Salto::de_prueba(300.0, 1.0, ola, 140.0, 117.0);
                    s.delfin.a_mano(salto, mar, f32::MIN_POSITIVE);
                });
                sin.update(|_, _| {});
                for n in 0..12 {
                    let (a, _) = sin.step_and_read_rgba().expect("fotograma");
                    let (b, _) = con.step_and_read_rgba().expect("fotograma");
                    let pares = a.bytes.iter().zip(&b.bytes);
                    let saltos = pares.map(|(a, b)| a.abs_diff(*b)).filter(|d| *d > 0);
                    let (cuantos, mayor) = saltos.fold((0, 0), |(n, m), d| (n + 1, d.max(m)));
                    // Al compilar otro sombreador la tarjeta redondea distinto: un nivel de 255 en algún canal suelto.
                    assert!(
                        mayor <= 1 && cuantos <= 64,
                        "{escena}, fotograma {n}: {cuantos} canales distintos, el que más {mayor}"
                    );
                }
                assert!(con.state().delfin.salto().is_some(), "sigue en el aire");
            }
        }
    }

    /// Donde las filas van dentro de otras cosas: se tienen que deshacer donde están.
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_en_los_demas_sitios() {
        for escena in [
            "biblioteca-espacio",
            "biblioteca-serie",
            "biblioteca-columnas",
        ] {
            let mut visor = visor(escena, TAMANOS[0], Tema::Oscuro);
            visor.update(|s, _| {
                let ids: Vec<i64> = s.biblioteca.fichas.iter().map(|f| f.e.id).collect();
                pedir(s, &ids);
                acabar(s, Some(7));
            });
            grabar(&mut visor, &format!("sitio-{escena}"), 100, 8);
        }
    }

    /// Otra tanda a mitad de camino: la misma ola, más alta.
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_del_refuerzo() {
        let mut visor = visor("biblioteca-lista", TAMANOS[0], Tema::Oscuro);
        let tirar = |s: &mut State, desde: usize, apunte| {
            let suyos = s.biblioteca.fichas.iter().skip(desde).take(9);
            let ids: Vec<i64> = suyos.map(|f| f.e.id).collect();
            pedir(s, &ids);
            acabar(s, Some(apunte));
        };
        visor.update(|s, _| tirar(s, 0, 7));
        visor.step_frames(50).expect("a medio camino");
        visor.update(|s, _| tirar(s, 12, 8));
        grabar(&mut visor, "refuerzo", 200, 8);
    }

    /// Lo que queda, recolocándose detrás de la ola.
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_de_lo_que_queda() {
        for escena in ["biblioteca-lista", "biblioteca-rejilla"] {
            let mut visor = visor(escena, TAMANOS[0], Tema::Oscuro);
            visor.update(|s, _| {
                crate::biblioteca::soltar(s);
                let suyos = s.biblioteca.fichas.iter().step_by(3);
                let ids: Vec<i64> = suyos.map(|f| f.e.id).collect();
                pedir(s, &ids);
                acabar(s, Some(7));
                let nuevo = super::indice(s, &ids);
                crate::biblioteca::recibir(s, nuevo);
            });
            visor.step_frames(84).expect("casi");
            grabar(&mut visor, &format!("queda-{escena}"), 36, 2);
        }
    }

    fn resumen(mut v: Vec<f64>) -> String {
        v.sort_by(f64::total_cmp);
        let en = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
        let tarde = v.iter().filter(|ms| **ms > 1000.0 / 120.0).count();
        format!(
            "{:5.2} · {:5.2} · {:5.2} ({tarde} de {} por encima de 8,33)",
            en(0.5),
            en(0.95),
            en(1.0),
            v.len()
        )
    }

    /// Lo que cuesta cada fotograma a 120 Hz, a pantalla completa de un portátil:
    /// `cargo test --release -p undaload-ui --lib -- --ignored --nocapture medir_los_efectos`.
    #[test]
    #[ignore = "mide, no comprueba"]
    fn medir_los_efectos() {
        type Empezar = fn(&mut State);
        let nada: Empezar = |_| {};
        let borrar: Empezar = |s| {
            // Lo de la vez anterior, otra vez en su sitio.
            let entero = super::indice(s, &[]);
            crate::biblioteca::recibir(s, entero);
            crate::biblioteca::poner_al_dia_ya(s);
            let suyos = s.biblioteca.fichas.iter().enumerate();
            let ids: Vec<i64> = suyos
                .filter(|(i, _)| i % 3 != 1)
                .map(|(_, f)| f.e.id)
                .collect();
            pedir(s, &ids);
        };
        let saltar: Empezar = |s| {
            assert!(crate::delfin::lanzar(s));
        };
        let casos: [(&str, &str, usize, Empezar); 6] = [
            (
                "rejilla de diez mil, quieta",
                "biblioteca-diez-mil",
                190,
                nada,
            ),
            (
                "rejilla de diez mil, ola",
                "biblioteca-diez-mil",
                190,
                borrar,
            ),
            (
                "lista de diez mil, quieta",
                "biblioteca-diez-mil-lista",
                190,
                nada,
            ),
            (
                "lista de diez mil, ola",
                "biblioteca-diez-mil-lista",
                190,
                borrar,
            ),
            ("portada", "inicio", 260, nada),
            ("portada, delfín", "inicio", 260, saltar),
        ];
        println!("3024 × 1732 px, mediana · p95 · peor en ms");
        for (nombre, escena, cuantos, empezar) in casos {
            let ajustes = HeadlessStepperConfig::default()
                .size(1512.0, 866.0)
                .scale(2.0)
                .fps(120.0)
                .scene(escena)
                .gpu_timestamps(true);
            let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
            visor.runtime_mut().window_focus(true);
            visor.step_frames(60).expect("arranque");
            // Los sombreadores se compilan al dibujarlos por primera vez; en la app, al abrirla.
            let tirar = |visor: &mut Visor| {
                visor.update(|s, _| empezar(s));
                if visor.state().tsunami.pedidas.is_none() {
                    return;
                }
                // Como en la app: mientras se tiran los archivos se calcula el agua, que con ventana va en otro hilo,
                // y el índice nuevo llega ya hecho. Lo que se mide es lo que hace el hilo de la ventana.
                visor.step_frames(12).expect("mientras se tiran");
                assert!(visor.state().tsunami.preparada.is_some(), "sin agua");
                let (antes, empieza) =
                    (crate::runtime::uso::Uso::ahora(), std::time::Instant::now());
                let mut nuevo = None;
                visor.update(|s, _| {
                    let ids = s.tsunami.pedidas.clone().expect("pedidas");
                    let ids: Vec<i64> = ids.into_iter().collect();
                    nuevo = Some(super::indice(s, &ids));
                });
                let hacerlo = empieza.elapsed();
                visor.update(|s, _| {
                    acabar(s, Some(7));
                    crate::biblioteca::recibir(s, nuevo.take().expect("índice"));
                });
                println!(
                    "{nombre}: acabar y recibir, {:.2?}; hacer el índice, que es de otro hilo, {hacerlo:.2?}; {:.0} Minstr",
                    empieza.elapsed() - hacerlo,
                    crate::runtime::uso::Uso::ahora().minstr - antes.minstr
                );
            };
            tirar(&mut visor);
            visor.step_frames(cuantos + 60).expect("calentar");
            tirar(&mut visor);
            let (mut cpu, mut grafica, mut con_efecto) = (vec![], vec![], 0);
            // Las instrucciones no dependen de qué más corra en el Mac: con ellas se ve qué fotogramas cuestan de verdad.
            let mut caros = vec![];
            for n in 0..cuantos {
                let antes = crate::runtime::uso::Uso::ahora();
                let t = &visor.step_frames(1).expect("fotograma")[0];
                let minstr = crate::runtime::uso::Uso::ahora().minstr - antes.minstr;
                caros.push((
                    minstr,
                    n,
                    [t.update_ms, t.layout_ms, t.paint_ms, t.encode_ms],
                ));
                // Maquetar y pintar van dentro de `update_ms`.
                cpu.push(t.update_ms + t.encode_ms);
                grafica.extend(t.gpu_ms);
                let s = visor.state();
                let hay = s.tsunami.agua(s.pantalla).is_some() || s.delfin.salto().is_some();
                con_efecto += usize::from(hay);
            }
            assert_eq!(grafica.len(), cuantos, "la tarjeta no da sus tiempos");
            println!("{nombre}: {con_efecto} fotogramas con el efecto");
            println!("{nombre:<30} CPU      {}", resumen(cpu));
            println!("{nombre:<30} gráfica  {}", resumen(grafica));
            let instrucciones: Vec<f64> = caros.iter().map(|c| c.0).collect();
            println!(
                "{nombre:<30} Minstr   {:.1} en total",
                instrucciones.iter().sum::<f64>()
            );
            caros.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (minstr, n, [todo, maquetar, pintar, enviar]) in caros.iter().take(8) {
                println!(
                    "{nombre:<30} el {n:>3}: {minstr:6.1} Minstr, {todo:5.2} ms (maquetar {maquetar:.2}, pintar {pintar:.2}), enviar {enviar:.2}"
                );
            }
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_del_tsunami() {
        for (tema, nombre) in TEMAS {
            for medida in TAMANOS {
                for escena in ["biblioteca-lista", "biblioteca-rejilla", "cola-larga"] {
                    let mut visor = visor(escena, medida, tema);
                    visor.update(|s, _| lanzar(s));
                    let ruta = format!("tsunami-{escena}-{nombre}-{}", medida[0]);
                    grabar(&mut visor, &ruta, 240, 8);
                }
            }
        }
    }
}
