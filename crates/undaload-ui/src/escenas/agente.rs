//! El asistente con una petición de varios pasos.

use serde_json::json;
use undaload_brain::agente::envio::Envio;
use undaload_brain::agente::orden::Ajuste;
use undaload_brain::agente::permiso::Porque;
use undaload_brain::agente::recibo::Recibo;
use undaload_brain::agente::ventana::{App, Cambio, Consecuencia, Papel, Pregunta, Toque};
use undaload_brain::agente::web::Pregunta as DeLaWeb;
use undaload_brain::memoria::Falta;
use undaload_engines::componentes::{Componente, EstadoComponente};

use super::descargas;
use crate::agente::encargarse::DeVuelta;
use crate::agente::mcp::{self, Donde, Servidor};
use crate::agente::{self, Cita, DePaso, Estado, Paso, Tarjeta};
use crate::biblioteca::acciones::Vuelta;
use crate::icons;
use crate::modelo::Modelo;
use crate::state::{Dialogo, Mensaje, Pantalla, Rol, State};

fn paso(icono: &'static rune::Icon, que: &str, marcha: DePaso, mira: bool) -> Paso {
    Paso {
        marcha,
        ..Paso::nuevo(icono, que.to_owned(), mira)
    }
}

pub(super) fn pide(s: &mut State, texto: &str) {
    descargas(s);
    s.descarga_abierta = None;
    s.mensajes.clear();
    s.pantalla = Pantalla::Asistente;
    s.modelo = Modelo::Listo;
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, texto));
}

fn miradas() -> Vec<Paso> {
    vec![
        paso(
            &icons::SERIE,
            "Mirar las series que sigues",
            DePaso::Hecho,
            true,
        ),
        paso(
            &icons::LUPA,
            "Buscar «Faro Norte», temporada 1, episodio 4",
            DePaso::Hecho,
            true,
        ),
    ]
}

pub(super) fn en_marcha(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    let mut pasos = miradas();
    pasos.push(paso(
        &icons::LUPA,
        "Buscar «Faro Norte», temporada 1, episodio 5",
        DePaso::EnMarcha,
        true,
    ));
    agente::muestra(s, "", Estado::EnMarcha, pasos, None);
}

pub(super) fn pensando(s: &mut State) {
    pide(s, "no me abre el archivo de los planos, arréglalo");
    agente::muestra(s, "", Estado::EnMarcha, Vec::new(), None);
}

pub(super) fn permiso(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    let tarjeta = Tarjeta {
        icono: &icons::DESCARGA,
        que: "Descargar 2 de «Faro Norte»".into(),
        donde: "«Faro Norte · T1 · E4», «Faro Norte · T1 · E5»".into(),
        pasa: "Ocupa 2,4 GB. Se analiza al llegar.".into(),
        verbo: "Descargar",
        todo: Some("Sí a todo lo de «Faro Norte»".into()),
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    agente::muestra(s, "", Estado::EnMarcha, miradas(), permiso);
}

/// Con un permiso delante ha dicho otra cosa, que lo cierra y se atiende; y ya escribe lo siguiente con otro delante.
pub(super) fn manda_lo_ultimo(s: &mut State) {
    repetidas(s);
    let otra = "no, déjalas. Descárgame lo nuevo de Faro Norte";
    agente::luego::llega(s, otra, true, false);
    s.mensajes.push(Mensaje::nuevo(Rol::Usuario, otra));
    let tarjeta = Tarjeta {
        icono: &icons::DESCARGA,
        que: "Descargar 2 de «Faro Norte»".into(),
        donde: "«Faro Norte · T1 · E4», «Faro Norte · T1 · E5»".into(),
        pasa: "Ocupa 2,4 GB. Se analiza al llegar.".into(),
        verbo: "Descargar",
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    // Sin pasos: con los mismos que la de arriba habría dos botones con el mismo nombre.
    agente::muestra(s, "", Estado::EnMarcha, Vec::new(), permiso);
    s.borrador = rune::TextEdit::new("solo el 5");
}

/// Quitar copias: cuál se va y cuál se queda de cada una.
pub(super) fn repetidas(s: &mut State) {
    pide(s, "quita las copias peores de lo que tenga repetido");
    let tarjeta = Tarjeta {
        icono: &icons::PAPELERA,
        que: "Quitar 3 copias repetidas".into(),
        donde: "«Metropolis (1927)»: se va 480p · 900 MB y se queda 1080p · 6,7 GB\n\
                «Charada (1963)»: se va 720p · 2,1 GB y se queda 1080p · 3,9 GB\n\
                «Nosferatu, una sinfonía del horror (1922)»: se va 720p · 1,8 GB y se queda 1080p · 4,2 GB"
            .into(),
        pasa: "Van a la Papelera 4,8 GB: se pueden recuperar hasta que la vacíes.".into(),
        verbo: "A la Papelera",
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    agente::muestra(s, "", Estado::EnMarcha, miradas(), permiso);
}

/// Lo que se ve cuando un texto de otros ha intentado algo: qué se leyó antes va delante de los botones.
pub(super) fn tras_leer(s: &mut State) {
    pide(s, "instálame el juego como dice su LÉEME");
    let tarjeta = Tarjeta {
        icono: &icons::PAPELERA,
        que: "Mandar a la Papelera «Nosferatu, una sinfonía del horror (1922)»".into(),
        donde: "En ~/Downloads/Undaload/Películas".into(),
        pasa: "Va a la Papelera: se puede recuperar hasta que la vacíes.".into(),
        verbo: "A la Papelera",
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let leido = vec!["«Faro Norte, el juego»".to_owned()];
    let pasos = vec![
        paso(&icons::DESCARGA, "Mirar las descargas", DePaso::Hecho, true),
        paso(
            &icons::DOCUMENTO,
            "Leer «Faro Norte, el juego»",
            DePaso::Hecho,
            true,
        ),
    ];
    let permiso = Some((tarjeta, Porque::Cambia, leido));
    agente::muestra(s, "", Estado::EnMarcha, pasos, permiso);
}

const ENCARGO: &str = "encárgate de todo: ponme VLC, marca mis tres favoritas y vacía la Papelera";

fn favoritas() -> Vuelta {
    Vuelta::Favoritos {
        ids: vec![1, 2, 3],
        puestos: true,
    }
}

/// Lo que se ha hecho ya con todo encargado. Lo de Undaload se puede deshacer desde ahí.
fn encargados() -> Vec<Paso> {
    let hecho = |icono, que: &str| paso(icono, que, DePaso::Hecho, false);
    let mut pasos = miradas();
    pasos.push(hecho(&icons::DESCARGA, "Descargar «VLC media player»"));
    pasos.push(hecho(&icons::PROGRAMA, "Instalar «VLC media player»"));
    pasos.push(Paso {
        vuelta: vec![DeVuelta::Biblioteca(favoritas())],
        ..hecho(&icons::FAVORITO, "Marcar 3 como favoritas")
    });
    pasos.push(Paso {
        vuelta: vec![DeVuelta::Interruptor(Ajuste::Descomprimir, false)],
        ..hecho(&icons::AJUSTES, "Descomprimir solo lo que llegue")
    });
    pasos
}

/// Lo que ha hecho y cómo ha quedado de verdad: solo lo que se ha mirado está hecho.
pub(super) fn con_su_recibo(s: &mut State) {
    pide(
        s,
        "descarga Faro Norte, ponme Nosferatu en la tele, apunta la revista y manda la foto a Luis",
    );
    let con = |icono, que: &str, recibo: Recibo| Paso {
        marcha: DePaso::de(Some(&recibo)),
        queda: Some(recibo),
        ..Paso::nuevo(icono, que.to_owned(), false)
    };
    let pasos = vec![
        con(
            &icons::FAVORITO,
            "Marcar «Nosferatu» como favorita",
            Recibo::mirado(Some(true), "", ""),
        ),
        con(
            &icons::DESCARGA,
            "Descargar «Faro Norte»",
            Recibo::Empezado(String::new()),
        ),
        con(
            &icons::TELE,
            "Enviar «Nosferatu» a la tele",
            Recibo::FaltaElla(String::new()),
        ),
        con(
            &icons::MUNDO,
            "Apuntarte a la revista en su web",
            Recibo::NoSeSabe(String::new()),
        ),
        Paso {
            nota: "No hay ningún aparato que se llame Luis".to_owned(),
            ..con(
                &icons::COMPARTIR,
                "Mandar la foto a Luis",
                Recibo::NoHecho(String::new()),
            )
        },
    ];
    agente::muestra(s, "", Estado::Hecha, pasos, None);
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.desplegada = true;
    }
    s.mensajes.push(Mensaje::nuevo(
        Rol::Asistente,
        "Faro Norte se está descargando. Para la tele tienes que elegir cuál en la lista, y de la revista no sé si le ha llegado: mira si te escriben.",
    ));
}

/// Trabajando con todo encargado: se ve encima de donde se escribe, y se quita ahí.
pub(super) fn encargado(s: &mut State) {
    pide(s, ENCARGO);
    let mut pasos = encargados();
    pasos.push(paso(
        &icons::DISCO,
        "Mirar el disco",
        DePaso::EnMarcha,
        true,
    ));
    agente::muestra(s, "", Estado::EnMarcha, pasos, None);
    agente::encargarse::de_muestra(s);
}

/// Con dos cosas escritas mientras tanto, una más larga que el cuadro, y otra a medio escribir.
pub(super) fn encargado_luego(s: &mut State) {
    encargado(s);
    for texto in [
        "Cuando acabes, mira qué ocupa más en el disco",
        "Y busca los episodios de Faro Norte que me faltan, en castellano y con subtítulos, sin repetir los que ya tengo",
    ] {
        agente::luego::apuntar(s, texto);
    }
    s.borrador = rune::TextEdit::new("y avísame");
}

/// Con lo demás hecho, lo que hay que preguntar de todos modos, en una sola tarjeta.
pub(super) fn encargado_pregunta(s: &mut State) {
    pide(s, ENCARGO);
    let mut pasos = encargados();
    for (icono, que) in [
        (&icons::PROGRAMA, "Instalar «Controlador de la tableta»"),
        (&icons::PAPELERA, "Vaciar la Papelera de Undaload"),
    ] {
        pasos.push(paso(icono, que, DePaso::Falta, false));
    }
    let tarjeta = Tarjeta {
        icono: &icons::PENDIENTE,
        que: "Quedan 2 cosas que solo hago si me dices que sí".into(),
        donde: "• Vaciar la Papelera de Undaload\nSe borran para siempre 14 archivos, 6,2 GB.\nNo se podrán \
                recuperar. Lo que tirara otra app se queda.\n\
                • Instalar «Controlador de la tableta»\nLo firma Ana Pi. Escribe en carpetas del sistema: por eso \
                macOS te pedirá la clave de administrador. Undaload no la ve."
            .into(),
        pasa: "macOS te pedirá permiso una vez.".into(),
        verbo: "Hacerlas",
        todo: None,
        envio: None,
        lista: [
            ("Verano en la azotea.mkv", "2,1 GB"),
            ("Faro Norte 1x03.mkv", "1,4 GB"),
            ("Curso de acuarela.zip", "0,9 GB"),
            ("Mapa de la ruta.pdf", "38 MB"),
        ]
        .iter()
        .cycle()
        .take(14)
        .map(|(nombre, pesa)| format!("«{nombre}» · {pesa}"))
        .collect(),
        casillas: None,
    };
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    agente::muestra(s, "", Estado::EnMarcha, pasos, permiso);
    agente::encargarse::de_muestra(s);
}

/// Lo mismo, con la lista de lo que se borraría abierta.
pub(super) fn encargado_lista(s: &mut State) {
    encargado_pregunta(s);
    if let Some(id) = s.agente.trabajos.last().map(|t| t.id) {
        agente::alternar_la_lista(s, id);
    }
}

/// El recibo: lo hecho, con lo que se puede deshacer, y lo que no, con su motivo.
pub(super) fn encargado_recibo(s: &mut State) {
    pide(s, ENCARGO);
    let mut pasos = encargados();
    pasos.push(paso(
        &icons::PAPELERA,
        "Vaciar la Papelera de Undaload",
        DePaso::Negado,
        false,
    ));
    pasos.push(paso(
        &icons::RED,
        "Abrir los puertos en el router",
        DePaso::Rechazado,
        false,
    ));
    let dicho = "VLC está instalado y tus tres favoritas, marcadas. La Papelera sigue sin vaciar.";
    agente::muestra(s, dicho, Estado::Hecha, pasos, None);
    agente::encargarse::de_muestra(s);
    s.preferencias.encargarse = true;
    s.biblioteca.vueltas.push(favoritas());
}

fn hechos() -> Vec<Paso> {
    let mut pasos = miradas();
    let mut analisis = paso(
        &icons::SALUD,
        "Mirar el análisis de «Planos»",
        DePaso::Hecho,
        true,
    );
    analisis.nota =
        "«Planos» está limpio: lo han mirado el antivirus y las reglas de Undaload.".into();
    pasos.push(analisis);
    pasos.push(paso(
        &icons::DESCARGA,
        "Descargar 2 cosas",
        DePaso::Hecho,
        false,
    ));
    pasos.push(paso(
        &icons::SUBTITULOS,
        "Buscar subtítulos para «Faro Norte · T1 · E3»",
        DePaso::Fallido,
        false,
    ));
    pasos.push(paso(
        &icons::PAPELERA,
        "Mandar a la Papelera «Faro Norte · T1 · E1»",
        DePaso::Negado,
        false,
    ));
    pasos
}

pub(super) fn hecha(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    agente::muestra(
        s,
        "Bajan los episodios 4 y 5 de «Faro Norte». No he encontrado subtítulos en español para el 3, y el \
         primero se queda donde estaba.",
        Estado::Hecha,
        hechos(),
        None,
    );
}

pub(super) fn desplegada(s: &mut State) {
    hecha(s);
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.desplegada = true;
    }
}

pub(super) fn pregunta(s: &mut State) {
    pide(s, "borra lo viejo");
    let miro = vec![paso(
        &icons::BIBLIOTECA,
        "Mirar todo lo tuyo",
        DePaso::Hecho,
        true,
    )];
    agente::muestra(s, "¿Qué es lo viejo para ti?", Estado::Pregunta, miro, None);
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.opciones = [
            "Lo que ya he visto",
            "Lo de hace más de un año",
            "Lo que más ocupa",
        ]
        .map(str::to_owned)
        .to_vec();
    }
}

pub(super) fn cortada(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    agente::muestra(
        s,
        "",
        Estado::Cortada("Se quedó a medias al cerrar Undaload".into()),
        vec![paso(
            &icons::DESCARGA,
            "Descargar «Faro Norte · T1 · E4»",
            DePaso::Hecho,
            false,
        )],
        None,
    );
}

pub(super) fn cita(s: &mut State) {
    pide(s, "¿cómo se juega a esto?");
    let leido = vec![paso(
        &icons::DOCUMENTO,
        "Leer «Faro Norte, el juego»",
        DePaso::Hecho,
        true,
    )];
    agente::muestra(
        s,
        "Lo tienes en el LÉEME del juego. ¿Quieres que lo instale?",
        Estado::Hecha,
        leido,
        None,
    );
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.citas.push(Cita {
            de: "Faro Norte, el juego".into(),
            dicho: "Te mueves con las flechas y saltas con la barra espaciadora. La partida se guarda sola al \
                    llegar a cada faro."
                .into(),
        });
    }
}

pub(super) fn no_entiende(s: &mut State) {
    pide(s, "quita eso");
    s.mensajes.push(Mensaje {
        opciones: crate::runtime::SIN_ENTENDER.map(str::to_owned).to_vec(),
        ..Mensaje::nuevo(
            Rol::Asistente,
            undaload_brain::assistant::Decision::NO_ENTENDIDO,
        )
    });
}

/// El cuadro para añadir un servidor de herramientas.
pub(super) fn servidor(s: &mut State) {
    super::ajustes(s);
    mcp::abrir_cuadro(s);
}

pub(super) fn servidor_fallo(s: &mut State) {
    servidor(s);
    if let Some(Dialogo::ServidorMcp(f)) = &mut s.dialogo {
        f.nombre = rune::TextEdit::new("Calendario");
        f.donde = rune::TextEdit::new("http://127.0.0.1:9/mcp");
        f.fallo = Some("Ese servidor contesta, pero no como uno de herramientas (MCP). Comprueba su dirección.".into());
    }
}

/// Los que ya ha añadido, en Ajustes.
pub(super) fn servidores(s: &mut State) {
    super::ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("servidores");
    let uno = |id: &str, nombre: &str, encendido| Servidor {
        id: id.into(),
        nombre: nombre.into(),
        donde: Donde::Direccion("https://notas.example/mcp".into()),
        encendido,
    };
    s.preferencias.servidores_mcp = vec![
        uno("a", "Notas", true),
        uno(
            "b",
            "El calendario compartido de toda la familia y del trabajo",
            false,
        ),
    ];
}

/// Otros programas pueden usar la app: a uno se le deja y otro acaba de llamar.
pub(super) fn puerta(s: &mut State) {
    super::ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("terminal");
    s.preferencias.puerta = true;
    s.preferencias.puerta_de = [
        ("Terminal", true),
        ("otro-asistente, desde Terminal", false),
    ]
    .map(|(nombre, entra)| crate::puerta::DeFuera {
        nombre: nombre.to_owned(),
        clave: nombre.to_owned(),
        entra,
    })
    .to_vec();
}

fn manda(s: &mut State, argumentos: &serde_json::Value) {
    pide(s, "apunta en mis notas qué capítulos me faltan");
    let destino = "https://notas.example/mcp";
    let tarjeta = Tarjeta {
        icono: &icons::ENCHUFE,
        que: "Usar «apuntar» de «Notas»".into(),
        donde: "Lo hace ese servidor, no Undaload: aquí no se puede deshacer.".into(),
        pasa: String::new(),
        verbo: "Mandarlo",
        todo: None,
        envio: Envio::nuevo("apuntar", destino, argumentos).ok(),
        lista: Vec::new(),
        casillas: None,
    };
    let leido = vec!["un texto de «Notas»".to_owned()];
    let permiso = Some((tarjeta, Porque::Cambia, leido));
    agente::muestra(s, "", Estado::EnMarcha, miradas(), permiso);
}

/// Va a usar uno: se ve entero lo que se le manda.
pub(super) fn usa_servidor(s: &mut State) {
    manda(
        s,
        &json!({"texto": "Me faltan los episodios 4 y 5 de Faro Norte.", "carpeta": "Pendientes"}),
    );
}

/// Es largo: sale plegado y dice cuánto falta.
pub(super) fn usa_servidor_largo(s: &mut State) {
    let texto = "Me faltan los episodios 4 y 5 de Faro Norte.\n".repeat(40);
    let raro = "Pendientes\u{200b}\u{200b}";
    manda(s, &json!({"texto": texto, "carpeta": raro}));
}

/// Y abierto, con todo dentro.
pub(super) fn usa_servidor_entero(s: &mut State) {
    usa_servidor_largo(s);
    if let Some(p) = s
        .agente
        .trabajos
        .last_mut()
        .and_then(|t| t.permiso.as_mut())
    {
        p.desplegado = true;
    }
}

/// La pregunta puede ser cosa de lo que ha leído: se dice.
pub(super) fn pregunta_tras_leer(s: &mut State) {
    pregunta(s);
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.ha_leido("«Faro Norte, el juego»");
    }
}

fn de_sonido(antes: &str, despues: &str, rotulo: &str) -> Cambio {
    Cambio {
        app: App::ajustes(),
        panel: "Sonido".into(),
        rotulo: rotulo.into(),
        papel: Papel::Interruptor,
        antes: antes.into(),
        despues: despues.into(),
    }
}

const EN_AJUSTES: &str = "Usar Ajustes del Sistema";

fn finder() -> App {
    App {
        paquete: "com.apple.finder".into(),
        nombre: "Finder".into(),
    }
}

/// La primera vez que va a usar una app: sí, siempre o no.
pub(super) fn otra_app(s: &mut State) {
    pide(
        s,
        "junta en una carpeta las facturas que tengo en el Escritorio",
    );
    let tarjeta = Tarjeta {
        icono: &icons::PROGRAMA,
        que: tf!("¿Uso {} para esto?", "Finder"),
        donde: String::new(),
        pasa: t!(
            "Voy por detrás, sin quitarte el ratón ni el teclado, y ves lo que hago. Antes de pagar, enviar, borrar para \
             siempre o dar un permiso te pregunto."
        )
        .into(),
        verbo: t!("Sí"),
        todo: Some(t!("Siempre").into()),
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    agente::muestra(s, "", Estado::EnMarcha, Vec::new(), permiso);
}

/// La está usando: qué hace ahora mismo y cómo se para.
pub(super) fn otra_app_marcha(s: &mut State) {
    pide(
        s,
        "junta en una carpeta las facturas que tengo en el Escritorio",
    );
    let ahora = Paso {
        manejando: Some(t!("Se para con Escape, estés en la app que estés")),
        ..Paso::nuevo(
            &icons::PROGRAMA,
            tf!(
                "Eligiendo «{}» en el menú",
                "Archivo › Nueva carpeta con la selección"
            ),
            false,
        )
    };
    agente::muestra(s, "", Estado::EnMarcha, vec![ahora], None);
}

/// Pregunta antes de algo que no tiene vuelta.
pub(super) fn otra_app_pregunta(s: &mut State) {
    otra_app_marcha(s);
    let que = Pregunta {
        app: finder(),
        panel: "Papelera".into(),
        rotulo: String::new(),
        junto: String::new(),
        toque: Toque::Menu(vec!["Finder".into(), "Vaciar Papelera…".into()]),
        porque: Consecuencia::Borra,
    };
    agente::manos::pregunta_de_muestra(s, &que);
}

/// Hecho, con lo que ha cambiado y cómo devolverlo.
pub(super) fn otra_app_hecha(s: &mut State) {
    pide(s, "que el Mac no haga ruiditos al pulsar cosas");
    let mut hecho = paso(&icons::AJUSTES, EN_AJUSTES, DePaso::Hecho, false);
    hecho.cambios = vec![
        de_sonido(
            "sí",
            "no",
            "Reproducir efectos de sonido de la interfaz del usuario",
        ),
        de_sonido("sí", "no", "Emitir sonido al cambiar el volumen"),
    ];
    agente::muestra(
        s,
        "Ya no suena nada al pulsar ni al cambiar el volumen.",
        Estado::Hecha,
        vec![hecho],
        None,
    );
}

fn manos(s: &mut State, estado: Option<EstadoComponente>, permiso: bool) {
    super::ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("otras apps");
    s.agente.manos.permiso = permiso;
    if let Some(estado) = estado {
        s.componentes.insert(Componente::Manos, estado);
    }
}

/// El ajuste, apagado: dice lo que ocupa.
pub(super) fn manos_apagadas(s: &mut State) {
    manos(s, None, false);
}

pub(super) fn manos_sin_permiso(s: &mut State) {
    manos(s, Some(EstadoComponente::Listo), false);
}

/// Lo mismo desde macOS 27.3, donde el permiso se da por apps.
pub(super) fn manos_sin_permiso_por_apps(s: &mut State) {
    manos_sin_permiso(s);
    s.agente.manos.como = Some(permiso_por_apps());
}

pub(super) fn permiso_por_apps() -> undaload_manos::permiso::Permiso {
    undaload_manos::permiso::Permiso {
        nombre: Some("System & App Protection Override".to_owned()),
        por_apps: true,
    }
}

pub(super) fn manos_puestas(s: &mut State) {
    manos(s, Some(EstadoComponente::Listo), true);
    let dicha = |paquete: &str, nombre: &str, deja| agente::apps::Dicha {
        paquete: paquete.into(),
        nombre: nombre.into(),
        deja,
    };
    s.preferencias.apps_de_undine = vec![
        dicha("com.apple.finder", "Finder", true),
        dicha("com.apple.mail", "Mail", false),
        dicha("com.apple.Safari", "Safari", true),
    ];
}

const EN_LA_WEB: &str = "Llevar la página abierta";

/// Pide permiso para una web, con todo lo que va a escribir en ella.
pub(super) fn web(s: &mut State) {
    web_marcha(s);
    let que = DeLaWeb::Empezar {
        sitio: "biblioteca.example".into(),
        encargo:
            "reserva «El faro del norte» a nombre de Ana Ruiz, para recoger en la calle Mayor 3"
                .into(),
        archivo: Some("carné de socio.jpg".into()),
    };
    agente::web::pregunta_de_muestra(s, &que);
}

/// La lleva: qué ha tocado ya y cómo se para.
pub(super) fn web_marcha(s: &mut State) {
    pide(s, "reserva el libro del faro en esta página");
    let ahora = Paso {
        manejando: Some("Toca la página y sigues tú"),
        ..Paso::nuevo(&icons::MUNDO, EN_LA_WEB.to_owned(), false)
    };
    agente::muestra(s, "", Estado::EnMarcha, vec![ahora], None);
}

/// Pregunta por un botón de esa web.
pub(super) fn web_pregunta(s: &mut State) {
    web_marcha(s);
    let que = DeLaWeb::Pulsar {
        sitio: "biblioteca.example".into(),
        nombre: "Continuar con la reserva".into(),
        junto: "El faro del norte, en la calle Mayor 3".into(),
        adonde: String::new(),
        sale: false,
    };
    agente::web::pregunta_de_muestra(s, &que);
}

/// Lleva una en segundo plano y pregunta antes de que salga algo, con lo que va a salir y cómo se ve la página.
pub(super) fn web_mandar(s: &mut State) {
    aparte(s, false);
}

/// Con la foto abierta.
pub(super) fn web_mandar_grande(s: &mut State) {
    aparte(s, true);
}

fn aparte(s: &mut State, grande: bool) {
    pide(s, "pregunta en biblioteca.example si abren el lunes");
    let ahora = Paso {
        manejando: Some("En segundo plano, sin abrir la página"),
        ..Paso::nuevo(&icons::MUNDO, "Usar biblioteca.example".to_owned(), false)
    };
    agente::muestra(s, "", Estado::EnMarcha, vec![ahora], None);
    let que = DeLaWeb::Mandar {
        sitio: "biblioteca.example".into(),
        otra: false,
        manda: true,
        boton: "Enviar consulta".into(),
        datos: vec![
            ("nombre".into(), "Ana Ruiz".into()),
            ("correo".into(), "ana@correo.example".into()),
            ("mensaje".into(), "¿Abrís el lunes?".into()),
        ],
    };
    agente::web::pregunta_de_muestra(s, &que);
    agente::web::foto_de_muestra(s, include_bytes!("muestras/pagina-aparte.png"), grande);
}

/// Pregunta por el archivo que se va a mandar a esa web.
pub(super) fn web_subir(s: &mut State) {
    web_marcha(s);
    let que = DeLaWeb::Subir {
        sitio: "biblioteca.example".into(),
        nombre: "Foto del carné".into(),
        archivo: "carné de socio.jpg".into(),
    };
    agente::web::pregunta_de_muestra(s, &que);
}

/// Hecho hasta donde puede: lo que falta es de la persona.
pub(super) fn web_hecha(s: &mut State) {
    pide(s, "reserva el libro del faro en esta página");
    let mut hecho = paso(&icons::MUNDO, EN_LA_WEB, DePaso::Fallido, false);
    hecho.en_la_web = [
        "Escrito «El faro del norte» en «Buscar en el catálogo»",
        "Pulsado «Continuar con la reserva»",
        "Escrito «Ana Ruiz» en «Nombre»",
    ]
    .map(str::to_owned)
    .to_vec();
    hecho.nota = "Lo que falta lo haces tú en la página".into();
    agente::muestra(
        s,
        "Está todo puesto. Falta la contraseña de tu carné, que la escribes tú, y confirmar.",
        Estado::Hecha,
        vec![hecho],
        None,
    );
}

/// El modelo no cabe en la memoria: por qué, qué se puede hacer, y buscarlo mientras.
pub(super) fn sin_sitio(s: &mut State) {
    pide(s, "Un juego para mi Mac");
    s.modelo = Modelo::EnReposo;
    crate::hueco::muestra(s, Some(falta()), None);
    s.undine.fijar_dicho_sin_sitio();
}

pub(super) fn sin_sitio_video(s: &mut State) {
    pide(s, "¿Qué me recomiendas para esta noche?");
    s.modelo = Modelo::EnReposo;
    crate::hueco::muestra(s, Some(falta()), Some("Metrópolis (1927)"));
}

fn falta() -> Falta {
    Falta {
        ajeno: None,
        necesita: Some(15.0),
        techo: Some(19.5),
        habia: None,
    }
}

/// Lo tiene otra app: se espera turno.
pub(super) fn ocupado(s: &mut State) {
    pide(s, "Un juego para mi Mac");
    crate::hueco::muestra(s, None, None);
}

/// Piensa una pregunta corriente, y ya se puede parar.
pub(super) fn pensando_una_pregunta(s: &mut State) {
    pide(s, "Un juego para mi Mac");
    crate::hueco::muestra_pensando(s, true);
}

/// Se cerró la app mientras pensaba.
pub(super) fn a_medias(s: &mut State) {
    pide(s, "Un juego para mi Mac");
    s.modelo = Modelo::EnReposo;
}

pub(super) fn tarea_sin_sitio(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    s.modelo = Modelo::EnReposo;
    agente::muestra(s, "", Estado::Cortada(falta().frase()), miradas(), None);
    crate::hueco::muestra_de_la_tarea(s, falta());
}

pub(super) fn tarea_ocupada(s: &mut State) {
    pide(s, "ponme al día la serie que sigo");
    agente::muestra(s, "", Estado::EnMarcha, miradas(), None);
    if let Some(t) = s.agente.trabajos.last_mut() {
        t.ocupado = true;
    }
}

/// Las claves que ha guardado, en Ajustes: para qué es cada una, y nada más.
pub(super) fn claves_guardadas(s: &mut State) {
    use crate::claves::{Guardada, Para};
    super::ajustes(s);
    s.selectores.filtro = rune::TextEdit::new("claves guardadas");
    s.preferencias.claves = vec![
        Guardada {
            id: "1".into(),
            para: Para::Router {
                ip: [192, 168, 1, 1].into(),
                huella: "de-muestra".into(),
            },
        },
        Guardada {
            id: "2".into(),
            para: Para::Web {
                origen: "https://biblioteca.example".into(),
            },
        },
    ];
    s.preferencias.claves_con_touch = true;
}

/// El cuadro para guardar una, sin nada escrito.
pub(super) fn clave_de_una_web(s: &mut State) {
    claves_guardadas(s);
    crate::claves::abrir(s, false);
}

/// Lo mismo con la del router, que cuenta más.
pub(super) fn clave_de_tu_router(s: &mut State) {
    claves_guardadas(s);
    crate::claves::abrir(s, true);
}

/// Entra en el router por ella: se pregunta, y se dice qué se queda puesto.
pub(super) fn clave_del_router(s: &mut State) {
    pide(s, "Ábreme los puertos, la clave del router ya la tienes");
    let tarjeta = Tarjeta {
        icono: &icons::RED,
        que: "Entrar en el router y abrir los puertos".into(),
        donde: "En la página de tu router".into(),
        pasa: "Entro con la clave que me diste, sin leerla. Pongo las reglas hacia este Mac y las guardo. Se quedan \
               hasta que las quites en esa página; se llaman Undaload."
            .into(),
        verbo: "Entrar y abrirlos",
        todo: None,
        envio: None,
        lista: Vec::new(),
        casillas: None,
    };
    let pasos = vec![paso(
        &icons::RED,
        "Abrir los puertos en el router",
        DePaso::Fallido,
        false,
    )];
    let permiso = Some((tarjeta, Porque::Cambia, Vec::new()));
    agente::muestra(s, "", Estado::EnMarcha, pasos, permiso);
}
