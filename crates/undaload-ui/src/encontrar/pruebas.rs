use undaload_brain::assistant::plan;
use undaload_sources::source::SourceKind;

use super::*;
use crate::escenas::resultado;
use crate::state::Respuesta;

fn plan_de(consulta: &str) -> SearchPlan {
    SearchPlan {
        query: consulta.to_owned(),
        language: None,
        quality: None,
        max_size_gb: None,
        ..plan(consulta)
    }
}

#[test]
fn el_nombre_queda_solo_y_las_condiciones_aparte() {
    for (dicho, consulta, nombre) in [
        ("la iso de ubuntu 26.04", "ubuntu 26.04", "ubuntu"),
        ("nosferatu, la de 1922", "Nosferatu 1922", "Nosferatu"),
        ("quiero leer 1984", "1984", "1984"),
        (
            "ver blade runner 2049",
            "Blade Runner 2049",
            "Blade Runner 2049",
        ),
        ("audacity para windows", "audacity para windows", "audacity"),
        ("linux mint", "Linux Mint", "Linux Mint"),
        ("el quijote en epub", "Don Quijote epub", "Don Quijote"),
    ] {
        assert_eq!(pedido(&plan_de(consulta), dicho).nombre, nombre, "{dicho}");
    }
    let p = pedido(
        &plan_de("La regenta"),
        "la regenta en japonés, de menos de 5 mb",
    );
    assert_eq!(
        (p.filtros.idioma.as_deref(), p.filtros.max_bytes),
        (Some("ja"), Some(5_000_000))
    );
}

/// Una búsqueda del asistente a la que ya ha contestado todo.
fn contestada(dicho: &str, consulta: &str, filas: Vec<Resultado>) -> State {
    let mut s = State::default();
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
    s.busqueda = Some(Busqueda {
        id: 1,
        texto: consulta.to_owned(),
        fuentes: vec![(SourceKind::InternetArchive, Respuesta::Lista(filas.len()))],
        brutos: filas,
        asentada: true,
        ..Busqueda::default()
    });
    s.mensajes.push(Mensaje {
        busqueda: Some(1),
        ..Mensaje::nuevo(Rol::Asistente, "Busco eso.")
    });
    let p = pedido(&plan_de(consulta), dicho);
    apuntar(&mut s, Some(1), p);
    s.reordenar();
    s
}

fn peli(titulo: &str) -> Resultado {
    resultado(titulo, SourceKind::InternetArchive, Category::Movies, 2, 40)
}

fn ultimo(s: &State) -> &Mensaje {
    s.mensajes.last().expect("contesta")
}

#[test]
fn se_dice_cual_y_por_que_en_una_frase_con_las_otras_dos() {
    let filas = vec![
        peli("Sintel (2010) 1080p"),
        peli("Sintel (2010) 720p"),
        peli("Sintel (2010) 2160p"),
        peli("Sintel (2010) 480p"),
    ];
    let mut s = contestada("quiero ver sintel de 2010", "sintel", filas);
    assert!(concluir(&mut s));
    let m = ultimo(&s);
    // Su nombre y cuánta gente la comparte se leen en la tarjeta, justo debajo: decirlos también aquí era leerlos dos
    // veces seguidas. En el móvil no se ve la tarjeta, y allí va la frase entera.
    assert!(m.texto.starts_with("Es esta"), "{}", m.texto);
    assert!(
        !m.texto.contains('«') && !m.texto.contains("comparten"),
        "{}",
        m.texto
    );
    let entero = dicho_entero(m);
    assert!(entero.starts_with("Es esta: «"), "{entero}");
    assert!(entero.contains("2010"), "{entero}");
    // Las otras dos son copias distintas de verdad, y no hay una cuarta.
    assert_eq!(m.resultados.len(), 3, "{:?}", m.resultados);
    assert!(!concluir(&mut s), "se dice una vez");
}

#[test]
fn si_no_esta_se_dice_donde_se_ha_mirado_y_no_se_ofrece_otra() {
    let mut s = contestada(
        "quiero sintel 2",
        "sintel 2",
        vec![peli("Sintel (2010) 1080p")],
    );
    // Antes de decirlo se sigue buscando.
    assert!(concluir(&mut s));
    let b = s.busqueda.as_ref().expect("hay");
    assert!(b.rondas.en_marcha() && b.dictamen.is_none());
    rondas::parar(&mut s);
    s.asegurar_resultados();
    assert!(concluir(&mut s));
    let m = ultimo(&s);
    assert!(
        m.texto.starts_with("No he encontrado «sintel 2»."),
        "{}",
        m.texto
    );
    assert!(
        m.texto.contains("He mirado en Internet Archive"),
        "{}",
        m.texto
    );
    // La que ya se había enseñado sigue ahí, sin darla por buena: lo enseñado no se quita.
    assert!(m.texto.contains("lo más parecido"), "{}", m.texto);
    assert_eq!(m.resultados.len(), 1);
    assert!(m.encargo.is_none() && m.para_bajar.is_none());
}

/// La búsqueda a fondo puede acabar sin nada nuevo: también entonces hay que contestar.
#[test]
fn si_a_fondo_no_llega_nada_se_contesta_igual() {
    let mut s = contestada("quiero sintel 2", "sintel 2", Vec::new());
    concluir(&mut s);
    rondas::recibir(&mut s, 1, rondas::Noticia::Fin);
    s.asegurar_resultados();
    assert!(concluir(&mut s));
    assert!(
        ultimo(&s).texto.starts_with("No he encontrado"),
        "{}",
        ultimo(&s).texto
    );
}

#[test]
fn solo_se_propone_bajar_y_seguir_con_lo_que_se_da_por_bueno() {
    let mut s = contestada(
        "ponme sintel de 2010",
        "sintel",
        vec![peli("Sintel (2010) 1080p")],
    );
    s.busca_para = Some((1, vec![Faena::Ver]));
    concluir(&mut s);
    assert!(ultimo(&s).encargo.is_some(), "{:?}", ultimo(&s).texto);

    let mut s = contestada(
        "ponme sintel de 1999",
        "sintel",
        vec![peli("Sintel (2010) 1080p")],
    );
    s.busca_para = Some((1, vec![Faena::Ver]));
    concluir(&mut s);
    rondas::parar(&mut s);
    s.asegurar_resultados();
    concluir(&mut s);
    assert!(s.encargos.is_empty(), "no es la de 1999");
    assert!(
        ultimo(&s).texto.contains("es de otro año"),
        "{}",
        ultimo(&s).texto
    );
}

#[test]
fn busca_mas_a_fondo_y_avisame_hablan_de_lo_que_se_acaba_de_buscar() {
    let mut s = contestada("sintel", "sintel", vec![peli("Sintel (2010) 1080p")]);
    concluir(&mut s);
    assert!(
        !atender(&mut s, "busca más a fondo nosferatu"),
        "es otra cosa"
    );
    assert!(!atender(
        &mut s,
        "avísame de lo que pase mañana en el tiempo de Madrid"
    ));
    assert!(atender(&mut s, "busca más a fondo"));
    assert!(s.busqueda.as_ref().is_some_and(|b| b.rondas.en_marcha()));
    rondas::parar(&mut s);
    s.asegurar_resultados();
    concluir(&mut s);
    assert!(
        ultimo(&s).veredicto.is_some(),
        "se contesta debajo de lo que se pidió"
    );
    assert!(atender(&mut s, "vale, avísame cuando salga"));
    assert_eq!(s.preferencias.personas.len(), 1);
    assert!(!s.preferencias.personas[0].bajar, "avisar no es bajar");
    assert!(
        !atender(&mut State::default(), "busca más a fondo"),
        "no hay nada de lo que hablar"
    );
}

#[test]
fn una_buena_no_espera_a_la_fuente_mas_lenta_y_decir_que_no_esta_si() {
    let falta = |s: &mut State| {
        let b = s.busqueda.as_mut().expect("hay");
        b.categoria = Some(Category::Movies);
        b.fuentes.push((SourceKind::Gallica, Respuesta::Esperando));
    };
    let mut s = contestada("sintel", "sintel", vec![peli("Sintel (2010) 1080p")]);
    falta(&mut s);
    assert!(concluir(&mut s));
    assert!(ultimo(&s).veredicto.is_some());
    let mut s = contestada("sintel 2", "sintel 2", vec![peli("Sintel (2010) 1080p")]);
    falta(&mut s);
    assert!(!concluir(&mut s));
    assert!(ultimo(&s).veredicto.is_none());
}

#[test]
fn si_se_nombra_la_fuente_no_forma_parte_del_nombre() {
    let de = |consulta: &str, dicho: &str| {
        let p = pedido(&plan_de(consulta), dicho);
        (p.nombre, p.fuente)
    };
    assert_eq!(
        de(
            "datos de población del banco mundial",
            "datos de población del banco mundial"
        ),
        ("población".to_owned(), Some(SourceKind::WorldBank))
    );
    assert_eq!(
        de(
            "Kiwix Wikipedia",
            "la wikipedia en español para leer sin internet"
        ),
        ("Wikipedia".to_owned(), Some(SourceKind::Kiwix))
    );
    assert_eq!(
        de("el quijote", "el quijote del proyecto gutenberg"),
        ("el quijote".to_owned(), Some(SourceKind::Gutenberg))
    );
    assert_eq!(
        de("sintel", "quiero ver sintel"),
        ("sintel".to_owned(), None)
    );
    // Lo que se pide es el programa.
    assert_eq!(de("kiwix", "el programa kiwix").1, None);
}

#[test]
fn el_modelo_no_se_come_el_open_del_nombre() {
    assert_eq!(con_su_open("TTD", "open ttd, el de los trenes"), "Open TTD");
    assert_eq!(con_su_open("OpenTTD", "open ttd"), "OpenTTD");
    assert_eq!(con_su_open("sintel", "quiero ver sintel"), "sintel");
}

/// Si el modelo contesta con el nombre del libro en vez de buscarlo, se busca. Si se pregunta cuál es, vale su respuesta.
#[test]
fn la_obra_en_que_se_basa_se_busca_y_si_es_una_pregunta_se_contesta() {
    let plan = en_que_se_basa("the novel apocalypse now is based on").expect("se busca");
    assert_eq!(plan.query, "apocalypse now");
    assert_eq!(plan.category, assistant::Category::Books);
    assert!(en_que_se_basa("¿en qué novela se basa apocalypse now?").is_none());
    assert!(en_que_se_basa("quiero ver apocalypse now").is_none());
}

/// Que el modelo diga que es libre no limita dónde se mira, si no lo ha pedido la persona.
#[test]
fn el_instalador_de_un_programa_libre_tambien_se_busca() {
    let pedir = |dicho: &str| {
        let mut s = State::default();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, dicho));
        let mut plan = plan_de("Audacity");
        plan.category = assistant::Category::Software;
        plan.open_source = true;
        crate::runtime::buscar_lo_pedido(&mut s, plan);
        s.origen
    };
    use crate::programas::Origen;
    assert_eq!(
        pedir("quiero el audacity, el de grabar la voz"),
        Origen::Todo
    );
    assert_eq!(
        pedir("un programa libre para grabar la voz"),
        Origen::Abierto
    );
}

/// Pasado lo que se espera a las fuentes, una lenta no detiene la respuesta; y si no hay nada, se mira a fondo mientras.
#[test]
fn una_fuente_que_no_contesta_no_tiene_esperando_a_nadie() {
    use undaload_sources::fichas::{Ficha, Lectura, Tipo};
    let con_lenta = |dicho: &str, consulta: &str, otra: Tipo| {
        let mut s = contestada(dicho, consulta, vec![peli("Sintel (2010) 1080p")]);
        let b = s.busqueda.as_mut().expect("hay");
        b.fuentes.push((SourceKind::Gallica, Respuesta::Esperando));
        let lectura = |tipo| Lectura {
            id: "Q1".to_owned(),
            tipo,
            nombre: "Sintel".to_owned(),
            dato: String::new(),
            tambien: None,
        };
        b.ficha = Some(Arc::new(Ficha {
            nombre: "Sintel".to_owned(),
            lecturas: vec![lectura(otra), lectura(Tipo::Pelicula)],
            ..Ficha::default()
        }));
        s
    };
    // De un libro que existe no se sabe aún que no lo haya: elegir la película sería dar por hecho.
    let mut s = con_lenta("sintel", "sintel", Tipo::Libro);
    assert!(!concluir(&mut s), "aún puede llegar el libro");
    s.busqueda.as_mut().expect("hay").esperada = true;
    assert!(concluir(&mut s));
    assert!(pregunta_cual(ultimo(&s)));
    // Un juego que no ha salido por ningún lado no merece la pregunta.
    let mut s = con_lenta("sintel", "sintel", Tipo::Juego);
    s.busqueda.as_mut().expect("hay").esperada = true;
    assert!(concluir(&mut s));
    assert!(ultimo(&s).veredicto.is_some() && !pregunta_cual(ultimo(&s)));

    let mut s = con_lenta("sintel 2", "sintel 2", Tipo::Libro);
    s.busqueda.as_mut().expect("hay").esperada = true;
    assert!(concluir(&mut s));
    let b = s.busqueda.as_ref().expect("hay");
    assert!(b.rondas.en_marcha() && b.dictamen.is_none());
    rondas::recibir(&mut s, 1, rondas::Noticia::Fin);
    s.asegurar_resultados();
    assert!(
        !concluir(&mut s),
        "para decir que no está, se espera a todas"
    );
}

#[test]
fn se_dice_por_que_no_esta_y_con_que_mas_se_ha_probado() {
    let mut s = contestada(
        "la película las crónicas de zarbulón",
        "zarbulón",
        Vec::new(),
    );
    s.busqueda.as_mut().expect("hay").no_consta = true;
    concluir(&mut s);
    let suyos = ["The Zarbulon Chronicles", "Zarbulon Saga"].map(str::to_owned);
    s.busqueda.as_mut().expect("hay").nombres.extend(suyos);
    for nombre in [
        "Zarbulon",
        "The Zarbulon Chronicles",
        "zarbulones",
        "Zarbulon Saga",
    ] {
        let va = rondas::Noticia::Va(nombre.to_owned());
        rondas::recibir(&mut s, 1, va);
    }
    rondas::recibir(&mut s, 1, rondas::Noticia::Fin);
    s.asegurar_resultados();
    assert!(concluir(&mut s));
    let texto = &ultimo(&s).texto;
    assert!(texto.contains("Wikidata"), "{texto}");
    assert!(
        texto.contains("«The Zarbulon Chronicles» y «Zarbulon Saga»"),
        "solo dos, y no lo mismo sin tildes: {texto}"
    );
    assert!(
        !texto.contains("zarbulones"),
        "eso no es un nombre: {texto}"
    );
}

/// «He mirado en 5 fuentes. 16 de 17 no han respondido»: la que se pregunta a fondo y no contesta no se ha mirado.
#[test]
fn las_que_se_han_mirado_y_las_que_faltan_suman_las_que_hay() {
    use SourceKind as F;
    let caida = || Respuesta::Fallo(crate::consultor::CAIDA.to_owned());
    let mut s = contestada("quiero sintel 2", "sintel 2", Vec::new());
    let fuentes = [
        F::InternetArchive,
        F::PeerTube,
        F::WikimediaCommons,
        F::Nasa,
    ];
    let b = s.busqueda.as_mut().expect("hay");
    b.fuentes = fuentes.map(|f| (f, caida())).to_vec();
    b.fuentes.push((F::Kiwix, Respuesta::Esperando));
    b.rondas.contestaron.clear();
    // Una de las caídas contesta después, y otra que no estaba, también.
    let dice = |b: &Busqueda| {
        assert_eq!(b.contestadas() + b.fallidas() + 1, b.preguntadas());
        lo_mirado(b)
    };
    b.rondas.contestaron = vec![F::PeerTube];
    assert_eq!(
        dice(b),
        "He mirado en PeerTube. 4 de 5 fuentes no han respondido."
    );
    b.rondas.contestaron.push(F::Gutenberg);
    let dicho = dice(b);
    assert!(
        dicho.ends_with("4 de 6 fuentes no han respondido.") && dicho.contains(" y "),
        "{dicho}"
    );
}

/// En los tres idiomas: sin ninguna respuesta no se dice «no he encontrado», y se ofrece repetir.
#[test]
fn si_no_contesta_ninguna_no_se_dice_que_no_esta() {
    use undaload_idioma::Idioma;
    for (idioma, dice, no_dice) in [
        (
            Idioma::Espanol,
            "No ha contestado ninguna fuente",
            "No he encontrado",
        ),
        (Idioma::Ingles, "No source has answered", "couldn't find"),
        (Idioma::Chino, "没有任何来源回应", "没有找到"),
    ] {
        undaload_idioma::poner_en_este_hilo(idioma);
        let mut s = contestada("quiero sintel 2", "sintel 2", Vec::new());
        let caida = Respuesta::Fallo(crate::consultor::CAIDA.to_owned());
        s.busqueda.as_mut().expect("hay").fuentes[0].1 = caida;
        concluir(&mut s);
        rondas::recibir(&mut s, 1, rondas::Noticia::Fin);
        s.asegurar_resultados();
        assert!(concluir(&mut s));
        let m = ultimo(&s);
        assert!(
            m.texto.contains(dice) && !m.texto.replace('’', "'").contains(no_dice),
            "{}",
            m.texto
        );
        assert!(
            m.texto.contains("sintel 2") && !m.texto.contains("Wikidata"),
            "{}",
            m.texto
        );
        assert_eq!(m.opciones.len(), 1);
        assert!(m.opciones[0].contains("sintel 2"), "{:?}", m.opciones);
    }
    undaload_idioma::poner_en_este_hilo(Idioma::Espanol);
}

#[test]
fn la_medida_de_un_modelo_es_parte_de_su_nombre() {
    let nombre = |consulta: &str, dicho: &str| {
        let mut plan = plan_de(consulta);
        plan.category = assistant::Category::AiModels;
        pedido(&plan, dicho).nombre
    };
    assert_eq!(nombre("phi 4", "el phi 4 de 900b en gguf"), "phi 4 900b");
    assert_eq!(
        nombre("DeepSeek R1 8B", "下载 DeepSeek R1 蒸馏版 8B 的 GGUF"),
        "DeepSeek R1 8B"
    );
    assert_eq!(nombre("qwen3", "qwen3 que no pase de 10 gigas"), "qwen3");
    let p = pedido(&plan_de("0 AD play 5"), "0 ad para la play 5");
    assert_eq!(p.nombre, "0 AD");
}
