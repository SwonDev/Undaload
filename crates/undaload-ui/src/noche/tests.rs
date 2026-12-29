use super::*;
use undaload_sources::{Category, SourceKind};

const MB: u64 = 1_000_000;
const GB: u64 = 1_000 * MB;

fn ritmo_de(suya: u64) -> Ritmo {
    Ritmo {
        suya,
        conexion: suya,
        otras: 0,
        de_las_otras: 0,
    }
}

fn copia(titulo: &str, bytes: u64, semillas: u64, n: u8) -> Resultado {
    let mut r = crate::escenas::resultado(
        titulo,
        SourceKind::OTRA_DE_MUESTRA,
        Category::Movies,
        1,
        semillas,
    );
    r.hit.size = Some(bytes);
    let huella = format!("{n:02x}").repeat(20);
    r.hit.magnet = Some(format!("magnet:?xt=urn:btih:{huella}"));
    r.hit.infohash = undaload_sources::hash::InfoHash::from_hex(&huella);
    r
}

/// Una obra con sus copias y una conexión que baja a `bps`.
fn con(copias: Vec<Resultado>, bps: u64) -> State {
    let mut s = State::default();
    s.preferencias.noche.medidas = Medidas {
        dias: vec![(1, bps)],
        clases: BTreeMap::from([("rapida".to_owned(), vec![bps])]),
    };
    s.preferencias.noche.hora = 21;
    s.resultados = copias;
    s.reagrupar();
    s.disco = Some((500 * GB, 900 * GB));
    s
}

fn trio() -> Vec<Resultado> {
    vec![
        copia("Metropolis 1927 2160p BluRay Castellano", 40 * GB, 300, 1),
        copia("Metropolis 1927 1080p BluRay Castellano", 8 * GB, 200, 2),
        copia("Metropolis 1927 720p WEB Castellano", 2 * GB, 100, 3),
    ]
}

#[test]
fn la_cuenta_descuenta_limites_y_lo_que_baja_a_la_vez() {
    let sin = |_| None;
    // 6 GB a 10 MB/s son 10 minutos.
    let sola = llegada(ritmo_de(10 * MB), 6 * GB, 0, sin).expect("llega");
    assert!((600..1_000).contains(&sola), "{sola}");
    let con_otras = Ritmo {
        otras: 1,
        de_las_otras: 30 * GB,
        ..ritmo_de(10 * MB)
    };
    let a_medias = llegada(con_otras, 6 * GB, 0, sin).expect("llega");
    assert!(
        a_medias > sola * 17 / 10,
        "se reparten la conexión: {a_medias}"
    );
    // Una de un minuto no la frena toda la noche.
    let corta = Ritmo {
        de_las_otras: 300 * MB,
        ..con_otras
    };
    assert!(llegada(corta, 6 * GB, 0, sin).expect("llega") < sola * 13 / 10);
    // De 8 a 18 va despacio: lo que se pide a las 17:30 casi no avanza hasta las 18:00.
    let horario = |t: i64| (t < 1_800).then_some(MB);
    let tarde = llegada(ritmo_de(10 * MB), 6 * GB, 0, horario).expect("llega");
    assert!((sola + 1_200..sola + 2_400).contains(&tarde), "{tarde}");
    assert_eq!(
        llegada(ritmo_de(1_000), 40 * GB, 0, sin),
        None,
        "ni en días"
    );
}

#[test]
fn sin_haber_medido_no_se_promete_ninguna_hora() {
    let mut s = con(trio(), 10 * MB);
    s.preferencias.noche.medidas = Medidas::default();
    let r = s.resultados[1].clone();
    let p = pronostico(&s, &r, Senalada::Obra, 0, 3_600);
    assert!(matches!(p, Pronostico::SinMedir(_)), "{p:?}");
    assert_eq!(promesa(&s, &r), None);
    // Con la conexión medida y nada de esa clase se cuenta con una parte.
    s.preferencias.noche.medidas.dias = vec![(1, 10 * MB), (2, 12 * MB), (3, 2 * MB)];
    let m = &s.preferencias.noche.medidas;
    assert_eq!(
        (m.de("rapida"), m.de("lenta")),
        (Some(5 * MB), Some(MB / 2))
    );
}

#[test]
fn de_una_obra_se_elige_la_mejor_que_llega() {
    let s = con(trio(), 10 * MB);
    let r = s.resultados[0].clone();
    let elegida = |segundos: i64| match pronostico(&s, &r, Senalada::Obra, 0, segundos) {
        Pronostico::Llega { copia, pedida, .. } => (copia.hit.title.clone(), pedida),
        otro => panic!("{otro:?}"),
    };
    // La pantalla de las pruebas es de 1080: con tiempo de sobra tampoco se baja el 4K.
    let (con_tiempo, pedida) = elegida(5 * 3_600);
    assert!(con_tiempo.contains("1080p") && pedida, "{con_tiempo}");
    let (justa, pedida) = elegida(10 * 60);
    assert!(justa.contains("720p") && !pedida, "{justa}");
    let ninguna = pronostico(&s, &r, Senalada::Obra, 0, 60);
    let Pronostico::Tarde { copia, cuando } = ninguna else {
        panic!("{ninguna:?}")
    };
    assert!(copia.hit.title.contains("720p") && cuando.is_some());
}

/// De una copia señalada no se baja otra sin decirlo: se propone la que sí llega.
#[test]
fn si_la_copia_senalada_no_llega_se_dice_al_pedirla() {
    let mut s = con(trio(), 10 * MB);
    let grande = s
        .resultados
        .iter()
        .find(|r| r.hit.title.contains("2160p"))
        .cloned()
        .expect("está");
    let ahora = crate::consultor::ahora();
    let para = ahora + 40 * 60;
    let p = pronostico(&s, &grande, Senalada::Copia, ahora, para);
    let Pronostico::Llega {
        copia,
        cuando,
        pedida: false,
    } = p
    else {
        panic!("{p:?}")
    };
    preguntar(&mut s, &grande, *copia, Some(cuando), true, para);
    let Some(Dialogo::Noche(duda)) = &s.dialogo else {
        panic!("pregunta")
    };
    assert!(duda.propuesta.hit.title.contains("1080p") && duda.llega);
    assert!(duda.cuando_la_pedida.is_some_and(|t| t > para));
    assert!(s.altas.is_empty() && s.preferencias.noche.citas.is_empty());

    responder(&mut s, false);
    assert_eq!(s.altas.len(), 1);
    let cita = &s.preferencias.noche.citas[0];
    assert_eq!((cita.para, cita.id.as_deref()), (para, None));
    assert!(s.altas.contains_key(&cita.clave), "baja lo que se propuso");
    assert!(s.viendo.is_none(), "no se abre nada");
}

fn con_descargas() -> State {
    let mut s = State::default();
    let (_, montar) = crate::escenas::ESCENAS
        .iter()
        .find(|(nombre, _)| *nombre == "descargas")
        .expect("está");
    montar(&mut s);
    s
}

#[test]
fn se_avisa_una_vez_y_solo_cuando_se_puede_ver() {
    let mut s = con_descargas();
    s.aviso = None;
    s.avisos_detras.clear();
    let f = s
        .filas()
        .into_iter()
        .find(|f| f.terminada())
        .expect("hay una");
    let ahora = crate::consultor::ahora();
    s.preferencias.noche.citas = vec![Cita {
        clave: "pedida".into(),
        id: None,
        titulo: f.titulo(),
        para: ahora + 3_600,
        pedida: ahora,
        avisada: false,
        tarde: false,
        adulta: false,
    }];
    al_entrar(&mut s, "pedida", &f.id);
    assert!(es_de_esta_noche(&s, &f.id));
    s.verificaciones.remove(&f.id);
    al_analizar(&mut s, &f.id);
    assert!(s.aviso.is_none(), "entera no es lista: falta el análisis");
    let limpio = undaload_engines::verificacion::Resumen {
        analizados: 1,
        motores: vec!["clamscan".into()],
        ..Default::default()
    };
    s.verificaciones
        .insert(f.id.clone(), crate::state::Verificacion::Hecha(limpio));
    al_analizar(&mut s, &f.id);
    let aviso = s.aviso.take().expect("se dice");
    assert_eq!(aviso.lleva, Some(Lleva::VerLaDeEstaNoche));
    al_analizar(&mut s, &f.id);
    assert!(s.aviso.is_none(), "una sola vez");
    assert!(s.viendo.is_none(), "y no se abre nada solo");
}

#[test]
fn la_hora_es_la_de_hoy_o_cuanto_antes() {
    let ahora = crate::consultor::ahora();
    let a_las = |h: u8| en_punto(ahora, h);
    assert_eq!(formato::dia_y_hora(a_las(21)).1, "21:00");
    assert_eq!(para_cuando(a_las(15), 21), a_las(21));
    assert_eq!(para_cuando(a_las(22), 21), a_las(22) + CUANTO_ANTES);
    assert_eq!(para_cuando(a_las(1), 21), a_las(1) + CUANTO_ANTES);
    assert_eq!(sobre_las(a_las(19) + 38 * MINUTO, a_las(15)), "las 19:40");
    assert!(sobre_las(a_las(3) + DIA, a_las(22)).ends_with("de mañana"));
}

/// Lo que se quitó de Descargas, lo que ya se ha empezado a ver y lo de anoche salen de la lista solos.
#[test]
fn la_lista_se_vacia_sola() {
    let mut s = con_descargas();
    let ahora = crate::consultor::ahora();
    let id = s.filas()[0].id.clone();
    let cita = |id: &str, para: i64| Cita {
        clave: format!("{id}-{para}"),
        id: Some(id.to_owned()),
        titulo: id.to_owned(),
        para,
        pedida: ahora - 600,
        avisada: false,
        tarde: true,
        adulta: false,
    };
    let viva = cita(&id, ahora + 60);
    s.preferencias.noche.citas = vec![
        viva.clone(),
        cita("no está", ahora + 60),
        cita(&id, ahora - CADUCA - 1),
    ];
    al_listar(&mut s);
    assert_eq!(s.preferencias.noche.citas, [viva]);
}

/// La hora prometida se queda a la vista: que haya entrado en la lista no dice nada nuevo.
#[test]
fn al_entrar_no_se_tapa_la_hora_prometida() {
    use crate::runtime::{Evento, aplicar};
    let entra = |para_la_noche: bool| {
        let mut s = State::default();
        s.altas.insert("k".into(), Default::default());
        if para_la_noche {
            let ahora = crate::consultor::ahora();
            s.preferencias.noche.citas = vec![Cita {
                clave: "k".into(),
                id: None,
                titulo: "Metropolis".into(),
                para: ahora + 3_600,
                pedida: ahora,
                avisada: false,
                tarde: false,
                adulta: false,
            }];
        }
        s.avisar(Tono::Bien, "Lista sobre las 19:40");
        let alta = Evento::Alta {
            clave: "k".into(),
            resultado: Ok("x1".into()),
        };
        aplicar(&mut s, alta);
        s.aviso.map(|a| a.texto).unwrap_or_default()
    };
    assert_eq!(entra(true), "Lista sobre las 19:40");
    assert_ne!(
        entra(false),
        "Lista sobre las 19:40",
        "las demás, como siempre"
    );
}

/// Al abrir la app la primera lista llega vacía: lo de esta noche sigue.
#[test]
fn una_lista_que_aun_no_ha_llegado_no_borra_las_citas() {
    let mut s = State::default();
    let ahora = crate::consultor::ahora();
    let cita = Cita {
        clave: "k".into(),
        id: Some("x1".into()),
        titulo: "Metropolis".into(),
        para: ahora + 3_600,
        pedida: ahora - 7_200,
        avisada: false,
        tarde: false,
        adulta: false,
    };
    s.preferencias.noche.citas = vec![cita.clone()];
    al_listar(&mut s);
    assert_eq!(s.preferencias.noche.citas, [cita]);
    // Con la lista delante y sin ella dentro, sí se ha quitado.
    let otras = con_descargas();
    s.transferencias = otras.transferencias;
    s.registro = otras.registro;
    al_listar(&mut s);
    assert!(s.preferencias.noche.citas.is_empty());
}
