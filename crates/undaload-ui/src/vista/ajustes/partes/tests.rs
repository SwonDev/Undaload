use std::fmt::Write as _;

use rune::{ElementInfo, Env, Runtime};

use super::super::CUERPO;
use super::*;

const FOTOGRAMA: f64 = 1.0 / 60.0;

fn abierta(nombre: &str, ancho: f32, letra: f32) -> Runtime<State> {
    let alto = if ancho < 700.0 { 780.0 } else { 740.0 };
    let mut rt = crate::con_ganchos(rune::App::new(crate::app_spec_aislada()))
        .headless_runtime((ancho, alto), Env::new(true, 1.0));
    rt.set_system_text_scale(letra);
    let (_, preparar) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("escena");
    rt.update(|s, tx| {
        preparar(s);
        tx.instant();
    });
    for _ in 0..40 {
        rt.frame(FOTOGRAMA);
    }
    rt
}

fn entrar(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
    rt.frame(FOTOGRAMA);
}

fn con_clave(rt: &Runtime<State>, clave: &str) -> Option<ElementInfo> {
    let mut todos = rt.elements().into_iter();
    todos.find(|e| e.key.as_deref() == Some(clave))
}

fn alto_de_la_lista(rt: &Runtime<State>) -> f32 {
    con_clave(rt, "lista-de-ajustes").expect("la lista").rect[3]
}

/// Los huecos que hay, con dónde empiezan y acaban.
fn huecos(rt: &Runtime<State>) -> Vec<[f32; 2]> {
    let suyo = |e: &ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("falta-"));
    let todos = rt.elements().into_iter().filter(suyo);
    todos.map(|e| [e.rect[1], e.rect[1] + e.rect[3]]).collect()
}

/// Si se ve algún hueco en lugar de lo que va en él.
fn se_ve_vacio(rt: &Runtime<State>) -> bool {
    let [_, y, _, h] = con_clave(rt, CUERPO).expect("el cuerpo").rect;
    huecos(rt).iter().any(|[a, b]| *a < y + h && *b > y)
}

/// Dónde está cada cosa que se ve, contado desde arriba de la lista: la sección entera entra subiendo.
fn a_la_vista(rt: &Runtime<State>) -> Vec<(String, i32)> {
    let [_, y, _, h] = con_clave(rt, CUERPO).expect("el cuerpo").rect;
    let suyos = rt.elements().into_iter().filter(|e| {
        e.path.contains("lista-de-ajustes") && e.rect[1] < y + h && e.rect[1] + e.rect[3] > y
    });
    // Los que miden más que la ventana crecen por abajo: de ellos importa dónde empiezan.
    let suyos = suyos.map(|e| (e.path, ((e.rect[1] - y) * 2.0).round() as i32));
    suyos.collect()
}

fn salir(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.ir_a(Pantalla::Buscar));
    for _ in 0..20 {
        rt.frame(FOTOGRAMA);
    }
}

/// Lo que se ve está desde el primer fotograma, no se mueve al montar lo demás, y la segunda vez la lista mide lo mismo desde el
/// principio. Lo que queda lejos no se monta.
#[test]
fn lo_que_se_ve_sale_primero_y_nada_se_mueve() {
    for ancho in [1512.0, 1120.0, 860.0, 390.0] {
        for letra in [1.0, 1.6] {
            let mut rt = abierta("inicio", ancho, letra);
            // De la primera vez se aprende lo que mide cada uno.
            entrar(&mut rt);
            rt.state.selectores.partes.enteros();
            rt.update(|_, _| ());
            rt.frame(FOTOGRAMA);
            assert!(huecos(&rt).is_empty());
            let entero = alto_de_la_lista(&rt);
            salir(&mut rt);

            entrar(&mut rt);
            let antes = a_la_vista(&rt);
            assert!(antes.len() > 20, "{ancho} {letra}: {}", antes.len());
            for n in 0..60 {
                assert!(!se_ve_vacio(&rt), "{ancho} {letra}, {n}");
                assert_eq!(a_la_vista(&rt), antes, "{ancho} {letra}, {n}: se mueve");
                let alto = alto_de_la_lista(&rt);
                assert!(
                    (alto - entero).abs() < 0.6,
                    "{ancho} {letra}, {n}: {alto} y {entero}"
                );
                assert!(
                    huecos(&rt).len() >= 4,
                    "{ancho} {letra}, {n}: monta lo que no se ve"
                );
                rt.frame(FOTOGRAMA);
            }
        }
    }
}

/// La primera vez de todas, con lo que viene de serie, la barra ya dice por dónde se va.
#[test]
fn la_primera_vez_mide_casi_lo_mismo() {
    for ancho in [1120.0, 390.0] {
        let mut rt = abierta("ajustes", ancho, 1.0);
        let entero = alto_de_la_lista(&rt);
        rt.update(|s, _| {
            s.selectores.partes = Partes::default();
            s.ir_a(Pantalla::Buscar);
        });
        // Lo que viene de serie, y el reloj para volver a saber que lo hay.
        rt.state.selectores.partes = Partes::default();
        rt.frame(FOTOGRAMA);
        entrar(&mut rt);
        let alto = alto_de_la_lista(&rt);
        assert!(!huecos(&rt).is_empty());
        assert!(
            (alto / entero - 1.0).abs() < 0.03,
            "{ancho}: {alto} y {entero}"
        );
    }
}

/// Nada sale vacío por deprisa que se deslice, arriba o abajo, ni al volver a media lista, que sigue por donde iba.
#[test]
fn deslizando_no_se_ve_un_hueco() {
    let mut rt = abierta("inicio", 1120.0, 1.0);
    entrar(&mut rt);
    for (hacia, cuantos) in [(-300.0, 34), (300.0, 34), (-300.0, 10)] {
        for n in 0..cuantos {
            rt.wheel(600.0, 400.0, hacia);
            rt.frame(FOTOGRAMA);
            assert!(!se_ve_vacio(&rt), "hacia {hacia}, {n}");
        }
    }
    for _ in 0..90 {
        rt.frame(FOTOGRAMA);
    }
    let iba = a_la_vista(&rt);
    assert!(!huecos(&rt).is_empty(), "lo de lejos se suelta");
    salir(&mut rt);
    entrar(&mut rt);
    for n in 0..12 {
        rt.frame(FOTOGRAMA);
        assert!(!se_ve_vacio(&rt), "al volver, {n}");
    }
    assert_eq!(a_la_vista(&rt), iba);
}

/// Con el teclado dentro de la lista está todo: el tabulador llega al último ajuste sin deslizar antes.
#[test]
fn con_el_teclado_esta_todo() {
    use rune::{Key, KeyEvent};
    let mut rt = abierta("inicio", 1120.0, 1.0);
    entrar(&mut rt);
    for _ in 0..40 {
        rt.frame(FOTOGRAMA);
    }
    assert!(!huecos(&rt).is_empty());
    let enfocado = |rt: &Runtime<State>| {
        let todos = rt.elements().into_iter();
        let suyo = todos.filter(|e| e.focused).map(|e| e.path).next();
        suyo.unwrap_or_default()
    };
    let mut pasos = 0;
    while !enfocado(&rt).contains("dentro-apartado-") {
        rt.key(KeyEvent::from(Key::Tab));
        rt.frame(FOTOGRAMA);
        pasos += 1;
        assert!(pasos < 60, "no se llega a la lista");
    }
    rt.frame(FOTOGRAMA);
    assert!(huecos(&rt).is_empty(), "{:?}", enfocado(&rt));
    for _ in 0..90 {
        rt.frame(FOTOGRAMA);
    }
    assert!(huecos(&rt).is_empty(), "mientras se use, no se suelta nada");
}

/// Con un lector de pantalla está todo, que él no se acerca deslizando.
#[test]
fn con_un_lector_esta_todo() {
    let mut rt = abierta("inicio", 1120.0, 1.0);
    entrar(&mut rt);
    assert!(!huecos(&rt).is_empty());
    rt.set_system_screen_reader(true);
    for _ in 0..3 {
        rt.frame(FOTOGRAMA);
    }
    assert!(huecos(&rt).is_empty());
}

/// Se monta lo que se ve y lo que queda a tantas ventanas.
#[test]
fn los_de_cerca_son_los_de_cerca() {
    let altos = [1400.0, 1700.0, 800.0, 700.0, 150.0, 1750.0, 1150.0, 40.0];
    let bits = |altura, margen| {
        let cerca = los_de_cerca(&altos, altura, 740.0, margen);
        (0..CUANTOS)
            .filter(|i| cerca & (1 << i) != 0)
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(0.0, AL_ENTRAR), [0]);
    assert_eq!(bits(0.0, CERCA), [0, 1]);
    assert_eq!(bits(3600.0, AL_ENTRAR), [1, 2, 3]);
    assert_eq!(bits(8000.0, 0.0), [6, 7]);
}

/// Se volvió con la lista más corta que cuando se guardó por dónde iba: se ve el final, y no hace falta nada más.
#[test]
fn mas_abajo_del_final_se_monta_solo_el_final() {
    let altos = [1000.0; CUANTOS];
    let todo = (1000.0 + TITULO) * CUANTOS as f32;
    let final_ = los_de_cerca(&altos, todo - 740.0, 740.0, AL_ENTRAR);
    assert_eq!(final_.count_ones(), 2);
    for altura in [todo, todo + 600.0, todo * 10.0] {
        assert_eq!(los_de_cerca(&altos, altura, 740.0, AL_ENTRAR), final_);
    }
    // Si todo cabe en la ventana, está todo.
    assert_eq!(los_de_cerca(&[10.0; CUANTOS], 9_000.0, 2_000.0, 0.0), TODOS);
}

/// A un apartado o a un ajuste se llega aunque aún no estuviera montado.
#[test]
fn se_llega_a_un_apartado_y_a_un_ajuste_nada_mas_entrar() {
    let mut rt = abierta("inicio", 1120.0, 1.0);
    rt.update(|s, _| s.selectores.pedido = Some(Apartado::Piezas));
    for _ in 0..60 {
        rt.frame(FOTOGRAMA);
    }
    let [_, y, _, h] = con_clave(&rt, CUERPO).expect("el cuerpo").rect;
    let suyo = con_clave(&rt, &Apartado::Piezas.clave())
        .expect("está")
        .rect[1];
    assert!(suyo >= y - 1.0 && suyo < y + h / 2.0, "{suyo} en {y} + {h}");

    let mut rt = abierta("inicio", 1120.0, 1.0);
    rt.update(|s, _| crate::vista::ajustes::abrir_uno(s, "Teclas de una letra"));
    rt.frame(FOTOGRAMA);
    let dice = |e: &ElementInfo| e.text.as_deref() == Some("Teclas de una letra");
    assert!(
        rt.elements().iter().any(dice),
        "se busca en todos, montados o no"
    );
}

/// Sin nadie que traiga lo demás, entero desde el principio.
#[test]
fn sin_reloj_se_monta_entero() {
    let mut rt = rune::App::new(crate::app_spec_aislada())
        .headless_runtime((1120.0, 740.0), Env::new(true, 1.0));
    entrar(&mut rt);
    assert!(huecos(&rt).is_empty());
    assert!(con_clave(&rt, "dentro-apartado-Avanzado").is_some());
}

/// Lo medido vuelve otro día, y no si es de otra versión.
#[test]
fn lo_medido_se_recuerda_en_la_misma_version() {
    let molde = Molde {
        ancho: 720,
        letra: 100,
        fila: 100,
        idioma: 0,
        abierto: false,
    };
    let guardados = |version: &str| {
        let moldes = vec![(molde, [Some(7.0); CUANTOS])];
        let version = version.to_owned();
        let escrito = serde_json::to_vec(&Guardados { version, moldes }).unwrap();
        serde_json::from_slice::<Guardados>(&escrito).unwrap()
    };
    let partes = Partes::default();
    partes.recordar(guardados("otra"));
    assert!(partes.medidos.borrow().is_empty());
    partes.recordar(guardados(crate::al_dia::VERSION));
    assert_eq!(partes.medidos.borrow()[&molde], [Some(7.0); CUANTOS]);
    // Lo medido hoy manda.
    partes.molde.set(Some(molde));
    partes.mide(2, 9.0);
    partes.recordar(guardados(crate::al_dia::VERSION));
    assert_eq!(partes.medidos.borrow()[&molde][2], Some(9.0));
}

/// `altos.txt` es lo que mide la app como viene. Para rehacerlo:
///
/// ```sh
/// UNDALOAD_REFERENCIA=dónde-dejarlo.txt cargo test -p undaload-ui --lib lo_que_viene_de_serie
/// ```
#[test]
fn lo_que_viene_de_serie_mide_lo_que_dice() {
    let mut dicho = String::new();
    let mut lejos = Vec::new();
    for m in de_serie() {
        let idioma = Idioma::TODOS[usize::from(m.idioma)];
        let ventana = match m.ancho {
            720 => 1120.0,
            358 => 390.0,
            _ => 860.0,
        };
        undaload_idioma::con(idioma, || {
            let rt = abierta("ajustes", ventana, f32::from(m.letra) / 100.0);
            write!(dicho, "{} {} {}", idioma.id(), m.ancho, m.letra).unwrap();
            for (cual, serie) in Apartado::TODOS.into_iter().zip(m.altos) {
                let suyo = con_clave(&rt, &format!("dentro-{}", cual.clave()));
                let [_, _, ancho, alto] = suyo.expect("montado").rect;
                write!(dicho, " {alto}").unwrap();
                if (alto - serie).abs() > 24.0 || (ancho - f32::from(m.ancho)).abs() > 1.0 {
                    lejos.push(format!(
                        "{idioma:?} {} {} {cual:?}: {serie} y {alto}",
                        m.ancho, m.letra
                    ));
                }
            }
            dicho.push('\n');
        });
    }
    if let Some(donde) = std::env::var_os("UNDALOAD_REFERENCIA") {
        std::fs::write(donde, dicho).expect("guardar");
        return;
    }
    assert!(lejos.is_empty(), "{lejos:#?}");
}
