//! Escenas del navegador, con datos fijos, para capturas y pruebas. Ninguna toca disco, red ni WebKit: donde
//! va la página se pinta la imagen de `UNDALOAD_PAGINA`, si se da, o su hueco.

use rune::TextEdit;
use undaload_navega::dicho::{Como, Corte, EnFuente, Entra, Fuente, Para, Por, Tor};
use undaload_navega::direccion;
use undaload_navega::motor::{Estado, Fallo, Pregunta};
use undaload_navega::pagina::{Clase, Cosa, Cosas};
use undaload_navega::puerta::Puerta;
use undaload_navega::router::{Encargo, Mando, Puerto, Relleno};

use super::estado::{Busca, Filtro, Nav, Panel, Pestana, Tono, Ventana};
use super::libro::{Marcador, Visita};
use super::router::{Fase, Guia};

/// Nombre de una escena y cómo deja el navegador.
pub type Escena = (&'static str, fn(&mut Nav));

const PELI: &str = "https://archive.org/details/nosferatu-1922";
/// Las 9:30 del 24 de diciembre de 2026, en Madrid.
const HOY: i64 = 1_798_101_000;

/// Todas.
pub const ESCENAS: &[Escena] = &[
    ("pagina", pagina),
    ("inicio", inicio),
    ("inicio-vacio", |_| {}),
    ("primera-vez", |n| {
        n.filtro = Filtro::Puesto;
        n.presenta = true;
    }),
    ("primera-vez-vpn", |n| {
        pagina(n);
        n.por = Por::Vpn("utun4".to_owned());
        n.presenta = true;
    }),
    ("cargando", cargando),
    ("bajar", bajar),
    ("bajar-nada", bajar_nada),
    ("esta-web", |n| con_panel(n, Panel::Sitio)),
    ("sin-cifrar", sin_cifrar),
    ("historial", |n| con_panel(n, Panel::Historial)),
    ("marcadores", |n| con_panel(n, Panel::Marcadores)),
    ("ajustes", |n| con_panel(n, Panel::Ajustes)),
    ("pestanas", |n| con_panel(n, Panel::Pestanas)),
    ("sitio-largo", |n| {
        let sitio = format!("banco.example.org.{}.example.org", "m".repeat(60));
        poner(primera(n), &format!("https://{sitio}/"), "Banco de ejemplo");
        ventana(n).barra = rune::TextEdit::new(&sitio);
    }),
    ("escribiendo", escribiendo),
    ("buscar", buscar),
    ("pregunta", pregunta),
    ("reenvia", |n| {
        let p = primera(n);
        poner(p, "https://biblioteca.example/reserva", "Reserva hecha");
        p.pregunta = Some(Pregunta::Reenvia);
        ventana(n).poner_barra();
    }),
    ("asistente", asistente),
    ("entrar-en-fuente", |n| en_fuente(n, Para::Entrar)),
    ("comprobar-en-fuente", |n| en_fuente(n, Para::Comprobar)),
    ("turno-entrar", |n| un_turno(n, Puerta::Entrar)),
    ("turno-comprobar", |n| un_turno(n, Puerta::Comprobar)),
    ("router-entrar", |n| del_router(n, Fase::Entrar, false)),
    ("router-ir", |n| {
        del_router(n, Fase::Ir(mando("Redirección de puertos")), false);
    }),
    ("router-regla", |n| {
        del_router(n, Fase::Rellena(Box::new(rellena(None))), true);
    }),
    ("router-quitando", |n| {
        del_router(n, Fase::Quitando(puerto(51413, true)), true);
    }),
    ("router-pregunta", |n| {
        del_router(n, Fase::Regla(Box::new(rellena(None))), false);
    }),
    ("router-sigues-tu", |n| del_router(n, Fase::SiguesTu, false)),
    ("router-elegir", |n| {
        let lista = Some(mando("Equipo"));
        del_router(n, Fase::Rellena(Box::new(rellena(lista))), true);
    }),
    ("router-sin-guardar", |n| {
        del_router(n, Fase::SinGuardar, true);
    }),
    ("router-ocupado", |n| {
        let puerto = rellena(None).puerto;
        del_router(n, Fase::Ocupado(puerto), false);
    }),
    ("router-perdida", |n| del_router(n, Fase::Perdida, false)),
    ("router-comprobando", |n| {
        del_router(n, Fase::Comprobando, true);
    }),
    ("router-bien", |n| {
        let dice = String::new();
        del_router(n, Fase::Fin { bien: true, dice }, true);
    }),
    ("router-clave", router_clave),
    ("router-entro-yo", router_entro_yo),
    ("no-contesta", |n| fallo(n, Fallo::NoContesta)),
    ("no-cifrada", |n| fallo(n, Fallo::SinCifrar)),
    ("certificado", |n| fallo(n, Fallo::Certificado)),
    ("cortada-probando", |n| cortada(n, Corte::Probando)),
    ("cortada-preguntar", |n| cortada(n, Corte::Preguntar)),
    ("cortada-sin-tor", |n| {
        cortada(n, Corte::TorNoPuede("no ha entrado a tiempo".to_owned()));
    }),
    ("cortada-por-tor", |n| {
        primera(n).entra = Entra::PorTor;
        ventana(n).avisar(Tono::Bien, *crate::corte::LA_ABRO_POR_TOR);
    }),
    ("cortada-por-tor-sitio", |n| {
        primera(n).entra = Entra::PorTor;
        ventana(n).panel = Some(Panel::Sitio);
    }),
    ("caida", |n| primera(n).caida = true),
    ("privada", privada),
    ("tor", tor),
    ("tor-conectando", |n| espera_a_tor(n, Tor::Conectando(45))),
    ("tor-volviendo", |n| {
        espera_a_tor(n, Tor::Volviendo);
        n.tor_tarda = true;
    }),
    ("tor-no-entra", |n| {
        espera_a_tor(n, Tor::No("no ha podido conectar".to_owned()));
    }),
    ("tor-avisando", |n| espera_a_tor(n, Tor::Avisando)),
    ("tor-esperando", |n| espera_a_tor(n, Tor::Esperando)),
    ("tor-por-la-normal", |n| {
        pagina(n);
        (n.por, n.tor) = (Por::Tor, Some(Tor::Normal));
    }),
    ("tor-no-deja", |n| {
        tor(n);
        primera(n).rechaza = Some(super::otra_salida::Rechazo {
            codigo: 403,
            por_llegar: false,
        });
    }),
    ("tor-no-contesta", |n| {
        tor(n);
        fallo(n, Fallo::NoContesta);
    }),
    ("tor-esta-web", |n| {
        tor(n);
        con_panel(n, Panel::Sitio);
    }),
    ("tor-ajustes", |n| {
        tor(n);
        con_panel(n, Panel::Ajustes);
    }),
    ("tor-por-mi-conexion", |n| {
        tor(n);
        con_panel(n, Panel::Sitio);
        n.ventanas[0].pestanas[0].suya = super::otra_salida::PorMiConexion::Va(1);
    }),
    ("bajar-por-tor", |n| {
        bajar(n);
        n.por = Por::Tor;
    }),
    ("impedido", impedido),
    ("muchas", muchas),
    ("aviso", aviso),
];

fn ventana(n: &mut Nav) -> &mut Ventana {
    &mut n.ventanas[0]
}

fn poner(p: &mut Pestana, url: &str, titulo: &str) {
    p.quiso = url.to_owned();
    p.estado = Estado {
        url: url.to_owned(),
        titulo: titulo.to_owned(),
        progreso: None,
        atras: true,
        adelante: false,
        cifrada: true,
    };
}

fn cosa(clase: Clase, nombre: &str) -> Cosa {
    Cosa {
        clase,
        url: format!("https://archive.org/download/{nombre}"),
        nombre: nombre.to_owned(),
    }
}

fn recuerdos(n: &mut Nav) {
    n.filtro = Filtro::Puesto;
    n.libro.marcadores = [
        (
            "Internet Archive: cine mudo",
            "https://archive.org/details/silent_films",
        ),
        ("Proyecto Gutenberg", "https://www.gutenberg.org/"),
        (
            "Blender Studio: películas",
            "https://studio.blender.org/films/",
        ),
    ]
    .map(|(titulo, url)| Marcador {
        url: url.to_owned(),
        titulo: titulo.to_owned(),
    })
    .into();
    n.libro.visitas = [
        ("Nosferatu (1922)", PELI, 0),
        (
            "Nosferatu - Wikipedia, la enciclopedia libre",
            "https://es.wikipedia.org/wiki/Nosferatu",
            1_200,
        ),
        (
            "F. W. Murnau",
            "https://es.wikipedia.org/wiki/F._W._Murnau",
            1_900,
        ),
        (
            "Descargar Ubuntu para escritorio",
            "https://ubuntu.com/download/desktop",
            90_000,
        ),
        (
            "Sintel - Blender Studio",
            "https://studio.blender.org/films/sintel/",
            95_000,
        ),
    ]
    .map(|(titulo, url, hace)| Visita {
        url: url.to_owned(),
        titulo: titulo.to_owned(),
        cuando: HOY - hace,
        veces: 2,
    })
    .into();
}

fn primera(n: &mut Nav) -> &mut Pestana {
    pagina(n);
    &mut n.ventanas[0].pestanas[0]
}

fn pagina(n: &mut Nav) {
    recuerdos(n);
    let v = ventana(n);
    let p = &mut v.pestanas[0];
    poner(
        p,
        PELI,
        "Nosferatu (1922) : F. W. Murnau : Internet Archive",
    );
    p.se_lee = true;
    p.cosas = Cosas {
        cosas: vec![
            cosa(Clase::Torrent, "nosferatu-1922_archive.torrent"),
            cosa(Clase::Video, "Nosferatu.1922.1080p.mp4"),
            cosa(Clase::Video, "Nosferatu.1922.512kb.mp4"),
            cosa(Clase::Archivo, "Nosferatu.es.srt"),
        ],
        video: true,
        titulo: "Nosferatu (1922)".to_owned(),
    };
    for (id, url, titulo) in [
        (
            2,
            "https://es.wikipedia.org/wiki/Nosferatu",
            "Nosferatu - Wikipedia, la enciclopedia libre",
        ),
        (3, "https://www.gutenberg.org/", "Project Gutenberg"),
    ] {
        let mut otra = Pestana::nueva(id);
        poner(&mut otra, url, titulo);
        v.pestanas.push(otra);
    }
    v.poner_barra();
}

fn inicio(n: &mut Nav) {
    recuerdos(n);
    n.libro.ultimas = vec![PELI.to_owned(), "https://www.gutenberg.org/".to_owned()];
}

fn cargando(n: &mut Nav) {
    primera(n).estado.progreso = Some(0.42);
    n.filtro = Filtro::Preparando;
}

fn con_panel(n: &mut Nav, cual: Panel) {
    pagina(n);
    ventana(n).panel = Some(cual);
}

fn bajar(n: &mut Nav) {
    con_panel(n, Panel::Bajar);
}

fn bajar_nada(n: &mut Nav) {
    con_panel(n, Panel::Bajar);
    ventana(n).pestanas[0].cosas = Cosas::default();
}

fn sin_cifrar(n: &mut Nav) {
    con_panel(n, Panel::Sitio);
    n.por = Por::Vpn("utun4".to_owned());
    n.libro
        .sin_filtro
        .insert("museo-del-cine.example".to_owned());
    let v = ventana(n);
    poner(
        &mut v.pestanas[0],
        "http://museo-del-cine.example/",
        "Museo del Cine",
    );
    v.poner_barra();
}

fn escribiendo(n: &mut Nav) {
    pagina(n);
    let v = ventana(n);
    v.escribiendo = true;
    v.barra = TextEdit::new("nos");
    v.propuesta = Some(0);
}

fn buscar(n: &mut Nav) {
    pagina(n);
    ventana(n).busca = Some(Busca {
        texto: TextEdit::new("vampirro"),
        esta: Some(false),
    });
}

fn pregunta(n: &mut Nav) {
    let p = primera(n);
    p.pregunta = Some(Pregunta::Guarda("Nosferatu_ficha_técnica.pdf".to_owned()));
    p.quien_pregunta = direccion::sitio(p.url()).unwrap_or_default();
}

fn asistente(n: &mut Nav) {
    let p = primera(n);
    p.asistida = true;
    p.senalado = Some([64.0, 210.0, 150.0, 34.0]);
}

fn mando(nombre: &str) -> Mando {
    Mando {
        nombre: nombre.to_owned(),
        ..Mando::default()
    }
}

fn rellena(elige: Option<Mando>) -> Relleno {
    Relleno {
        puerto: puerto(51413, true),
        datos: Vec::new(),
        guardar: Some(mando("Guardar")),
        elige,
    }
}

fn puerto(puerto: u16, udp: bool) -> Puerto {
    Puerto {
        puerto,
        tcp: true,
        udp,
    }
}

fn del_router(n: &mut Nav, fase: Fase, sola: bool) {
    pagina(n);
    let v = ventana(n);
    v.pestanas.truncate(1);
    v.elegida = 0;
    v.privada = Some(1);
    let p = &mut v.pestanas[0];
    poner(p, "http://192.168.1.1/", "Redirección de puertos");
    if matches!(fase, Fase::Ir(_) | Fase::Rellena(_)) {
        p.senalado = Some([64.0, 210.0, 190.0, 34.0]);
    }
    let encargo = Encargo {
        ip: [192, 168, 1, 1].into(),
        nombres: Vec::new(),
        mac: [192, 168, 1, 50].into(),
        puertos: vec![puerto(51413, true), puerto(4662, false)],
        tarjeta: None,
        sobran: Vec::new(),
        red: String::new(),
        conocido: None,
    };
    v.guia = Some(Guia::nueva(encargo, Como::default()).en(fase, sola));
    v.poner_barra();
}

/// La guía entra con la clave guardada.
fn router_entro_yo(n: &mut Nav) {
    del_router(n, Fase::Entrar, true);
    if let Some(g) = &mut ventana(n).guia {
        let como = Como {
            con_clave: true,
            encargado: true,
            a_solas: false,
        };
        *g = Guia::nueva(g.encargo.clone(), como).en(Fase::Entrar, true);
    }
}

fn router_clave(n: &mut Nav) {
    del_router(n, Fase::Entrar, false);
    let p = &mut ventana(n).pestanas[0];
    p.pregunta = Some(Pregunta::Entrar { otra_vez: false });
    p.respuesta = TextEdit::new("admin");
    p.clave = TextEdit::new("una-clave").secure();
}

fn fallo(n: &mut Nav, cual: Fallo) {
    primera(n).fallo = Some(cual);
}

fn cortada(n: &mut Nav, que: Corte) {
    let p = primera(n);
    (p.fallo, p.corte) = (Some(Fallo::NoContesta), Some(que));
}

fn privada(n: &mut Nav) {
    recuerdos(n);
    ventana(n).privada = Some(1);
}

fn tor(n: &mut Nav) {
    n.filtro = Filtro::Puesto;
    (n.por, n.tor) = (Por::Tor, Some(Tor::Listo));
}

fn espera_a_tor(n: &mut Nav, como: Tor) {
    tor(n);
    n.tor = Some(como);
    let p = primera(n);
    p.quiso = "https://es.wikipedia.org/wiki/Alejandr%C3%ADa".to_owned();
    p.por_ir = Some(p.quiso.clone());
}

fn impedido(n: &mut Nav) {
    n.impedido = Some(
        "Hace falta macOS 14 o posterior para que las páginas vayan por donde va Undaload"
            .to_owned(),
    );
}

fn muchas(n: &mut Nav) {
    pagina(n);
    let v = ventana(n);
    for id in 4..22 {
        let mut p = Pestana::nueva(id);
        poner(
            &mut p,
            "https://un-dominio-larguisimo-que-no-se-acaba-nunca.example/a",
            "Un título larguísimo, de los que ponen los periódicos para que se lea entero en el buscador",
        );
        v.pestanas.push(p);
    }
    v.elegida = 9;
    v.poner_barra();
}

fn aviso(n: &mut Nav) {
    pagina(n);
    ventana(n).avisar(Tono::Bien, "Enviado a Undaload");
}

fn en_fuente(n: &mut Nav, para: Para) {
    let url = "https://foro.example/entrar";
    let p = primera(n);
    poner(p, url, "Foro de las mareas · Entrar");
    let fuente = Fuente([7; 16]);
    p.entra = Entra::Fuente(fuente);
    let id = p.id;
    n.entradas.push((
        id,
        EnFuente {
            fuente,
            url: url.to_owned(),
            origen: "https://foro.example".to_owned(),
            nombre: "Foro de las mareas".to_owned(),
            para,
        },
    ));
    ventana(n).poner_barra();
}

fn un_turno(n: &mut Nav, para: Puerta) {
    let p = primera(n);
    poner(
        p,
        "https://biblioteca.example/reservas",
        "Biblioteca · Entrar",
    );
    let id = p.id;
    n.turnos.push(super::estado::Turno::de_muestra(
        id,
        para,
        "biblioteca.example",
    ));
    ventana(n).poner_barra();
}
