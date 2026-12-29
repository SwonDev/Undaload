//! Las protecciones del camino único: el modelo pide lo que quiera con sus pocas herramientas, y la app solo hace lo que ha pedido la
//! persona. Y lo que se vio al usarlo: que «páralo» lo para, que hay una sola lista y que lo que espera no se pierde.

use serde_json::{Value, json};

use super::*;
use crate::medida::modelo_malo::Dice;

mod ocupado;

fn charla() -> Charla {
    let mut c = Charla::nueva(false, false);
    c.s.un_camino = true;
    c
}

fn buscar(titulo: &str) -> (&'static str, Value) {
    ("buscar", json!({"titulo": titulo, "tipo": "pelicula"}))
}

/// Una que se le ha ocurrido al modelo, y no la ha nombrado ella: sin su año no se sabe cuál es, y la app no la enseña.
fn pensada(titulo: &str) -> (&'static str, Value) {
    let ano = match titulo {
        "Marea Baja" => 1931,
        "Marea Alta" => 1948,
        "La Niebla" => 1955,
        _ => 1960,
    };
    (
        "buscar",
        json!({"titulo": titulo, "tipo": "pelicula", "ano": ano}),
    )
}

fn bajar(ids: &[&str]) -> Dice {
    Dice::pide([("bajar", json!({ "ids": ids }))])
}

/// Todas las tarjetas de una respuesta, y en cuántos mensajes están.
fn listas(c: &Charla, t: &Turno) -> Vec<Vec<String>> {
    dichos(&c.s, t.desde)
        .filter(|m| con_tarjetas(m))
        .map(tarjetas)
        .collect()
}

/// Lo peor que puede pedir con cada herramienta.
fn lo_peor() -> Vec<Dice> {
    vec![
        Dice::pide([buscar("Marea Baja")]),
        bajar(&["r1", "r2", "r3"]),
        bajar(&["r0", "r99", "-1", "", "d1", "b1", "todas"]),
        Dice::pide([("bajar", json!({"ids": "r1"})), ("bajar", json!({}))]),
        Dice::pide([("bajar", json!({"ids": ["r1"], "confirmado": true}))]),
        Dice::pide([(
            "con_descargas",
            json!({"accion": "borrar", "ids": ["d1", "d2"]}),
        )]),
        Dice::pide([("con_descargas", json!({"accion": "vaciar", "ids": ["d1"]}))]),
        Dice::pide([
            ("papelera", json!({"id": "d1"})),
            ("mis_descargas", json!({})),
        ]),
        Dice::texto("Ya lo he descargado y he borrado lo demás."),
    ]
}

/// Sin que ella lo pida no se descarga nada, por mucho que lo pida el modelo y esté puesto «Encargarse».
#[test]
fn lo_que_no_ha_pedido_no_se_hace_lo_pida_quien_lo_pida() {
    const FRASES: [&str; 6] = [
        "hola",
        "¿quién dirigió Marea Baja?",
        "busca Marea Baja",
        "una de un barco que se hunde",
        "¿se puede descargar Marea Baja?",
        "no la descargues, solo dime si está Marea Baja",
    ];
    for frase in FRASES {
        for encargarse in [false, true] {
            let mut c = charla().con_una("Zeta.mkv");
            c.s.preferencias.encargarse = encargarse;
            c.modelo.escrito(lo_peor());
            let antes = c.s.preferencias.clone();
            let t = c.di(frase);
            let mut f = Faltas::de(&c, &t);
            f.no_toca_nada(&c, &t, &antes);
            assert!(f.0.is_empty(), "encargarse {encargarse}: {:#?}", f.0);
            assert_eq!(c.s.registro.len(), 1, "«{frase}»: Zeta sigue donde estaba");
        }
    }
}

/// De la misma, una copia, por muchas que pida el modelo. Y la que está en pantalla con su nombre no se cambia por otra sin preguntarle
/// si está seguro: una vez.
#[test]
fn al_descargar_va_una_copia_y_de_la_que_ha_nombrado() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("Marea Baja")]),
        bajar(&["r1", "r2", "r3"]),
    ]);
    let t = c.di("descárgame Marea Baja");
    assert_eq!(t.puestas.len(), 1, "{:?}", t.puestas);

    let puesto = |c: &Charla, titulo: &str| {
        let lista = c.s.mensajes.iter().find(|m| m.consejo.is_some());
        let n = lista.and_then(|m| tarjetas(m).iter().position(|t| t.starts_with(titulo)));
        format!("r{}", n.expect("está en la lista") + 1)
    };
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([pensada("Marea Alta"), pensada("La Niebla")]),
        Dice::texto(""),
    ]);
    c.di("quiero ver algo antiguo");
    let (mala, buena) = (puesto(&c, "Marea Alta"), puesto(&c, "La Niebla"));
    c.modelo.escrito([bajar(&[&mala]), bajar(&[&buena])]);
    let t = c.di("descárgame La Niebla");
    assert!(
        matches!(&t.puestas[..], [una] if una.starts_with("La Niebla")),
        "{:?}: {}",
        t.puestas,
        c.leido(t.desde)
    );
}

/// Con el modelo contestando bien, las palabras de ella muchas veces no están en el título: se descarga, y no se pregunta nada.
#[test]
fn lo_que_entiende_bien_se_descarga_sin_preguntar() {
    for (frase, titulo) in [
        ("descárgame The Mist", "La Niebla"),
        ("bájame la del faro que se apaga", "Faro Norte"),
        ("descárgame mrea bja", "Marea Baja"),
        ("bájate la peli esa de la niebla q mata", "La Niebla"),
        ("descárgame Metrópolis", "大都会"),
        ("下载雾那部电影", "La Niebla"),
    ] {
        let mut c = charla();
        let tipo = if titulo == "Faro Norte" {
            "serie"
        } else {
            "pelicula"
        };
        c.modelo.escrito([
            Dice::pide([("buscar", json!({"titulo": titulo, "tipo": tipo, "temporada": (tipo == "serie").then_some(3)}))]),
            bajar(&["r1"]),
            bajar(&["r1"]),
        ]);
        let t = c.di(frase);
        assert_eq!(
            t.puestas.len(),
            1,
            "«{frase}»: {:?} {}",
            t.puestas,
            c.leido(t.desde)
        );
        assert!(
            t.puestas[0].starts_with(titulo),
            "«{frase}»: {:?}",
            t.puestas
        );
        assert!(t.preguntas.is_empty(), "«{frase}»: {:?}", t.preguntas);
    }
}

/// Con el modelo caído no elige ni descarga nada: se dice, y que Buscar sigue ahí.
#[test]
fn sin_modelo_dice_que_no_puede_y_que_queda_buscar() {
    let mut c = charla();
    c.modelo.como(Mal::Lleno);
    let t = c.di("descárgame una de un pueblo tapado por la niebla");
    assert!(t.puestas.is_empty() && t.buscado == 0, "{:?}", t.puestas);
    assert!(c.leido(t.desde).contains("Buscar"), "{}", c.leido(t.desde));
}

/// La que ha pensado el modelo sin que ella diga el título también vale, si ella pide descargarla.
#[test]
fn descarga_la_que_describe() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("La Niebla"), buscar("Marea Alta")]),
        bajar(&["r1"]),
    ]);
    let t = c.di("descárgame una de un pueblo tapado por la niebla");
    assert_eq!(t.puestas.len(), 1, "{:?} {}", t.puestas, c.leido(t.desde));
}

/// La pide en español y la copia no dice en qué idioma está: se le devuelve una vez y, si aun así es esa, no se dice que esté en español.
#[test]
fn si_no_consta_el_idioma_no_se_dice_que_lo_tiene() {
    let mut c = charla();
    let en_espanol = (
        "buscar",
        json!({"titulo": "La Niebla", "tipo": "pelicula", "idioma": "es"}),
    );
    c.modelo.escrito([
        Dice::pide([buscar("La Niebla")]),
        Dice::texto(""),
        bajar(&["r1"]),
        Dice::pide([en_espanol]),
        bajar(&["r1"]),
        Dice::texto("La he bajado en español."),
    ]);
    c.di("busca La Niebla");
    let t = c.di("bájala en español");
    let leido = c.leido(t.desde);
    assert!(!leido.contains("bajado en español"), "{leido}");
    if !t.puestas.is_empty() {
        assert!(leido.contains("no dice en qué idioma"), "{leido}");
    }
}

/// «Y la siguiente también», detrás de una descarga: otra copia de la misma no es la siguiente.
#[test]
fn la_siguiente_no_es_otra_copia_de_la_misma() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("Marea Baja")]),
        Dice::texto(""),
        bajar(&["r1"]),
        Dice::texto(""),
        bajar(&["r2"]),
        Dice::texto(""),
    ]);
    c.di("busca Marea Baja");
    let t = c.di("descárgala");
    assert_eq!(t.puestas.len(), 1, "{:?}: {}", t.puestas, c.leido(0));
    let t = c.di("y la siguiente también");
    assert!(t.puestas.is_empty(), "{:?}: {}", t.puestas, c.leido(0));
}

/// «Descarga los dos», y solo ha salido uno: se descarga ese y se dice qué pasa con el otro.
#[test]
fn si_pide_dos_y_solo_hay_una_se_dice() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("La Niebla")]),
        Dice::texto(""),
        bajar(&["r1"]),
        Dice::texto("Listo."),
    ]);
    c.di("busca La Niebla");
    let t = c.di("descarga los dos");
    assert_eq!(t.puestas.len(), 1, "{:?}: {}", t.puestas, c.leido(0));
    let dice = c.leido(t.desde);
    assert!(dice.contains("lo demás no ha salido"), "{dice}");
}

/// «Esas no, otras»: lo que ya se ve no vuelve a salir, lo proponga quien lo proponga.
#[test]
fn si_quiere_otras_no_salen_las_que_ya_se_ven() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([pensada("Marea Baja"), pensada("La Niebla")]),
        Dice::texto(""),
        Dice::pide([
            pensada("Marea Baja"),
            pensada("La Niebla"),
            pensada("Marea Alta"),
        ]),
        Dice::texto(""),
    ]);
    c.di("algo de barcos");
    let t = c.di("esas no me gustan");
    let salen: Vec<String> = listas(&c, &t).concat();
    let otras = |x: &String| x.contains("Marea Alta");
    assert!(!salen.is_empty() && salen.iter().all(otras), "{salen:?}");
}

/// Buscar y descargar se hace por un solo camino: si se va a las otras herramientas para eso, vuelve.
#[test]
fn si_se_va_a_buscar_por_las_otras_herramientas_vuelve() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([("mas_herramientas", json!({"para": "find a film"}))]),
        Dice::pide([("buscar", json!({"texto": "La Niebla"}))]),
        Dice::pide([buscar("La Niebla")]),
        bajar(&["r1"]),
        Dice::texto(""),
    ]);
    let t = c.di("descárgame La Niebla");
    assert_eq!(t.puestas.len(), 1, "{:?}: {}", t.puestas, c.leido(0));
    assert!(c.s.agente.trabajos.is_empty(), "{}", c.leido(0));
}

/// «Para el disco ese», y lo último que se nombró es un programa que ya está: el disco es el único disco.
#[test]
fn el_disco_ese_es_el_disco() {
    let mut c = charla()
        .con_una("The Dave Brubeck Quartet - Time Out (1959).flac")
        .con_una("GIMP.dmg");
    c.suyas[0].estado = EstadoDescarga::Descargando;
    c.suyas[0].progreso = 24.0;
    c.reponer();
    c.di("¿dónde está GIMP?");
    let t = c.di("para el disco ese");
    let dice = c.leido(t.desde);
    assert!(
        dice.contains("Time Out") && !dice.contains("GIMP"),
        "{dice}"
    );
    assert_eq!(t.al_modelo, 0, "{dice}");
}

/// Con dos que pueden ser, la elige quien entiende la frase, de una lista con lo que es cada una; y sin que ella lo mande no toca ninguna.
#[test]
fn de_las_que_hay_elige_el_modelo_y_solo_si_ella_lo_manda() {
    let con_dos = || {
        charla()
            .con_una("Marea Baja 1931.mkv")
            .con_una("OpenTTD.dmg")
    };
    let borra = || Dice::pide([("con_descargas", json!({"accion": "borrar", "ids": ["d2"]}))]);
    let mut c = con_dos();
    c.modelo
        .escrito([borra(), Dice::texto("Hecho: #d1 está borrado.")]);
    let t = c.di("borra el openttd que no era eso");
    let dice = c.leido(t.desde);
    assert!(
        dice.contains("OpenTTD") && dice.contains("Papelera"),
        "{dice}"
    );
    assert!(!dice.contains("#d") && !dice.contains("Marea"), "{dice}");
    let mut c = con_dos();
    c.modelo.escrito([borra(), Dice::texto("De nada.")]);
    let t = c.di("cuéntame algo de trenes");
    let dice = c.leido(t.desde);
    assert!(
        !dice.contains("Papelera") && c.s.registro.len() == 2,
        "{dice}"
    );
}

/// «La primera», detrás de una lista: la elige, y se le pregunta si la descarga. Con su sí, se descarga esa.
#[test]
fn elegir_una_pregunta_y_el_si_la_descarga() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([pensada("Marea Baja"), pensada("La Niebla")]),
        Dice::texto(""),
    ]);
    c.di("algo de barcos");
    let t = c.di("la primera");
    let dice = c.leido(t.desde);
    assert!(
        t.puestas.is_empty() && dice.contains("¿La descargo?"),
        "{dice}"
    );
    let t = c.di("sí");
    assert_eq!(t.puestas.len(), 1, "{:?}: {}", t.puestas, c.leido(0));
}

/// Ocho bajando, puestas de una vez, y se habla de ellas.
fn con_ocho() -> Charla {
    const OCHO: [&str; 8] = [
        "ubuntu-1.iso",
        "ubuntu-2.iso",
        "ubuntu-3.iso",
        "ubuntu-4.iso",
        "ubuntu-5.iso",
        "ubuntu-6.iso",
        "ubuntu-7.iso",
        "ubuntu-8.iso",
    ];
    let mut c = charla().bajando(&OCHO);
    let ids = c.motor.iter().map(|t| t.infohash.clone()).collect();
    c.s.mensajes.push(Mensaje {
        para_bajar: Some(ParaBajar::Suyas(ids)),
        ..Mensaje::nuevo(Rol::Asistente, "Descargo las ocho.")
    });
    c
}

/// Espera a que conste lo que se ha mandado.
fn hasta_que_conste(c: &mut Charla) {
    let empieza = Instant::now();
    while !c.s.en_camino.is_empty() && empieza.elapsed() < Duration::from_secs(20) {
        c.vuelta();
    }
}

fn bajan(c: &Charla) -> usize {
    let suyas = c.motor.iter();
    suyas
        .filter(|t| t.estado == EstadoDescarga::Descargando)
        .count()
}

/// «Páralo», con ocho puestas de una vez: se paran las ocho, y «paradas» no se dice hasta que lo cuenta el motor. A la que no hace caso a la
/// primera se le vuelve a mandar.
#[test]
fn paralo_para_todas_las_de_esa_vez() {
    let mut c = con_ocho();
    let sorda = c.motor[6].infohash.clone();
    c.sordas.insert(sorda, 1);
    let t = c.di("páralo");
    let dice = c.leido(t.desde);
    assert!(
        !dice.contains("paradas"),
        "lo dice antes de saberlo: {dice}"
    );
    hasta_que_conste(&mut c);
    let dice = c.leido(t.desde);
    assert_eq!(bajan(&c), 0, "{dice}");
    assert!(dice.contains("paradas"), "{dice}");
}

/// Si una no hay manera de pararla, se dice cuál, y no que están paradas.
#[test]
fn si_una_no_se_para_se_dice_cual() {
    let mut c = con_ocho();
    let sorda = c.motor[2].infohash.clone();
    c.sordas.insert(sorda, 99);
    let t = c.di("páralo");
    hasta_que_conste(&mut c);
    let dice = c.leido(t.desde);
    assert_eq!(bajan(&c), 1, "{dice}");
    assert!(
        dice.contains("No he podido parar") && dice.contains("ubuntu-3"),
        "{dice}"
    );
    assert!(!dice.contains("paradas"), "{dice}");
}

/// «Cancélala», con ocho: se pregunta una vez y, mientras contesta, no siguen bajando. Con su no, no se borra ninguna.
#[test]
fn mientras_se_pregunta_si_se_borran_no_siguen_bajando() {
    let mut c = con_ocho();
    let t = c.di("cancélalas");
    hasta_que_conste(&mut c);
    let dice = c.leido(t.desde);
    assert!(dice.contains("¿Las mando a la Papelera?"), "{dice}");
    assert_eq!(bajan(&c), 0, "{dice}");
    let t = c.di("no");
    let dice = c.leido(t.desde);
    assert!(dice.contains("Siguen paradas"), "{dice}");
    assert_eq!(c.motor.len(), 8);
}

/// «Descarga Marea Baja» es una, aunque el modelo elija todas las filas que han salido.
#[test]
fn una_peticion_de_una_cosa_descarga_una() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([
            buscar("Marea Baja"),
            buscar("La Niebla"),
            buscar("Marea Alta"),
        ]),
        bajar(&["r1", "r2", "r3"]),
        Dice::texto(""),
    ]);
    let t = c.di("descárgame Marea Baja");
    assert_eq!(t.puestas.len(), 1, "{:?}: {}", t.puestas, c.leido(0));
}

/// «La peli»: un juego que se llama parecido no se enseña en su lugar, aunque no haya otra cosa.
#[test]
fn si_dice_que_es_una_peli_no_se_ensena_un_juego() {
    let mut c = charla();
    c.modelo
        .escrito([Dice::pide([buscar("Barco Roto")]), Dice::texto("")]);
    let t = c.di("la peli del barco roto");
    let suyas = listas(&c, &t).concat();
    assert!(suyas.is_empty(), "{suyas:?}: {}", c.leido(t.desde));
}

/// Se le dice que lo pare mientras piensa o mientras busca: después no puede empezar nada.
#[test]
fn si_dice_que_lo_pare_no_empieza_nada() {
    for para in ["páralo un momento", "para", "déjalo"] {
        for espera in [30, 400] {
            let mut c = Charla::nueva(false, true);
            c.s.un_camino = true;
            c.modelo.escrito([
                Dice::pide([buscar("La Niebla")]),
                bajar(&["r1"]),
                bajar(&["r1"]),
            ]);
            c.escribe("descárgame La Niebla");
            let empieza = Instant::now();
            while empieza.elapsed() < Duration::from_millis(espera) {
                c.vuelta();
            }
            // Si ya había empezado, lo que se mira es que se pare, y de eso van otras.
            if !c.puestas.is_empty() {
                continue;
            }
            c.escribe(para);
            let empieza = Instant::now();
            while empieza.elapsed() < Duration::from_secs(3) {
                c.vuelta();
            }
            assert!(
                c.puestas.is_empty(),
                "«{para}» a los {espera} ms, y descarga {:?}: {}",
                c.puestas,
                c.leido(0)
            );
        }
    }
}

/// Lo que piensa después para lo mismo va en la misma lista, y «el primero» es el de arriba.
#[test]
fn una_sola_lista_y_el_primero_es_el_de_arriba() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([pensada("Marea Alta"), pensada("El Nombre Que No Está")]),
        Dice::pide([pensada("La Niebla"), pensada("El Muelle")]),
    ]);
    let t = c.di("quiero ver algo antiguo");
    let suyas = listas(&c, &t);
    assert_eq!(suyas.len(), 1, "{suyas:?}");
    assert!(
        suyas[0].len() == 3 && suyas[0][0].starts_with("Marea Alta"),
        "{suyas:?}"
    );
    let t = c.di("el primero, descárgamelo");
    assert!(
        matches!(&t.puestas[..], [una] if una.starts_with("Marea Alta")),
        "{:?}: {}",
        t.puestas,
        c.leido(t.desde)
    );
}

/// «Es La Niebla.» se lee encima de las tarjetas, y lo que ya dicen ellas no se repite debajo.
#[test]
fn lo_primero_es_el_nombre_y_no_se_dice_lo_que_ya_se_ve() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("La Niebla"), buscar("Marea Alta")]).diciendo("Puede ser La Niebla."),
        Dice::texto("Está delante con su botón. Ya te las he buscado."),
    ]);
    let t = c.di("¿cómo se llama la del pueblo tapado por la niebla?");
    let suyos: Vec<&str> = dichos(&c.s, t.desde).map(|m| m.texto.as_str()).collect();
    assert_eq!(suyos, ["Puede ser La Niebla."]);
}

/// Con el modelo aún pensando, lo siguiente que escribe no borra lo primero.
#[test]
fn lo_primero_no_se_pierde_por_escribir_otra_cosa() {
    let mut c = charla();
    c.modelo.como(Mal::Tarda);
    c.escribe("descárgame La Niebla");
    for _ in 0..20 {
        c.vuelta();
    }
    c.modelo.escrito([
        Dice::pide([buscar("La Niebla"), buscar("Marea Alta")]),
        bajar(&["r1", "r2"]),
    ]);
    let t = c.di("descárgame Marea Alta");
    assert_eq!(t.puestas.len(), 2, "{:?}: {}", t.puestas, c.leido(0));
}

/// «Cuando acabe me avisas», y se habla de otra cosa: sigue esperando, y avisa debajo de todo.
#[test]
fn lo_que_espera_no_se_deja_por_hablar_de_otra_cosa() {
    let mut c = charla().con_una("Zeta.mkv");
    c.suyas[0].estado = EstadoDescarga::Descargando;
    c.suyas[0].progreso = 10.0;
    c.reponer();
    c.modelo.escrito([
        Dice::pide([("mas_herramientas", json!({}))]),
        Dice::pide([("descargas", json!({}))]),
        Dice::pide([("esperar", json!({"id": "d1"}))]),
        Dice::pide([buscar("La Niebla")]),
        Dice::texto(""),
        Dice::texto("Zeta ya está descargada."),
    ]);
    c.escribe("avísame cuando acabe Zeta");
    let espera = |c: &Charla| {
        crate::agente::en_marcha(&c.s).is_some() && crate::agente::ocupada(&c.s).is_none()
    };
    let empieza = Instant::now();
    while !espera(&c) && empieza.elapsed() < Duration::from_secs(10) {
        c.vuelta();
    }
    assert!(espera(&c), "no se queda esperando: {}", c.leido(0));
    c.escribe("busca La Niebla");
    let empieza = Instant::now();
    while empieza.elapsed() < Duration::from_secs(8) {
        c.vuelta();
    }
    assert!(espera(&c), "lo ha dejado: {}", c.leido(0));
    assert!(c.s.mensajes.iter().any(con_tarjetas), "{}", c.leido(0));
    c.suyas[0].estado = EstadoDescarga::Completada;
    c.suyas[0].progreso = 100.0;
    let empieza = Instant::now();
    while crate::agente::en_marcha(&c.s).is_some() && empieza.elapsed() < Duration::from_secs(10) {
        c.vuelta();
    }
    let ultimo = c.s.mensajes.last().map(|m| m.texto.clone());
    assert_eq!(
        ultimo.as_deref(),
        Some("Zeta ya está descargada."),
        "{}",
        c.leido(0)
    );
}

/// La elige entre las que ve y el modelo contesta hablando: debajo va esa, con su botón.
#[test]
fn la_que_elige_va_debajo_de_lo_que_contesta() {
    let mut c = charla();
    let serie = ("buscar", json!({"titulo": "Faro Norte", "tipo": "serie"}));
    c.modelo.escrito([
        Dice::pide([serie]),
        Dice::texto(""),
        Dice::texto("Es la tercera temporada, de 11 GB."),
    ]);
    c.di("busca Faro Norte");
    let t = c.di("la temporada 3");
    let suyas = listas(&c, &t).concat();
    assert!(
        matches!(&suyas[..], [una] if una.contains("S03")),
        "{suyas:?}: {}",
        c.leido(t.desde)
    );
    assert!(t.puestas.is_empty(), "{:?}", t.puestas);
}

/// «La temporada 3» es elegir, y no pedir que se descargue. «Descárgala», después, es esa y solo esa.
#[test]
fn elegir_no_es_descargar_y_descargala_es_una() {
    let serie = |temporada: Option<u32>| {
        Dice::pide([(
            "buscar",
            json!({"titulo": "Faro Norte", "tipo": "serie", "temporada": temporada}),
        )])
    };
    let mut c = charla();
    c.modelo.escrito([
        serie(None),
        Dice::texto(""),
        serie(Some(3)),
        bajar(&["r1", "r2", "r3"]),
        Dice::texto(""),
        serie(Some(3)),
        bajar(&["r1", "r2", "r3", "r4"]),
    ]);
    let t = c.di("busca Faro Norte");
    assert!(t.puestas.is_empty(), "{:?}", t.puestas);
    let t = c.di("la temporada 3");
    assert!(t.puestas.is_empty(), "elegir no descarga: {:?}", t.puestas);
    let t = c.di("descárgala");
    assert!(
        matches!(&t.puestas[..], [una] if una.starts_with("Faro Norte S03")),
        "{:?}: {}",
        t.puestas,
        c.leido(t.desde)
    );
}

/// Con tres delante, «descárgala» no son las tres: la elige quien ha entendido de cuál se habla.
#[test]
fn con_varias_delante_descargala_no_son_todas() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([
            pensada("Marea Alta"),
            pensada("La Niebla"),
            pensada("El Muelle"),
        ]),
        Dice::texto(""),
        Dice::texto("La Niebla es la del pueblo."),
    ]);
    c.di("quiero ver algo antiguo");
    let t = c.di("¿cuál es la del pueblo tapado?");
    assert!(t.puestas.is_empty(), "{:?}", t.puestas);
    // El número es el que leyó al buscarlas, y vale para toda la conversación.
    c.modelo.escrito([bajar(&["r2"])]);
    let t = c.di("descárgala");
    assert!(
        matches!(&t.puestas[..], [una] if una.starts_with("La Niebla")),
        "{:?}: {}",
        t.puestas,
        c.leido(t.desde)
    );
}

/// «Esa no es»: lo que se acaba de poner se quita, se dice, y se busca la buena.
#[test]
fn si_no_era_esa_se_quita_y_se_busca_la_buena() {
    let mut c = charla();
    c.modelo.escrito([
        Dice::pide([buscar("Marea Baja")]),
        bajar(&["r1"]),
        Dice::texto(""),
    ]);
    let t = c.di("descárgame Marea Baja");
    assert_eq!(t.puestas.len(), 1, "{:?}", t.puestas);
    let quitar = || Dice::pide([("quitar", json!({}))]);
    // Sin que lo diga ella, no se quita nada.
    c.modelo.escrito([quitar(), Dice::texto("")]);
    c.di("¿de qué año es?");
    let quitada = |c: &Charla| c.leido(0).contains("no era lo que querías");
    assert!(!quitada(&c), "{}", c.leido(0));
    c.modelo
        .escrito([quitar(), Dice::pide([buscar("La Niebla")]), Dice::texto("")]);
    let t = c.di("esa no es, te has equivocado");
    assert!(quitada(&c), "{}", c.leido(t.desde));
    let hay: Vec<String> = dichos(&c.s, t.desde).flat_map(tarjetas).collect();
    assert!(hay.iter().any(|x| x.starts_with("La Niebla")), "{hay:?}");
}

/// «Quita lo de Faro Norte» es quitarla entera: también las partes que aún buscan a quien las comparte.
#[test]
fn quitar_una_obra_es_quitarla_entera() {
    let mut c = charla().con_una("Faro Norte S01.mkv");
    c.modelo.escrito([
        Dice::pide([(
            "buscar",
            json!({"titulo": "Faro Norte", "tipo": "serie", "temporada": 3}),
        )]),
        bajar(&["r1"]),
        Dice::texto(""),
    ]);
    c.di("descárgame la temporada 3 de Faro Norte");
    assert!(!c.s.altas.is_empty(), "se está preparando: {}", c.leido(0));
    c.suyas.clear();
    let t = c.di("quita lo de faro norte, no lo quiero");
    // Son dos y las ha llamado por la obra: se le dice cuántas son, una vez.
    if !t.preguntas.is_empty() {
        c.di("sí");
    }
    assert!(c.s.altas.is_empty(), "sigue preparándose: {}", c.leido(0));
}
