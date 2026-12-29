use rune::Mods;

use super::*;

const VENTANA: [f32; 4] = [0.0, 0.0, 1120.0, 740.0];

fn letra() -> Letra {
    Letra {
        linea: TextStyle::new(13.0, 400.0),
        fuerte: TextStyle::new(13.0, 500.0),
        porque: TextStyle::new(11.0, 400.0),
        escala: 1.0,
    }
}

fn dos() -> Hoja {
    let mut clasificar = Linea::nueva("clasificar", "Clasificar");
    clasificar.dentro = Some(Hoja::de(vec![
        Linea::nueva("coleccion", "Añadir a una colección…"),
        Linea::nueva("etiquetas", "Etiquetas…"),
        Linea::nueva("obra", "Decir qué es…"),
    ]));
    let mut enviar = Linea::nueva("enviar", "Enviar…");
    enviar.no = Some("falta analizarla".into());
    Hoja::con_grupos(vec![
        vec![
            Linea::nueva("ver", "Ver"),
            Linea::nueva("mirar", "Vista rápida"),
        ],
        vec![Linea::nueva("nombre", "Cambiar el nombre…"), clasificar],
        vec![enviar, Linea::nueva("papelera", "Mover a la Papelera")],
    ])
}

fn abierto(en: [f32; 2]) -> Abierto {
    let a = Abierto::en(dos(), None, [en[0], en[1], 0.0, 0.0], 0.0);
    pintar(&a);
    a
}

/// Lo que hace la vista en cada fotograma.
fn pintar(a: &Abierto) {
    let cajas = a.colocar(VENTANA, &letra());
    a.cajas.replace(cajas);
}

fn medio(a: &Abierto, nivel: usize, i: usize) -> [f32; 2] {
    let caja = a.cajas.borrow()[nivel].clone();
    let [de, alto] = caja.lineas[i];
    [
        caja.sitio[0] + caja.sitio[2] / 2.0,
        caja.sitio[1] - caja.corre + de + alto / 2.0,
    ]
}

fn pulsa(a: &mut Abierto, tecla: Key) -> Pide {
    let que = a.tecla(&KeyEvent::from(tecla), 10.0);
    pintar(a);
    que
}

fn senalada(a: &Abierto) -> Option<String> {
    a.linea_en(a.dentro).map(|l| l.id.clone())
}

#[test]
fn las_flechas_se_saltan_lo_que_no_se_puede_y_dan_la_vuelta() {
    let mut a = abierto([100.0, 100.0]);
    let mut por = Vec::new();
    for _ in 0..6 {
        pulsa(&mut a, Key::Down);
        por.extend(senalada(&a));
    }
    assert_eq!(
        por,
        ["ver", "mirar", "nombre", "clasificar", "papelera", "ver"]
    );
    pulsa(&mut a, Key::Up);
    assert_eq!(senalada(&a).as_deref(), Some("papelera"));
    assert_eq!(pulsa(&mut a, Key::Enter), Pide::Elegir("papelera".into()));
}

#[test]
fn escape_cierra_uno_y_las_flechas_entran_y_salen() {
    let mut a = abierto([100.0, 100.0]);
    for _ in 0..4 {
        pulsa(&mut a, Key::Down);
    }
    // Con las flechas no se abre solo.
    assert_eq!(a.hojas().len(), 1);
    pulsa(&mut a, Key::Right);
    assert_eq!(
        (a.hojas().len(), senalada(&a).as_deref()),
        (2, Some("coleccion"))
    );
    assert_eq!(pulsa(&mut a, Key::Escape), Pide::Nada);
    assert_eq!(
        (a.hojas().len(), senalada(&a).as_deref()),
        (1, Some("clasificar"))
    );
    assert_eq!(pulsa(&mut a, Key::Enter), Pide::Nada);
    pulsa(&mut a, Key::Down);
    assert_eq!(pulsa(&mut a, Key::Enter), Pide::Elegir("etiquetas".into()));
    pulsa(&mut a, Key::Left);
    assert_eq!(pulsa(&mut a, Key::Escape), Pide::Cerrar);
}

#[test]
fn las_primeras_letras_llevan_a_la_suya_sin_mirar_tildes() {
    let mut a = abierto([100.0, 100.0]);
    let escribe = |a: &mut Abierto, t: &str, cuando: f64| {
        a.tecla(&KeyEvent::from(Key::Text(t.into())), cuando);
        pintar(a);
        senalada(a)
    };
    assert_eq!(escribe(&mut a, "c", 1.0).as_deref(), Some("nombre"));
    assert_eq!(escribe(&mut a, "l", 1.2).as_deref(), Some("clasificar"));
    // Pasado un rato, es otra palabra.
    assert_eq!(escribe(&mut a, "V", 5.0).as_deref(), Some("ver"));
    assert_eq!(escribe(&mut a, "i", 5.1).as_deref(), Some("mirar"));
    // El espacio es una letra más mientras se escribe, y acepta si no.
    assert_eq!(
        a.tecla(&KeyEvent::from(Key::Text(" ".into())), 5.2),
        Pide::Nada
    );
    assert_eq!(
        a.tecla(&KeyEvent::from(Key::Text(" ".into())), 9.0),
        Pide::Elegir("mirar".into())
    );
    // Lo que no se puede tampoco se encuentra escribiendo.
    assert_ne!(escribe(&mut a, "e", 20.0).as_deref(), Some("enviar"));
}

#[test]
fn ninguna_tecla_se_escapa_con_el_menu_abierto() {
    let mut a = abierto([100.0, 100.0]);
    let con_cmd = KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(a.tecla(&con_cmd, 1.0), Pide::Nada);
    assert_eq!(senalada(&a), None);
}

#[test]
fn ir_en_diagonal_a_lo_abierto_no_lo_cierra_y_pararse_si() {
    let mut a = abierto([100.0, 100.0]);
    let sobre = medio(&a, 0, 3);
    a.mover(sobre, 1.0);
    pintar(&a);
    assert_eq!(
        a.hojas().len(),
        2,
        "lo que tiene dentro se abre al señalarlo"
    );
    // Hacia la última de dentro se pasa por encima de «Mover a la Papelera».
    let destino = medio(&a, 1, 2);
    let paso = |n: f32| [0, 1].map(|i| sobre[i] + (destino[i] - sobre[i]) * n);
    a.mover(paso(0.3), 1.0);
    pintar(&a);
    assert_eq!(a.hojas().len(), 2, "de camino no se cierra");
    // Parado encima de otra, se queda en ella.
    let otra = medio(&a, 0, 5);
    a.mover([otra[0] + 20.0, otra[1]], 1.0);
    let quieto = a.luego.is_some();
    assert!(!quieto || a.latir(1.5));
    pintar(&a);
    assert_eq!(a.hojas().len(), 1);
    assert_eq!(senalada(&a).as_deref(), Some("papelera"));
}

#[test]
fn volver_atras_lo_cierra_en_el_acto() {
    let mut a = abierto([400.0, 100.0]);
    a.mover(medio(&a, 0, 3), 1.0);
    pintar(&a);
    let [x, y] = medio(&a, 0, 0);
    a.mover([x - 60.0, y], 1.0);
    assert_eq!(a.hojas().len(), 1);
    assert_eq!(senalada(&a).as_deref(), Some("ver"));
}

#[test]
fn apretar_arrastrar_y_soltar_elige_y_un_clic_lo_deja_abierto() {
    let mut a = abierto([100.0, 100.0]);
    a.apretar([100.0, 100.0]);
    assert_eq!(a.soltar([101.0, 101.0], 0.1), Pide::Nada, "ha sido un clic");
    assert_eq!(
        a.soltar(medio(&a, 0, 0), 0.6),
        Pide::Nada,
        "ya se había soltado"
    );

    a.apretar([100.0, 100.0]);
    let sobre = medio(&a, 0, 1);
    a.mover(sobre, 1.0);
    assert_eq!(a.soltar(sobre, 0.6), Pide::Elegir("mirar".into()));

    // Soltar fuera lo cierra; sobre lo apagado o una raya, no hace nada.
    a.apretar([100.0, 100.0]);
    assert_eq!(a.soltar([900.0, 600.0], 0.6), Pide::Cerrar);
    a.apretar([100.0, 100.0]);
    assert_eq!(a.soltar(medio(&a, 0, 4), 0.6), Pide::Nada);
}

#[test]
fn se_da_la_vuelta_en_los_bordes_y_no_se_sale() {
    for en in [
        [2.0, 2.0],
        [1118.0, 2.0],
        [2.0, 738.0],
        [1118.0, 738.0],
        [560.0, 370.0],
    ] {
        let mut a = abierto(en);
        a.mover(medio(&a, 0, 3), 1.0);
        pintar(&a);
        let cajas = a.cajas.borrow();
        assert_eq!(cajas.len(), 2);
        for c in cajas.iter() {
            let [x, y, w, h] = c.sitio;
            assert!(x >= 8.0 && y >= 8.0, "{en:?}: {c:?}");
            assert!(x + w <= 1112.0 && y + h <= 732.0, "{en:?}: {c:?}");
        }
        // Lo de al lado no tapa lo que lo abre.
        let (de, al) = (cajas[0].sitio, cajas[1].sitio);
        assert!(al[0] >= de[0] + de[2] - 5.0 || al[0] + al[2] <= de[0] + 5.0);
    }
}

#[test]
fn el_que_no_cabe_se_corre_y_lo_senalado_se_ve() {
    let muchas = (0..60)
        .map(|i| Linea::nueva(format!("l{i}"), format!("Capítulo {i}")))
        .collect();
    let mut a = Abierto::en(Hoja::de(muchas), None, [300.0, 300.0, 0.0, 0.0], 0.0);
    pintar(&a);
    assert!(!a.cabe_en([1120.0, 740.0], &letra()));
    for _ in 0..40 {
        pulsa(&mut a, Key::Down);
        let i = a.senalada(0).expect("alguna");
        let caja = a.cajas.borrow()[0].clone();
        let [de, alto] = caja.lineas[i];
        assert!(de - caja.corre >= 0.0 && de + alto - caja.corre <= caja.sitio[3]);
    }
    pulsa(&mut a, Key::Home);
    assert_eq!(a.cajas.borrow()[0].corre, 0.0);
    a.rodar(0, -200.0);
    pintar(&a);
    assert_eq!(a.cajas.borrow()[0].corre, 200.0);
}

#[test]
fn un_boton_apretado_se_abre_debajo_de_el() {
    let a = Abierto::en(dos(), None, [900.0, 40.0, 30.0, 28.0], 0.0);
    pintar(&a);
    let [_, y, ..] = a.cajas.borrow()[0].sitio;
    assert_eq!(y, 72.0);
}

#[test]
fn en_estrecho_lo_que_se_abre_deja_ver_su_linea() {
    let a = &mut Abierto::en(dos(), None, [20.0, 60.0, 0.0, 0.0], 0.0);
    let marco = [0.0, 0.0, 300.0, 780.0];
    a.senalar(0, Some(3));
    let cajas = a.colocar(marco, &letra());
    let [de, alto] = cajas[0].lineas[3];
    assert_eq!(cajas[1].sitio[1], (cajas[0].sitio[1] + de + alto).round());
}
