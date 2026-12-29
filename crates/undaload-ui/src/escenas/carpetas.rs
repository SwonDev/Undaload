//! Compartir, en cada una de sus situaciones.

use std::sync::{Arc, LazyLock};

use undaload_compartir::catalogo::{Memoria, Mirada, mirar};
use undaload_compartir::filtro::Cuidado;
use undaload_compartir::invitacion::{Invitacion as Enlace, Quien, Secreto, Usos, ahora};
use undaload_compartir::protocolo::Hola;
use undaload_compartir::raiz::Raiz;
use undaload_compartir::visita::{Ajeno, Escaparate};
use undaload_engines::manager::carpetas::Publicado;
use undaload_engines::store::carpetas::{Carpeta, Con, Invitacion, Recibida, Red};

use crate::carpetas::taller::{DeOtro, Eleccion, Examen, Foto, Igual, Llegada, Marcha, Suya};
use crate::carpetas::{Abierta, Cuadro, Plazo};
use crate::state::{Dialogo, Pantalla, State};

const DIA: i64 = 24 * 60 * 60;

/// Lo que se queda en casa, mirado de verdad en una carpeta de usar y tirar.
fn mirada() -> Igual<Mirada> {
    // Una para todas: se dibujan varias a la vez, y la carpeta es la misma.
    static MIRADA: LazyLock<Arc<Mirada>> = LazyLock::new(|| Arc::new(mirar_la_muestra()));
    Igual(Arc::clone(&MIRADA))
}

fn mirar_la_muestra() -> Mirada {
    let base =
        std::env::temp_dir().join(format!("undaload-escena-carpetas-{}", std::process::id()));
    let _ = std::fs::create_dir_all(base.join("Copia del móvil"));
    for nombre in [
        "playa.jpg",
        "Diario del viaje.pdf",
        "Ruta por el cedro.docx",
        "Cedro.dng",
        ".DS_Store",
        "correo.env",
        "claves del trabajo.kdbx",
        "Copia del móvil/wallet.dat",
        "película.mkv.part",
    ] {
        let _ = std::fs::write(base.join(nombre), b"x");
    }
    for n in 0..20 {
        let _ = std::fs::write(base.join(format!("Garajonay {n:02}.jpg")), b"x");
    }
    let visto = Raiz::nueva(&base)
        .and_then(|r| mirar(&r, &mut Memoria::default(), &|| true))
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(base);
    visto
}

fn ficha(id: i64, nombre: &str, con: Con) -> Carpeta {
    Carpeta {
        id,
        ruta: format!("/Volumes/Viajes/{nombre}").into(),
        solo: None,
        nombre: nombre.to_owned(),
        con,
        red: Red::LaVpn,
        ed2k: false,
        lo_nuevo: true,
        sin_lugar: true,
        parada: false,
        apodo: String::new(),
        creada: ahora().cast_signed() - 9 * DIA,
        dado: 0,
    }
}

fn invitacion(id: i64, carpeta: i64, nombre: &str) -> Invitacion {
    Invitacion {
        id,
        carpeta,
        nombre: nombre.to_owned(),
        creada: ahora().cast_signed() - 6 * DIA,
        caduca: Some(ahora() + 3 * DIA.cast_unsigned()),
        retirada: None,
        visto: None,
        bytes: 0,
        enteros: 0,
        usos: Usos::Muchos,
        entregada: None,
    }
}

fn suya(ficha: Carpeta, marcha: Marcha) -> Suya {
    Suya {
        ficha,
        marcha,
        salen: 1_204,
        bytes: 3_240_000_000,
        con_lugar: 318,
        esperan: 0,
        mirada: mirada(),
        invitaciones: Vec::new(),
        torrents: Vec::new(),
        por: None,
        aviso_ed2k: None,
        sube: 0,
        gente: 0,
    }
}

fn del_verano(marcha: Marcha) -> Suya {
    let marta = Invitacion {
        visto: Some(ahora()),
        bytes: 742_000_000,
        enteros: 211,
        ..invitacion(1, 1, "Marta")
    };
    let trabajo = invitacion(2, 1, "Los del coro");
    let vieja = Invitacion {
        retirada: Some(ahora() - 2 * DIA.cast_unsigned()),
        caduca: None,
        visto: Some(ahora() - 3 * DIA.cast_unsigned()),
        bytes: 12_400_000,
        enteros: 6,
        ..invitacion(3, 1, "")
    };
    let dentro = u32::from(marcha == Marcha::EnMarcha) * 4;
    let mut c = suya(ficha(1, "Verano en Garajonay", Con::Invitados), marcha);
    c.ficha.dado = 754_400_000;
    c.invitaciones = vec![(marta, dentro), (trabajo, 0), (vieja, 0)];
    if dentro > 0 {
        (c.sube, c.gente) = (1_180_000, 1);
    }
    c
}

fn publica(marcha: Marcha) -> Suya {
    let mut c = suya(ficha(2, "Grabaciones de campo", Con::Cualquiera), marcha);
    (c.salen, c.bytes, c.con_lugar) = (86, 11_900_000_000, 0);
    c.ficha.dado = 48_300_000_000;
    if c.marcha == Marcha::EnMarcha {
        (c.sube, c.gente, c.por) = (640_000, 7, Some("utun4".into()));
    }
    c.torrents = [
        ("Aves del barranco", 41, 6_100_000_000),
        ("Mar de fondo", 44, 5_700_000_000),
        ("Léeme.txt", 1, 4_200),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (nombre, archivos, bytes))| Publicado {
        infohash: format!("{i:040}"),
        nombre: nombre.into(),
        bytes,
        archivos,
    })
    .collect();
    c
}

fn recibida(id: i64, nombre: &str, llegada: Llegada) -> DeOtro {
    DeOtro {
        ficha: Recibida {
            id,
            senal: id.to_string(),
            nombre: nombre.to_owned(),
            destino: None,
            creada: ahora().cast_signed(),
            caduca: Some(ahora() + 5 * DIA.cast_unsigned()),
            elegidos: None,
            bajando: false,
            quien: Quien::default(),
        },
        llegada,
        escaparate: None,
        bytes: 0,
        total: 0,
        enteros: 0,
        cuantos: 0,
        baja: 0,
        llega: false,
    }
}

fn del_coro() -> Igual<Escaparate> {
    let archivos: Vec<Ajeno> = (0..34)
        .map(|n| (format!("Ensayos/ensayo {n:02}.m4a"), 18_400_000))
        .chain((0..12).map(|n| (format!("Partituras/pieza {n:02}.pdf"), 640_000)))
        .chain([
            ("Concierto de Navidad.mp4".to_owned(), 1_940_000_000),
            ("Léeme.txt".to_owned(), 1_800),
        ])
        .enumerate()
        .map(|(i, (ruta, tamano))| Ajeno {
            id: i as u32 + 1,
            ruta,
            tamano,
            sello: 0,
        })
        .collect();
    Igual(Arc::new(Escaparate {
        hola: Hola {
            nombre: "Coro de Navidad".into(),
            cuantos: archivos.len() as u64,
            bytes: archivos.iter().map(|a| a.tamano).sum(),
            caduca: None,
            una_vez: false,
        },
        archivos,
        rechazados: 0,
    }))
}

fn poner(s: &mut State, suyas: Vec<Suya>, recibidas: Vec<DeOtro>, abierta: Option<Abierta>) {
    super::equipo(s);
    s.pantalla = Pantalla::Compartir;
    s.carpetas.foto = Foto { suyas, recibidas };
    s.carpetas.sabido = true;
    s.carpetas.abrir(abierta);
}

pub(super) fn vacia(s: &mut State) {
    poner(s, vec![], vec![], None);
}

pub(super) fn lista(s: &mut State) {
    let mut bajando = recibida(1, "Coro de Navidad", Llegada::Bajando);
    (
        bajando.bytes,
        bajando.total,
        bajando.enteros,
        bajando.cuantos,
        bajando.baja,
    ) = (912_000_000, 2_573_280_000, 21, 48, 1_340_000);
    let otras = vec![
        bajando,
        recibida(2, "Recetas de la abuela", Llegada::YaNoVale),
    ];
    poner(
        s,
        vec![del_verano(Marcha::EnMarcha), publica(Marcha::EnMarcha)],
        otras,
        None,
    );
}

fn una(s: &mut State, c: Suya) {
    let abierta = Some(Abierta::Suya(c.ficha.id));
    poner(s, vec![c], vec![], abierta);
}

pub(super) fn preparando(s: &mut State) {
    let mut c = del_verano(Marcha::Entrando(45));
    c.invitaciones.truncate(1);
    c.invitaciones[0].0 = invitacion(1, 1, "Marta");
    c.ficha.dado = 0;
    una(s, c);
}

pub(super) fn en_marcha(s: &mut State) {
    una(s, del_verano(Marcha::EnMarcha));
}

/// Se está viendo qué se ha llevado Marta: lo último, y cuánto hay detrás.
pub(super) fn llevado(s: &mut State) {
    en_marcha(s);
    let hoy = ahora().cast_signed();
    let suyos = [
        "2026/08/Roque de Agando al amanecer.heic",
        "2026/08/Laurisilva con niebla.heic",
        "2026/07/Playa de Santiago.mov",
        "Un nombre muy largo de los que pone la cámara y nadie cambia después, con la fecha y la hora.jpg",
    ];
    let suyos = suyos.iter().zip(0_i64..);
    let suyos = suyos
        .map(|(ruta, i)| ((*ruta).to_owned(), hoy - i * DIA))
        .collect();
    s.carpetas.llevado = Some((1, suyos));
}

pub(super) fn apartados(s: &mut State) {
    let mut c = del_verano(Marcha::EnMarcha);
    c.esperan = 5;
    c.ficha.lo_nuevo = false;
    una(s, c);
    s.carpetas.ver_apartados = true;
}

pub(super) fn a_cualquiera(s: &mut State) {
    una(s, publica(Marcha::EnMarcha));
}

pub(super) fn sin_vpn(s: &mut State) {
    una(s, publica(Marcha::SinVpn));
}

pub(super) fn vpn_caida(s: &mut State) {
    una(s, publica(Marcha::VpnCaida("Proton VPN".into())));
}

/// Los torrents van por un proxy: nadie puede llegar hasta la carpeta.
pub(super) fn por_proxy(s: &mut State) {
    let motivo = undaload_engines::manager::carpetas::SIN_ENTRADA.to_owned();
    una(s, publica(Marcha::Fallo(motivo)));
    (
        s.preferencias.proxy.encendido,
        s.preferencias.proxy.torrents,
    ) = (true, true);
}

pub(super) fn elegir_por_proxy(s: &mut State) {
    let examen = examen("Verano en Garajonay", Cuidado::Ninguno);
    eligiendo(s, examen, Con::Cualquiera, Red::LaVpn);
    (
        s.preferencias.proxy.encendido,
        s.preferencias.proxy.torrents,
    ) = (true, true);
}

pub(super) fn no_esta(s: &mut State) {
    una(s, del_verano(Marcha::NoEsta));
}

pub(super) fn disco_fuera(s: &mut State) {
    una(s, del_verano(Marcha::DiscoFuera("Viajes".into())));
}

pub(super) fn de_otro(s: &mut State) {
    let mut c = recibida(1, "Coro de Navidad", Llegada::Lista);
    c.escaparate = Some(del_coro());
    poner(s, vec![], vec![c], Some(Abierta::DeOtro(1)));
    s.carpetas.marcados.insert("Partituras/".into());
}

pub(super) fn de_otro_bajando(s: &mut State) {
    lista(s);
    s.carpetas.abierta = Some(Abierta::DeOtro(1));
}

fn examen(nombre: &str, cuidado: Cuidado) -> Box<Examen> {
    Box::new(Examen {
        ruta: format!("/Users/ana/{nombre}").into(),
        nombre: nombre.to_owned(),
        cuidado,
        mirada: mirada(),
        bytes: 96_400_000,
        con_lugar: 18,
        renombrados: 2,
        cambian: vec![
            (
                "Fotos de Ana Rivas/barranco.jpg".to_owned(),
                "Fotos de/barranco.jpg".to_owned(),
            ),
            (
                "Billetes Ana Rivas.pdf".to_owned(),
                "Billetes.pdf".to_owned(),
            ),
        ],
        tuneles: vec![crate::la_vpn::de_muestra("utun4", "Proton VPN")],
    })
}

fn eligiendo(s: &mut State, examen: Box<Examen>, con: Con, red: Red) {
    vacia(s);
    s.dialogo = Some(Dialogo::Carpetas(Cuadro::Elegir {
        examen,
        elegido: Eleccion {
            con,
            red,
            ed2k: false,
            lo_nuevo: true,
            sin_lugar: true,
        },
        seguro: false,
        a_la_vista: false,
        ver_apartados: false,
        haciendo: false,
    }));
}

pub(super) fn elegir(s: &mut State) {
    eligiendo(
        s,
        examen("Verano en Garajonay", Cuidado::Ninguno),
        Con::Invitados,
        Red::LaVpn,
    );
}

pub(super) fn elegir_a_cualquiera(s: &mut State) {
    eligiendo(
        s,
        examen("Grabaciones de campo", Cuidado::Ninguno),
        Con::Cualquiera,
        Red::Normal,
    );
}

/// Como sale de fábrica con cualquiera: por la VPN, y sin nada que confirmar.
pub(super) fn elegir_por_la_vpn(s: &mut State) {
    eligiendo(
        s,
        examen("Grabaciones de campo", Cuidado::Ninguno),
        Con::Cualquiera,
        Red::LaVpn,
    );
}

pub(super) fn elegir_documentos(s: &mut State) {
    let entera = Cuidado::DeTodo("Es tu carpeta Documentos entera");
    eligiendo(s, examen("Documentos", entera), Con::Invitados, Red::LaVpn);
}

/// Una sola, sin abrir: lo que queda de panel es agua.
pub(super) fn una_sola(s: &mut State) {
    poner(s, vec![del_verano(Marcha::EnMarcha)], vec![], None);
}

fn para_nuria(marcha: Marcha) -> Suya {
    let mut c = suya(ficha(4, "Concierto de Navidad.mp4", Con::Invitados), marcha);
    (c.salen, c.bytes, c.con_lugar) = (1, 1_940_000_000, 0);
    c.ficha.ruta = "/Users/ana/Movies".into();
    c.ficha.solo = Some("Concierto de Navidad.mp4".into());
    c.invitaciones = vec![(
        Invitacion {
            usos: Usos::Uno(None),
            ..invitacion(9, 4, "Nuria")
        },
        0,
    )];
    c
}

/// Un archivo para una persona, con el enlace hecho y sin que nadie lo haya usado.
pub(super) fn mandado(s: &mut State) {
    una(s, para_nuria(Marcha::EnMarcha));
}

/// Ya se lo ha llevado: el enlace no vale para nadie más.
pub(super) fn entregado(s: &mut State) {
    let mut c = para_nuria(Marcha::SinInvitados);
    let i = &mut c.invitaciones[0].0;
    i.usos = Usos::Uno(Some(Quien([7; 16])));
    (i.visto, i.bytes, i.enteros) = (Some(ahora()), 1_940_000_000, 1);
    (i.retirada, i.entregada) = (Some(ahora()), Some(ahora()));
    c.ficha.dado = 1_940_000_000;
    una(s, c);
}

pub(super) fn mandar(s: &mut State) {
    vacia(s);
    s.dialogo = Some(Dialogo::Carpetas(Cuadro::Mandar {
        ruta: "/Users/ana/Movies/Concierto de Navidad.mp4".into(),
        tamano: 1_940_000_000,
        para: rune::TextEdit::new("Nuria"),
        plazo: Plazo::default(),
        haciendo: false,
    }));
}

pub(super) fn invitar(s: &mut State) {
    en_marcha(s);
    s.dialogo = Some(Dialogo::Carpetas(Cuadro::Invitar {
        carpeta: 1,
        para: rune::TextEdit::new("Los del coro"),
        plazo: Plazo::default(),
        una_vez: false,
        haciendo: false,
    }));
}

pub(super) fn la_invitacion(s: &mut State) {
    en_marcha(s);
    s.dialogo = Some(Dialogo::Carpetas(Cuadro::Invitacion {
        carpeta: 1,
        invitacion: 1,
        // Inventada: no abre nada.
        enlace: Enlace::nueva([7; 32], Secreto([9; 32])).enlace(),
        copiado: true,
        qr: false,
    }));
}

pub(super) fn la_invitacion_en_qr(s: &mut State) {
    la_invitacion(s);
    crate::carpetas::alternar_qr(s);
}

pub(super) fn abrir_invitacion(s: &mut State) {
    vacia(s);
    s.dialogo = Some(Dialogo::Carpetas(Cuadro::Abrir {
        texto: rune::TextEdit::new("undaload:carpeta/AQcHBwcHBwcH"),
        fallo: Some("A la invitación le falta un trozo: cópiala entera".into()),
        haciendo: false,
    }));
}
