//! Lo que se pidió antes de un cambio llega después. Aquí se provoca a mano, sin esperar a que el Mac vaya cargado: se
//! lee, se cambia, y entonces se entrega lo leído.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rune::TextEdit;
use undaload_engines::store::Apuntada;
use undaload_sources::fichas::detalle::Detalle;

use super::acciones::{Cuadro, Vuelta};
use super::tests::Banco;
use super::*;
use crate::state::Dialogo;

/// El índice tal como está ahora, con todo lo pedido hasta aquí ya escrito.
fn leido(s: &State, primera: bool) -> Box<obrero::Indice> {
    s.entorno.fin_de_la_fila().recv().expect("la fila");
    let escrito = s.biblioteca.cambios.escrito();
    Box::new(obrero::indice(&s.entorno.motores(), &escrito, primera).expect("el índice"))
}

fn todos(s: &State) -> Vec<i64> {
    s.biblioteca.fichas.iter().map(|f| f.e.id).collect()
}

fn etiquetar(s: &mut State, cuales: &[&str]) {
    s.dialogo = Some(Dialogo::Biblioteca(Cuadro::Etiquetas {
        ids: todos(s),
        puestas: cuales.iter().map(|c| (*c).to_owned()).collect(),
        nueva: TextEdit::new(""),
    }));
    acciones::etiquetar(s);
}

fn corregir_a(s: &mut State, titulo: &str) {
    let ids = todos(s);
    corregir::proponer(s, &ids);
    if let Some(Dialogo::Biblioteca(Cuadro::Obra(c))) = &mut s.dialogo {
        c.titulo = TextEdit::new(titulo);
    }
    corregir::guardar(s);
}

fn colecciones(s: &State) -> String {
    let suyas: Vec<&str> = s
        .biblioteca
        .colecciones
        .iter()
        .map(|c| c.nombre.as_str())
        .collect();
    suyas.join(", ")
}

/// Qué se cambia, lo que había antes de leer, el cambio que se cruza con la lectura y qué se mira.
type Caso = (
    &'static str,
    fn(&mut State),
    fn(&mut State),
    fn(&State) -> String,
);

const CASOS: [Caso; 9] = [
    (
        "deshacer un favorito",
        |s| acciones::favorito(s, &todos(s), true),
        acciones::deshacer,
        |s| s.biblioteca.cuentas.favoritos.to_string(),
    ),
    (
        "deshacer lo de adultos",
        |s| acciones::es_para_adultos(s, &todos(s), true),
        acciones::deshacer,
        |s| s.biblioteca.cuentas.adultos.to_string(),
    ),
    (
        "deshacer una colección",
        |s| acciones::crear_coleccion(s, "Viaje", todos(s)),
        acciones::deshacer,
        colecciones,
    ),
    (
        "ordenar las colecciones",
        |s| {
            acciones::crear_coleccion(s, "Viaje", Vec::new());
            acciones::crear_coleccion(s, "Casa", Vec::new());
        },
        |s| {
            let primera = s.biblioteca.colecciones[0].id;
            acciones::mover_coleccion(s, primera, 1);
        },
        colecciones,
    ),
    (
        "deshacer las estrellas",
        |s| corregir::puntuar(s, &todos(s), 4),
        acciones::deshacer,
        |s| {
            let suyas = s.biblioteca.fichas.iter();
            let puestas = suyas.filter_map(|f| corregir::estrellas_de(s, f));
            puestas.map(u32::from).sum::<u32>().to_string()
        },
    ),
    (
        "cambiar las etiquetas",
        |s| etiquetar(s, &["Cine"]),
        |s| etiquetar(s, &["Viaje"]),
        |s| {
            let suyas = s.biblioteca.fichas.iter().flat_map(|f| &f.e.etiquetas);
            let suyas: BTreeSet<&String> = suyas.collect();
            format!("{suyas:?}")
        },
    ),
    (
        "quitar una carpeta",
        |_| {},
        |s| {
            let suya = s.biblioteca.carpetas[0].0.clone();
            acciones::quitar_carpeta(s, &suya);
        },
        |s| s.biblioteca.carpetas.len().to_string(),
    ),
    (
        "deshacer una corrección",
        |s| corregir_a(s, "Otra"),
        acciones::deshacer,
        |s| {
            let suyas = s.biblioteca.fichas.iter().filter_map(|f| f.obra.as_ref());
            let suyas: BTreeSet<&String> = suyas.map(|o| &o.titulo).collect();
            format!("{suyas:?}")
        },
    ),
    (
        "olvidar las fichas de internet",
        |s| {
            let ficha = obras::Averiguada::Una(Arc::new(Detalle::default()));
            let suya = Apuntada {
                clave: "serie:silo".into(),
                ficha: serde_json::to_string(&ficha).ok(),
                preguntada: 7,
                ..Apuntada::default()
            };
            let motores = s.entorno.motores();
            motores.store().guardar_obras(&[suya]).expect("apuntada");
            let ahora = leido(s, false);
            recibir(s, Noticia::Indice(ahora));
        },
        averiguar::olvidar,
        |s| s.biblioteca.saber.averiguadas.len().to_string(),
    ),
];

#[test]
fn un_indice_leido_antes_del_cambio_no_lo_repone() {
    for (que, antes, cambio, mirar) in CASOS {
        let mut b = Banco::nuevo("cruce", &["Silo.S01E01.mkv", "Silo.S01E02.mkv"]);
        b.rt.update(|s, _| antes(s));
        let habia = mirar(&b.rt.state);
        b.rt.update(|s, _| {
            let viejo = leido(s, false);
            cambio(s);
            let queda = mirar(s);
            assert_ne!(queda, habia, "{que}: no cambia nada");
            recibir(s, Noticia::Indice(viejo));
            assert_eq!(mirar(s), queda, "{que}: lo repone");
            // Lo que se había descartado llega después, ya con el cambio.
            let nuevo = leido(s, false);
            let puestos = s.biblioteca.indice;
            recibir(s, Noticia::Indice(nuevo));
            assert!(s.biblioteca.indice > puestos, "{que}: se queda sin índice");
            assert_eq!(mirar(s), queda, "{que}: no estaba escrito");
        });
    }
}

/// Lo demás que traía el descartado, como un archivo nuevo, no se queda esperando a que cambie otra cosa.
#[test]
fn un_indice_descartado_se_vuelve_a_pedir() {
    let mut b = Banco::nuevo("pedir", &["uno.txt"]);
    let id = b.id("uno.txt");
    std::fs::write(b.base.join("dos.txt"), "2").unwrap();
    b.rt.update(|s, _| {
        let motores = s.entorno.motores();
        let carpeta = s.biblioteca.carpetas[0].0.clone();
        let _ = motores.mirar_en(&carpeta, undaload_engines::biblioteca::Hondo::Aqui);
        let viejo = leido(s, false);
        assert_eq!(viejo.preparado.fichas.len(), 2);
        corregir::puntuar(s, &[id], 5);
        recibir(s, Noticia::Indice(viejo));
        assert_eq!(s.biblioteca.fichas.len(), 1);
    });
    b.hasta("lo que traía el descartado", |s| {
        s.biblioteca.fichas.len() == 2
    });
    let s = &b.rt.state;
    let suya = s.biblioteca.ficha(id).expect("sigue");
    assert_eq!(corregir::estrellas_de(s, suya), Some(5));
}

/// La primera lectura trae lo que se podía deshacer al cerrar y lo que se ha llevado a Adultos. Las demás, no.
#[test]
fn lo_que_solo_trae_la_primera_lectura_no_se_pierde() {
    let mut b = Banco::nuevo("primera", &["uno.txt", "dos.txt"]);
    let (uno, dos) = (b.id("uno.txt"), b.id("dos.txt"));
    b.rt.update(|s, _| {
        s.biblioteca.vueltas.clear();
        s.aviso = None;
        let de_antes = Vuelta::Diario {
            apunte: 7,
            titulo: "Mover «tres» a la Papelera".into(),
        };
        let mut viejo = leido(s, true);
        viejo.vueltas = vec![de_antes.clone()];
        viejo.llevados = vec![dos];
        acciones::favorito(s, &[uno], true);
        recibir(s, Noticia::Indice(viejo));
        assert!(s.aviso.is_none());
        let nuevo = leido(s, false);
        recibir(s, Noticia::Indice(nuevo));
        let dicho = s.aviso.as_ref().map(|a| a.texto.as_str());
        assert_eq!(dicho, Some("1 archivo se ha llevado a Adultos"));
        let vueltas = &s.biblioteca.vueltas;
        assert_eq!(vueltas[0], de_antes, "debajo de lo de ahora");
        assert!(matches!(vueltas[1], Vuelta::Favoritos { .. }));
        assert_eq!(vueltas.len(), 3);
    });
}

/// Averiguar mil obras no puede dejar la lista sin poner al día, ni un índice de antes puede borrar lo averiguado.
#[test]
fn lo_que_averigua_la_app_no_descarta_el_indice_ni_se_pierde() {
    let mut b = Banco::nuevo("averiguada", &["Silo.S01E01.mkv"]);
    b.rt.update(|s, _| {
        let viejo = leido(s, false);
        averiguar::recibir(s, averiguar::Llegada::de_muestra(s, "serie:silo", None));
        let puestos = s.biblioteca.indice;
        recibir(s, Noticia::Indice(viejo));
        assert!(s.biblioteca.indice > puestos);
        let saber = &s.biblioteca.saber;
        assert!(saber.apuntadas["serie:silo"].preguntada > 0);
        assert!(saber.detalle("serie:silo").is_some());
    });
}

/// Se corrige cuál es mientras se pregunta por ella: la respuesta es de la otra.
#[test]
fn lo_averiguado_de_la_que_ya_no_es_no_vale() {
    let mut b = Banco::nuevo("elegida", &["Silo.S01E01.mkv"]);
    b.rt.update(|s, _| {
        let llega = averiguar::Llegada::de_muestra(s, "serie:silo", None);
        averiguar::apuntar(s, "serie:silo", |a| a.elegida = Some("tt1".into()));
        averiguar::recibir(s, llega);
        assert!(s.biblioteca.saber.detalle("serie:silo").is_none());
        let suya = averiguar::Llegada::de_muestra(s, "serie:silo", Some("tt1"));
        averiguar::recibir(s, suya);
        assert!(s.biblioteca.saber.detalle("serie:silo").is_some());
        // Y al deshacer la elección se va también lo que se supo de ella.
        let antes = Apuntada {
            clave: "serie:silo".into(),
            preguntada: 7,
            ..Apuntada::default()
        };
        corregir::deshacer(s, vec![antes]);
        assert!(s.biblioteca.saber.detalle("serie:silo").is_none());
        assert_eq!(s.biblioteca.saber.apuntadas["serie:silo"].preguntada, 0);
    });
}

/// Dos miradas a la Papelera, o dos medidas del disco, pueden acabar al revés de como se pidieron.
#[test]
fn lo_mirado_antes_no_tapa_lo_de_despues() {
    let mut b = Banco::nuevo("mirado", &["uno.txt"]);
    let id = b.id("uno.txt");
    b.rt.update(|s, _| {
        let tirado = |apunte| Papelera {
            apunte,
            de: PathBuf::new(),
            a: PathBuf::new(),
            tamano: 1,
            cuando: 0,
        };
        acciones::mirar_papelera(s);
        let primera = s.biblioteca.papelera_vez;
        acciones::mirar_papelera(s);
        let hay = |cuantas: i64| Ok(((0..cuantas).map(tirado).collect(), HashMap::new()));
        recibir(s, Noticia::Papelera(primera + 1, hay(2)));
        recibir(s, Noticia::Papelera(primera, hay(1)));
        assert_eq!(s.biblioteca.papelera.len(), 2);

        let vuelta = s.biblioteca.despejar.vuelta;
        despejar::olvidar(s);
        recibir(s, Noticia::Medidas(vuelta, [(id, Vec::new())].into()));
        s.biblioteca.despejar.elegidas = [id].into();
        assert_eq!(despejar::con_lo_elegido(s), None, "aún no se sabe");
    });
}
