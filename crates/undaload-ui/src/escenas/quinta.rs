//! Lo que se cuenta de los puertos del router, los errores por leer y las conversaciones largas.

use std::time::{Duration, UNIX_EPOCH};

use undaload_engines::manager::Abiertos;
use undaload_engines::puertos::{Metodo, Protocolo};

use crate::errores::Sujeto;
use crate::state::{Mensaje, Pantalla, Rol, State, Tono};

use super::{ajustes, descargas, equipo, video};

/// Los de los torrents y los de eD2k, como se ven en Ajustes.
pub(super) fn abiertos() -> Vec<(&'static str, Abiertos)> {
    use Protocolo::{Tcp, Udp};
    let desde = UNIX_EPOCH + Duration::from_secs(crate::consultor::ahora().unsigned_abs());
    let con = |puertos: Vec<(u16, Protocolo)>| Abiertos {
        puertos,
        metodo: Metodo::Upnp,
        desde,
    };
    vec![
        ("torrents", con(vec![(42_011, Tcp), (42_011, Udp)])),
        (
            "eD2k y Kad",
            con(vec![(24_662, Tcp), (24_672, Udp), (24_665, Udp)]),
        ),
    ]
}

pub(super) fn router_apagado(s: &mut State) {
    ajustes(s);
    s.preferencias.abrir_puerto = false;
    s.puertos = None;
    s.abiertos = Some(Vec::new());
}

/// Apagado, pero pedido una vez a mano.
pub(super) fn router_a_mano(s: &mut State) {
    ajustes(s);
    // Sin abrirlos ella, la app no sabe nada de ellos hasta que se le pide.
    s.puertos = None;
    s.abiertos = None;
    s.preferencias.abrir_puerto = false;
}

fn fallar(s: &mut State) {
    descargas(s);
    s.aviso = None;
    for (texto, detalle) in [
        ("No se ha podido mover", "Metropolis.1927.1080p.mkv"),
        ("No se ha podido mover", "Nosferatu.1922.1080p.mkv"),
        ("Se ha llenado el disco", "Haxan.1922.1080p.mkv"),
        (
            "No se ha cambiado el enlace",
            "ubuntu-26.04-desktop-amd64.iso",
        ),
        (
            "No se ha podido enviar a la Papelera",
            "Sintel.2010.2160p.mkv",
        ),
        (
            "El servidor falla ahora; prueba otra vez dentro de un rato (error 503)",
            "libro.epub",
        ),
        ("No se encuentra la carpeta", ""),
        (
            "La página ha contestado algo que no se entiende",
            "Caminandes 3",
        ),
    ] {
        let de = if detalle.is_empty() {
            Sujeto::LaApp
        } else {
            Sujeto::llamado(detalle)
        };
        s.avisar(Tono::Mal(de), texto);
    }
}

/// La persona lo movió con el Finder, y ha hecho doble clic en él.
pub(super) fn archivo_movido(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Biblioteca;
    let ruta = "/tmp/undaload-no-esta/Metropolis.1927.1080p.mkv";
    crate::movido::decir(s, None, std::path::Path::new(ruta));
}

/// Ya han salido los que cabían: queda el que lleva a los demás.
pub(super) fn errores_de_mas(s: &mut State) {
    fallar(s);
    let otros = Some(crate::errores::Lleva::Errores);
    while s.aviso.as_ref().is_some_and(|a| a.lleva != otros) {
        s.pasar_aviso();
    }
}

pub(super) fn errores(s: &mut State) {
    fallar(s);
    // Uno de algo que sigue en la lista, y cada uno a su hora.
    let suya = s.filas().into_iter().find(|f| f.nombre.contains("Harold"));
    s.avisar(
        Tono::Mal(Sujeto::Descarga(suya.expect("la hay").id)),
        "No se ha podido mover",
    );
    a_su_hora(s);
}

fn a_su_hora(s: &mut State) {
    for (i, p) in s.por_leer.iter_mut().rev().enumerate() {
        p.cuando -= i as i64 * 2_220;
    }
    s.ver_errores();
    s.aviso = None;
}

/// Uno solo, de un torrent que aún no se sabe lo que trae.
pub(super) fn error_de_un_alta(s: &mut State) {
    descargas(s);
    s.aviso = None;
    sin_nadie(s);
    a_su_hora(s);
}

fn sin_nadie(s: &mut State) {
    s.avisar(
        Tono::Mal(Sujeto::Alta("y".to_owned())),
        "Todavía nadie lo comparte; sigue buscando sola.",
    );
}

/// Lo mismo, mientras flota.
pub(super) fn error_a_la_vista(s: &mut State) {
    descargas(s);
    s.aviso = None;
    sin_nadie(s);
}

/// De cada clase: lo que se está añadiendo, lo que se ha arreglado solo, lo que ya se quitó, lo parado y un archivo.
pub(super) fn errores_de_cada_clase(s: &mut State) {
    descargas(s);
    s.aviso = None;
    sin_nadie(s);
    let filas = s.filas();
    let con = |nombre: &str| {
        let suya = filas.iter().find(|f| f.nombre.contains(nombre));
        Sujeto::Descarga(suya.expect("la hay").id.clone())
    };
    let baja = filas.iter().find(|f| {
        crate::descarga::situacion(s, f) == crate::descarga::Situacion::Bajando
            && crate::descarga::salida::salida(s, f).is_none()
    });
    let baja = Sujeto::Descarga(baja.expect("una que baja").id.clone());
    s.avisar(Tono::Mal(baja), "El servidor ha dejado de contestar");
    s.avisar(
        Tono::Mal(Sujeto::Descarga("quitada".to_owned())),
        "No se ha podido seguir",
    );
    s.avisar(Tono::Mal(con("Harold")), "No se ha podido mover");
    s.avisar(
        Tono::Mal(Sujeto::archivo(
            "/tmp/undaload-no-esta/Nosferatu.1922.1080p.mkv",
        )),
        "macOS no ha dejado abrirlo",
    );
    // Iban mal cuando se dijo, y una estaba en la lista.
    for p in &mut s.por_leer {
        p.iba_mal |= p.texto.starts_with("El servidor");
        if p.de == Sujeto::Descarga("quitada".to_owned()) {
            (p.estaba, p.detalle) = (true, "El maquinista de La General (1926)".to_owned());
        }
    }
    a_su_hora(s);
}

pub(super) fn errores_muchos(s: &mut State) {
    fallar(s);
    for i in 1..=22 {
        let obra = format!("Las aventuras del príncipe Achmed, parte {i}");
        s.avisar(
            Tono::Mal(Sujeto::llamado(&obra)),
            format!("No se ha podido poner el nombre {i}"),
        );
        // Con el mismo motivo van en una.
        s.avisar(
            Tono::Mal(Sujeto::llamado(&obra)),
            "El disco «Cine» se ha desconectado",
        );
    }
    a_su_hora(s);
}

pub(super) fn conversacion_larga(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Asistente;
    let dicho = |i: usize| {
        if i.is_multiple_of(2) {
            Mensaje::nuevo(Rol::Usuario, format!("¿Y la número {}?", i / 2 + 1))
        } else {
            Mensaje::nuevo(
                Rol::Asistente,
                format!(
                    "La número {} es de dominio público y se puede descargar sin más. Si quieres, te busco \
                     una copia en castellano y te digo cuánto ocupa.",
                    i / 2 + 1
                ),
            )
        }
    };
    s.mensajes = (0..2_000).map(dicho).collect::<Vec<_>>().into();
}

/// Un vídeo del que ya hay otro con el mismo nombre.
pub(super) fn video_repetido(s: &mut State) {
    video(s);
    crate::nombrar::de_muestra(s);
}
