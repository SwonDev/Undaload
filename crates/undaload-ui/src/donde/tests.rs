use super::*;
use rune::{App, Env, Key, KeyEvent, Mods, Runtime};

fn escena(nombre: &str, ancho: f32) -> Runtime<State> {
    let app = App::new(crate::app_spec_aislada());
    let mut rt = app.headless_runtime((ancho, 740.0), Env::new(true, 1.0));
    let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == nombre);
    escena.expect("escena").1(&mut rt.state);
    asentar(&mut rt);
    rt
}

fn asentar(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.frame(0.1);
        rt.settle_all();
    }
}

fn bajar(rt: &mut Runtime<State>, ancho: f32) {
    for _ in 0..6 {
        rt.wheel(ancho * 0.6, 500.0, -120.0);
        rt.frame(0.02);
    }
    asentar(rt);
}

/// A qué altura está de verdad una lista: lo dice lo de dentro, no lo apuntado. Nada si no se ve.
fn si_se_ve(rt: &Runtime<State>, clave: &str) -> Option<f32> {
    let elementos = rt.elements();
    let lista = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some(clave) && !e.exiting)?;
    let dentro = format!("{}/", lista.path);
    let suyo = elementos.iter().find(|e| e.path.starts_with(&dentro))?;
    Some(suyo.scrolled[1].abs())
}

fn altura(rt: &Runtime<State>, clave: &str) -> f32 {
    si_se_ve(rt, clave).unwrap_or_else(|| panic!("no está «{clave}»"))
}

fn cmd(rt: &mut Runtime<State>, letra: char) {
    rt.key(KeyEvent {
        key: Key::Command(letra),
        mods: Mods::CMD,
    });
    asentar(rt);
}

#[test]
fn cada_seccion_se_encuentra_como_se_dejo() {
    let mut rt = escena("carga-resultados", 1120.0);
    bajar(&mut rt, 1120.0);
    let iba = altura(&rt, "resultados");
    assert!(iba > 300.0, "ha bajado: {iba}");
    rt.click("seccion-Descargas");
    asentar(&mut rt);
    assert_eq!(
        altura(&rt, "lista-descargas"),
        0.0,
        "a la que no se ha ido, arriba"
    );
    bajar(&mut rt, 1120.0);
    let otra = altura(&rt, "lista-descargas");
    assert!(otra > 300.0);
    rt.click("seccion-Buscar");
    asentar(&mut rt);
    assert_eq!(altura(&rt, "resultados"), iba);
    rt.click("seccion-Descargas");
    asentar(&mut rt);
    assert_eq!(altura(&rt, "lista-descargas"), otra);
}

/// En estrecho la ficha ocupa el sitio de la lista: al cerrarla se sigue por donde se iba.
#[test]
fn en_estrecho_la_ficha_no_pierde_la_lista() {
    let mut rt = escena("carga-resultados", 390.0);
    bajar(&mut rt, 390.0);
    let iba = altura(&rt, "resultados");
    assert!(iba > 300.0);
    rt.state.abierto = rt.state.resultados.get(20).cloned();
    asentar(&mut rt);
    assert!(si_se_ve(&rt, "resultados").is_none(), "solo se ve la ficha");
    rt.state.abierto = None;
    asentar(&mut rt);
    assert_eq!(altura(&rt, "resultados"), iba);
}

/// Cada apartado de la Biblioteca lleva su altura, y uno nuevo empieza arriba.
#[test]
fn cada_apartado_de_la_biblioteca_lleva_la_suya() {
    let mut rt = escena("biblioteca-diez-mil", 1120.0);
    let lista = crate::vista::LISTA_BIBLIOTECA;
    bajar(&mut rt, 1120.0);
    let iba = altura(&rt, lista);
    assert!(iba > 300.0);
    let clase = rt.state.biblioteca.cuentas.clases.keys().next().copied();
    biblioteca::ir(&mut rt.state, Sitio::Clase(clase.expect("una clase")));
    esperar_la_lista(&mut rt);
    assert_eq!(altura(&rt, lista), 0.0);
    biblioteca::ir(&mut rt.state, Sitio::Todo);
    esperar_la_lista(&mut rt);
    assert_eq!(altura(&rt, lista), iba);
}

/// La Biblioteca se abre por el último apartado en el que se estuvo, también al volver a abrir la app. Sin nada dentro ya,
/// o la primera vez, por todo.
#[test]
fn la_biblioteca_se_abre_por_donde_se_dejo() {
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    let sitio = |rt: &Runtime<State>| rt.state.biblioteca.sitio.clone();
    let ir_y_volver = |rt: &mut Runtime<State>| {
        rt.click("seccion-Buscar");
        asentar(rt);
        rt.click("seccion-Biblioteca");
        asentar(rt);
    };
    rt.state.preferencias.biblioteca.ultimo = String::new();
    ir_y_volver(&mut rt);
    assert_eq!(sitio(&rt), Sitio::Todo, "la primera vez");

    biblioteca::ir(&mut rt.state, Sitio::Favoritos);
    ir_y_volver(&mut rt);
    assert_eq!(sitio(&rt), Sitio::Favoritos);
    // Desde un apartado, la misma fila sigue llevando a todo.
    rt.click("seccion-Biblioteca");
    asentar(&mut rt);
    assert_eq!(sitio(&rt), Sitio::Todo);

    // El de adultos no se apunta.
    biblioteca::ir(&mut rt.state, Sitio::Favoritos);
    biblioteca::ir(&mut rt.state, Sitio::Adultos);
    assert_eq!(rt.state.preferencias.biblioteca.ultimo, "favoritos");

    // Al abrir la app otra vez solo queda lo que hay en los ajustes.
    rt.state.pantalla = Pantalla::Buscar;
    rt.state.biblioteca.sitio = Sitio::Todo;
    biblioteca::abrir(&mut rt.state);
    assert_eq!(sitio(&rt), Sitio::Favoritos);

    for vacio in ["coleccion-987654", "adultos", "no-existe"] {
        rt.state.preferencias.biblioteca.ultimo = vacio.to_owned();
        ir_y_volver(&mut rt);
        assert_eq!(sitio(&rt), Sitio::Todo, "{vacio}");
    }
}

/// La lista se calcula aparte.
fn esperar_la_lista(rt: &mut Runtime<State>) {
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        asentar(rt);
        // Con muchas cosas se calcula aparte: hasta que llega se sigue viendo lo de antes.
        if !rt.state.biblioteca.sucia && !rt.state.biblioteca.calculando() {
            break;
        }
        assert!(std::time::Instant::now() < limite, "no acaba de calcularse");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    asentar(rt);
}

/// Lo recién añadido va arriba: es lo que se viene a ver.
#[test]
fn con_algo_recien_anadido_descargas_empieza_arriba() {
    let mut rt = escena("carga-descargas", 1120.0);
    rt.click("seccion-Descargas");
    asentar(&mut rt);
    bajar(&mut rt, 1120.0);
    assert!(altura(&rt, "lista-descargas") > 300.0);
    rt.click("seccion-Fuentes");
    asentar(&mut rt);
    rt.state.recien_pedidas.insert("una".to_owned());
    rt.click("seccion-Descargas");
    asentar(&mut rt);
    assert_eq!(altura(&rt, "lista-descargas"), 0.0);
}

/// Desde el lateral se va a una descarga concreta: se tiene que ver, esté donde esté en la lista.
#[test]
fn la_descarga_que_se_viene_a_ver_esta_a_la_vista() {
    let mut rt = escena("carga-resultados", 1120.0);
    let filas = crate::vista::descargas::en_orden(&rt.state);
    let id = filas[120].ids[0].clone();
    runtime::mirar(&mut rt.state, Some(id.clone()));
    rt.state.pantalla = Pantalla::Descargas;
    asentar(&mut rt);
    let clave = format!("descarga-{id}");
    let elementos = rt.elements();
    let suya = elementos
        .iter()
        .find(|e| e.key.as_deref() == Some(&clave))
        .expect("está puesta");
    assert!(
        suya.rect[1] > 60.0 && suya.rect[1] < 700.0,
        "{:?}",
        suya.rect
    );
}

/// Pulsar «Buscar» en Buscar sube, después enseña la portada, y ⌘[ devuelve lo encontrado tal como estaba.
#[test]
fn de_lo_encontrado_se_vuelve_a_la_portada_y_no_se_pierde() {
    let mut rt = escena("resultados", 1120.0);
    let (numero, cuantos) = (
        rt.state.busqueda.as_ref().map(|b| b.id),
        rt.state.resultados.len(),
    );
    let pendientes = |s: &State| s.busqueda.as_ref().map_or(0, Busqueda::pendientes);
    assert_eq!(pendientes(&rt.state), 0);
    rt.state.abierto = rt.state.resultados.first().cloned();
    asentar(&mut rt);
    rt.click("seccion-Buscar");
    asentar(&mut rt);
    assert!(rt.state.abierto.is_none(), "primero cierra la ficha");
    assert!(rt.state.busqueda.is_some());
    rt.click("seccion-Buscar");
    asentar(&mut rt);
    assert!(rt.state.busqueda.is_none(), "y después, la portada");
    assert!(rt.state.consulta.text.is_empty());
    rt.click("seccion-Buscar");
    asentar(&mut rt);
    assert!(rt.state.busqueda.is_none(), "en la portada no hace nada");
    // El cursor está en el buscador, y ⌘[ no es suyo.
    cmd(&mut rt, '[');
    assert_eq!(rt.state.busqueda.as_ref().map(|b| b.id), numero);
    assert_eq!(rt.state.resultados.len(), cuantos);
    assert_eq!(rt.state.consulta.text, "cine mudo");
    assert!(!rt.state.lineas.is_empty());
    cmd(&mut rt, ']');
    assert!(rt.state.busqueda.is_none(), "y ⌘] deshace la vuelta");
}

#[test]
fn atras_desanda_las_secciones_y_los_apartados() {
    let mut rt = escena("biblioteca-rejilla", 1120.0);
    biblioteca::ir(&mut rt.state, Sitio::Favoritos);
    asentar(&mut rt);
    rt.click("seccion-Fuentes");
    asentar(&mut rt);
    cmd(&mut rt, '[');
    assert_eq!(
        (rt.state.pantalla, &rt.state.biblioteca.sitio),
        (Pantalla::Biblioteca, &Sitio::Favoritos)
    );
    cmd(&mut rt, '[');
    assert_eq!(rt.state.biblioteca.sitio, Sitio::Todo);
    cmd(&mut rt, '[');
    assert_eq!(rt.state.biblioteca.sitio, Sitio::Todo, "no hay más");
    cmd(&mut rt, ']');
    cmd(&mut rt, ']');
    assert_eq!(rt.state.pantalla, Pantalla::Fuentes);
    // Ir a otro sitio por su cuenta olvida lo que quedaba por delante.
    cmd(&mut rt, '[');
    rt.click("seccion-Ajustes");
    asentar(&mut rt);
    cmd(&mut rt, ']');
    assert_eq!(rt.state.pantalla, Pantalla::Ajustes);
}

/// Con el candado echado, volver atrás no enseña lo que se ha tapado.
#[test]
fn el_candado_olvida_lo_que_se_podia_desandar() {
    let mut rt = escena("resultados", 1120.0);
    a_la_portada(&mut rt.state);
    asentar(&mut rt);
    crate::candado::cerrar(&mut rt.state);
    cmd(&mut rt, '[');
    assert!(rt.state.busqueda.is_none());
}

/// Mientras se está en la portada puede llegar cuánto se parece cada uno a lo buscado: la que se dejó no se queda a
/// medias.
#[test]
fn lo_que_llega_en_la_portada_es_de_la_que_se_dejo() {
    let mut rt = escena("resultados", 1120.0);
    let b = rt.state.busqueda.as_mut().expect("búsqueda");
    let id = b.id;
    b.afinando = true;
    let parecidos: HashMap<String, f32> = rt
        .state
        .resultados
        .iter()
        .zip(1_u8..)
        .map(|(r, n)| (r.clave(), f32::from(n)))
        .collect();
    a_la_portada(&mut rt.state);
    let llega = |id| runtime::Evento::Afinidad(id, parecidos.clone());
    runtime::aplicar(&mut rt.state, llega(id + 1));
    runtime::aplicar(&mut rt.state, llega(id));
    recuperar(&mut rt.state);
    let b = rt.state.busqueda.as_ref().expect("vuelve");
    assert!(!b.afinando);
    assert_eq!(b.afinidad, parecidos);
}

/// En estrecho, cambiar de apartado con una ficha abierta no le quita su altura a ninguno.
#[test]
fn en_estrecho_cada_apartado_sigue_con_la_suya() {
    let mut rt = escena("biblioteca-diez-mil", 390.0);
    let lista = crate::vista::LISTA_BIBLIOTECA;
    bajar(&mut rt, 390.0);
    let iba = altura(&rt, lista);
    assert!(iba > 300.0);
    let abrir = |s: &mut State| s.biblioteca.abierta = Some(s.biblioteca.entradas[0].clave.clone());
    abrir(&mut rt.state);
    asentar(&mut rt);
    assert!(si_se_ve(&rt, lista).is_none(), "la ficha ocupa su sitio");
    let clase = rt.state.biblioteca.cuentas.clases.keys().next().copied();
    biblioteca::ir(&mut rt.state, Sitio::Clase(clase.expect("una clase")));
    esperar_la_lista(&mut rt);
    assert_eq!(altura(&rt, lista), 0.0);
    abrir(&mut rt.state);
    asentar(&mut rt);
    biblioteca::ir(&mut rt.state, Sitio::Todo);
    esperar_la_lista(&mut rt);
    assert_eq!(altura(&rt, lista), iba);
}

/// Al volver a ver todas las fuentes se sigue por donde se iba.
#[test]
fn con_una_sola_fuente_la_lista_es_otra() {
    let mut rt = escena("carga-resultados", 1120.0);
    // Son cinco mil: se ordenan aparte.
    let llega = |rt: &mut Runtime<State>| {
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !rt.state.lista_al_dia() {
            assert!(std::time::Instant::now() < limite, "no acaba de ordenarse");
            rt.update(|_, tx| tx.request_poll());
            asentar(rt);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        asentar(rt);
    };
    rt.update(|s, _| {
        let todos = s.resultados.clone();
        s.busqueda.as_mut().expect("búsqueda").brutos = todos;
        s.reordenar();
    });
    llega(&mut rt);
    bajar(&mut rt, 1120.0);
    let iba = altura(&rt, "resultados");
    assert!(iba > 300.0);
    let fuente = rt.state.resultados[0].hit.source;
    for esperada in [0.0, iba] {
        rt.state.solo_de_fuente(fuente);
        assert!(!rt.state.lista_al_dia());
        llega(&mut rt);
        assert_eq!(altura(&rt, "resultados"), esperada);
    }
}
