use std::collections::HashMap;

use super::*;

fn material<'a>(
    escrito: &'a str,
    clase: Option<Category>,
    nombres: &[&str],
    autores: &[&str],
) -> Material<'a> {
    let propias = |t: &[&str]| t.iter().map(|x| (*x).to_owned()).collect();
    Material {
        escrito,
        clase,
        nombres: propias(nombres),
        autores: propias(autores),
        siguientes: Vec::new(),
        fuente: None,
    }
}

/// De «los datos del Banco Mundial» no se pregunta en ningún otro sitio, y a él sí, aunque lo escrito sea lo mismo.
#[test]
fn si_se_nombra_la_fuente_solo_se_le_pregunta_a_ella() {
    let mut m = material("población", Some(Category::Otros), &["Population"], &[]);
    m.fuente = Some(SourceKind::WorldBank);
    let plan = planear(&m);
    assert!(plan.iter().all(|p| p.fuente == SourceKind::WorldBank));
    assert_eq!(plan[0].texto, "población");
    assert_eq!(plan[1].texto, "Population");
}

#[test]
fn se_pregunta_por_los_otros_nombres_y_por_quien_la_hizo_sin_repetir_ni_pasarse() {
    let m = material(
        "La isla del tesoro",
        Some(Category::Libros),
        &[
            "Treasure Island",
            "La isla del tesoro",
            "金银岛",
            "L'Île au trésor",
            "Die Schatzinsel",
        ],
        &["Robert Louis Stevenson"],
    );
    let plan = planear(&m);
    assert!(plan.len() <= EN_TOTAL);
    let mut por_fuente: HashMap<_, usize> = HashMap::new();
    let mut vistas = std::collections::HashSet::new();
    for p in &plan {
        *por_fuente.entry(p.fuente).or_default() += 1;
        assert!(
            vistas.insert((p.fuente, p.texto.clone())),
            "repetida: {p:?}"
        );
        assert_ne!(p.texto, "La isla del tesoro", "eso ya se ha preguntado");
    }
    assert!(
        por_fuente.values().all(|n| *n <= POR_FUENTE),
        "{por_fuente:?}"
    );
    // El primer nombre, a todas antes que el segundo a ninguna.
    let primeras = abiertas(m.clase).len();
    assert!(
        plan[..primeras]
            .iter()
            .all(|p| p.texto == "Treasure Island")
    );
    assert!(plan.iter().any(|p| p.texto == "Robert Louis Stevenson"));
}

/// Lo que está en pausa no se pregunta tampoco por este camino.
#[test]
fn a_las_que_estan_en_pausa_no_se_les_pregunta() {
    for clase in Category::ALL.into_iter().map(Some).chain([None]) {
        for (fuente, _) in *crate::consultor::NO_DISPONIBLES {
            assert!(!abiertas(clase).contains(&fuente), "{clase:?}: {fuente:?}");
        }
    }
}

#[test]
fn cada_nombre_pasa_por_el_mismo_filtro_que_lo_que_se_escribe() {
    // Una búsqueda corriente no se convierte en una de adultos por cómo se llame en otro idioma.
    assert!(!vale(
        "porno para principiantes",
        Some(Category::Movies),
        "una película"
    ));
    assert!(vale(
        "Treasure Island",
        Some(Category::Libros),
        "La isla del tesoro"
    ));
    assert!(!vale("  ", None, "x"));
    // Lo vetado al escribirlo lo está venga de donde venga, y no llega a ninguna fuente.
    let vetada = consultor::vetada_de_muestra();
    let vetada = vetada.as_str();
    assert!(rank::consulta_vetada(vetada, None));
    let m = material(
        "una película",
        Some(Category::Movies),
        &[vetada, "Otra"],
        &[vetada],
    );
    let plan = planear(&m);
    assert!(!plan.is_empty() && plan.iter().all(|p| p.texto != vetada));
}

fn buscando(texto: &str, clase: Category) -> State {
    State {
        busqueda: Some(Busqueda {
            id: 7,
            texto: texto.to_owned(),
            categoria: Some(clase),
            ..Busqueda::default()
        }),
        ..State::default()
    }
}

#[test]
fn se_ve_por_donde_va_y_se_puede_parar() {
    let mut s = buscando("la isla del tesoro", Category::Libros);
    assert!(puede(&s));
    assert!(empezar(&mut s, true));
    assert!(!puede(&s), "no se empieza dos veces");
    recibir(&mut s, 7, Noticia::Plan(4));
    // Una manera de escribirlo que se prueba por si acaso no se enseña.
    recibir(&mut s, 7, Noticia::Va("la isla del tesoros".to_owned()));
    let b = s.busqueda.as_mut().expect("hay");
    assert!(b.rondas.nombres.is_empty());
    assert_eq!(b.rondas.ahora, "la isla del tesoro");
    b.nombres.push("Treasure Island".to_owned());
    recibir(&mut s, 7, Noticia::Va("Treasure Island".to_owned()));
    recibir(&mut s, 7, Noticia::Hecha);
    let b = s.busqueda.as_ref().expect("hay");
    assert_eq!(
        b.rondas.frase(),
        "Busco más a fondo · 1 de 4 · «Treasure Island»"
    );
    // Lo de otra búsqueda no cuenta.
    recibir(&mut s, 8, Noticia::Fin);
    assert!(s.busqueda.as_ref().is_some_and(|b| b.rondas.en_marcha()));
    parar(&mut s);
    recibir(&mut s, 7, Noticia::Hecha);
    let b = s.busqueda.as_ref().expect("hay");
    assert_eq!((b.rondas.marcha, b.rondas.hechas), (Marcha::Parada, 1));
}

#[test]
fn lo_de_adultos_no_se_busca_a_fondo() {
    assert!(!puede(&buscando("massage", Category::Adult)));
    assert!(!empezar(&mut buscando("massage", Category::Adult), true));
}

#[test]
fn pedir_la_obra_de_la_que_sale_cambia_lo_que_se_compara() {
    let mut s = buscando("nosferatu", Category::Libros);
    if let Some(b) = &mut s.busqueda {
        b.pedido = Some(Arc::new(crate::encontrar::PedidoDicho {
            nombre: "Nosferatu".to_owned(),
            ..Default::default()
        }));
        b.rondas = Rondas::de_muestra(Marcha::EnMarcha, 0, 0, "");
    }
    let obra = |n: &str, a: &str| parientes::Obra {
        nombres: vec![n.to_owned()],
        autores: vec![a.to_owned()],
    };
    recibir(
        &mut s,
        7,
        Noticia::Parientes(Box::new(Parientes {
            suya: obra("Nosferatu", "F. W. Murnau"),
            origen: Some(obra("Drácula", "Bram Stoker")),
        })),
    );
    let p = s
        .busqueda
        .as_ref()
        .and_then(|b| b.pedido.clone())
        .expect("hay pedido");
    assert_eq!(
        (p.nombre.as_str(), p.de.as_deref()),
        ("Drácula", Some("Nosferatu"))
    );
    assert_eq!(p.autores, ["Bram Stoker"]);
}
