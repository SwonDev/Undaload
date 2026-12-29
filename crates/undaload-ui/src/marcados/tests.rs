use super::*;
use rune::{App, Env, Mods, Runtime};

fn asentar(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        rt.frame(0.0);
        rt.settle_all();
    }
}

fn escena(nombre: &str) -> Runtime<State> {
    let app = App::new(crate::app_spec_aislada());
    let mut rt = app.headless_runtime((1120.0, 760.0), Env::new(true, 1.0));
    let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == nombre);
    escena.expect("escena").1(&mut rt.state);
    let primera = rt.state.grupos.first().map(|g| g.clave.clone());
    if let Some(primera) = primera.filter(|p| rt.state.obras_abiertas.contains(p)) {
        rt.state.alternar_obra(&primera);
    }
    asentar(&mut rt);
    rt
}

fn claves(s: &State) -> Vec<String> {
    renglones(s).into_iter().map(|(clave, _)| clave).collect()
}

fn hay(rt: &Runtime<State>, clave: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(clave) && !e.exiting)
}

fn tecla_en(rt: &mut Runtime<State>, clave: &str, key: Key, mods: Mods) {
    let clave = clave.to_owned();
    rt.update(move |s, tx| {
        tecla(s, &clave, &KeyEvent { key, mods }, tx);
    });
    asentar(rt);
}

/// Con uno marcado no sale nada nuevo; con dos, la barra. Y al soltarlos no queda ni rastro.
#[test]
fn hasta_que_no_hay_dos_no_sale_nada() {
    let mut rt = escena("resultados");
    let suyas = claves(&rt.state);
    assert!(!hay(&rt, "barra-de-elegidas") && !hay(&rt, "casilla"));
    tocar(&mut rt.state, &suyas[0], Toque::Suma);
    asentar(&mut rt);
    assert!(!hay(&rt, "barra-de-elegidas") && !hay(&rt, "casilla"));
    tocar(&mut rt.state, &suyas[2], Toque::Suma);
    asentar(&mut rt);
    assert!(hay(&rt, "barra-de-elegidas") && hay(&rt, "casilla"));
    assert!(hay(&rt, "descargar-marcados") && hay(&rt, "copiar-marcados"));
    // En «cine mudo» no hay ninguna serie que seguir.
    assert!(!hay(&rt, "seguir-marcados"));
    assert!(soltar(&mut rt.state));
    asentar(&mut rt);
    assert!(!hay(&rt, "barra-de-elegidas") && !hay(&rt, "casilla"));
}

#[test]
fn con_mayusculas_se_marca_el_tramo_y_se_encoge_al_volver() {
    let mut rt = escena("resultados");
    let suyas = claves(&rt.state);
    let s = &mut rt.state;
    tocar(s, &suyas[1], Toque::Suma);
    tocar(s, &suyas[4], Toque::Hasta);
    assert_eq!(s.marcados.cuantos(), 4);
    tocar(s, &suyas[2], Toque::Hasta);
    assert_eq!(s.marcados.cuantos(), 2);
    assert!(s.marcados.tiene(&suyas[1]) && s.marcados.tiene(&suyas[2]));
}

/// Una obra desplegada y sus copias son lo mismo: se bajaría varias veces.
#[test]
fn todos_no_cuenta_las_copias_de_lo_que_ya_esta() {
    let mut rt = escena("resultados");
    let obra = rt
        .state
        .grupos
        .iter()
        .find(|g| g.copias.len() > 1)
        .expect("una con copias")
        .clave
        .clone();
    let cuantas = claves(&rt.state).len();
    rt.state.alternar_obra(&obra);
    assert!(claves(&rt.state).len() > cuantas);
    rt.update(|s, tx| {
        let ev = KeyEvent {
            key: Key::Command('a'),
            mods: Mods::CMD,
        };
        assert!(atajos(s, &ev, tx) || tx.text_focused());
    });
    let todos = sin_sus_copias(&renglones(&rt.state)).count();
    assert_eq!(todos, cuantas);
}

#[test]
fn con_el_teclado_se_estira_se_marca_uno_y_se_suelta() {
    let mut rt = escena("resultados");
    let suyas = claves(&rt.state);
    tecla_en(&mut rt, &suyas[0], Key::Down, Mods::SHIFT);
    tecla_en(&mut rt, &suyas[1], Key::Down, Mods::SHIFT);
    assert_eq!(rt.state.marcados.cuantos(), 3);
    assert_eq!(rt.state.fila_activa.as_deref(), Some(&*suyas[2]));
    tecla_en(&mut rt, &suyas[1], Key::Text(" ".into()), Mods::CMD);
    assert!(!rt.state.marcados.tiene(&suyas[1]));
    rt.update(|s, tx| {
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(atajos(s, &escape, tx), "Escape los suelta");
        assert!(!atajos(s, &escape, tx), "y sin ninguno es de quien venga");
    });
    assert!(!rt.state.marcados.hay());
}

/// Lo que se deja de ver se suelta: no se puede bajar algo que ya no está a la vista.
#[test]
fn lo_que_ya_no_se_ve_no_sigue_marcado() {
    let mut rt = escena("resultados");
    let obra = rt.state.grupos.iter().find(|g| g.copias.len() > 1);
    let obra = obra.expect("una con copias").clave.clone();
    rt.state.alternar_obra(&obra);
    let copias: Vec<String> = renglones(&rt.state)
        .into_iter()
        .filter(|(_, linea)| matches!(linea, Linea::Copia(..)))
        .map(|(clave, _)| clave)
        .collect();
    for clave in &copias {
        tocar(&mut rt.state, clave, Toque::Suma);
    }
    assert!(rt.state.marcados.varios());
    rt.state.alternar_obra(&obra);
    assert!(!rt.state.marcados.hay());
}

/// Se copian en el orden en que se ven, uno por renglón.
#[test]
fn los_enlaces_salen_en_el_orden_de_la_lista() {
    let mut rt = escena("resultados");
    let suyas = claves(&rt.state);
    for i in [2, 0] {
        tocar(&mut rt.state, &suyas[i], Toque::Suma);
    }
    let suyos: Vec<String> = marcados(&rt.state).iter().map(|r| r.clave()).collect();
    let de = |i: usize| de_linea(&rt.state, renglones(&rt.state)[i].1)[0].clave();
    assert_eq!(suyos, [de(0), de(2)]);
}

/// Al ordenar cambian de sitio las filas y no lo marcado: se baja la misma copia que se marcó. En la 0.66.1, dos marcados
/// pasaban de 15,4 a 41,9 GB con solo pulsar «Fecha», porque la obra volvía a elegir cuál enseña.
#[test]
fn al_ordenar_de_otra_manera_siguen_marcados_los_mismos() {
    let suyos = |s: &State| {
        let mut suyos: Vec<String> = marcados(s).iter().map(|r| r.clave()).collect();
        suyos.sort();
        suyos
    };
    let mut rt = escena("resultados");
    let antes = claves(&rt.state);
    for i in [0, 2] {
        tocar(&mut rt.state, &antes[i], Toque::Suma);
    }
    let marcadas = suyos(&rt.state);
    assert_eq!(marcadas.len(), 2);
    let mut se_ha_movido = false;
    for columna in ["columna-Fecha", "columna-Tamaño", "columna-Tamaño"] {
        rt.click(columna);
        asentar(&mut rt);
        se_ha_movido |= claves(&rt.state) != antes;
        assert_eq!(suyos(&rt.state), marcadas, "por {columna}");
    }
    assert!(se_ha_movido, "ninguna columna ha cambiado el orden");
}
