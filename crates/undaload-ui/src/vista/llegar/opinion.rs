//! El botón de pedir otra opinión y lo que ha contestado.

use std::path::Path;

use rune::{El, LiveRegion, Tx, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_sources::opinion::{Opinion, pagina};

use crate::icons;
use crate::llegar::opinion::{self, Paso};
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::marea::olita;
use crate::vista::piezas::{Lado, a_su_columna, dato, estado};

pub(in crate::vista) fn boton(s: &State, l: &Lienzo, ruta: &Path, huella: Option<&str>) -> El {
    let (suya, huella) = (ruta.to_owned(), huella.map(str::to_owned));
    let nombre = crate::llegar::examen::nombre(ruta);
    Button::new(t!("Preguntar a VirusTotal"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(opinion::de(s, ruta) == Some(&Paso::Preguntando))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            opinion::pedir(s, suya.clone(), huella.clone(), tx);
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Pedir a VirusTotal otra opinión sobre {nombre}"
        )))
        .key(format!("otra-opinion-{}", ruta.display()))
}

/// Lo que ha contestado, si se le ha preguntado.
pub(in crate::vista) fn dicha(s: &State, l: &Lienzo, ruta: &Path) -> Option<El> {
    let suya = match opinion::de(s, ruta)? {
        Paso::Preguntando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Preguntando a VirusTotal"))),
        Paso::Fallo(e) => estado(l, &icons::ALERTA, e.clone(), l.tk.warn),
        Paso::Hecha(o, huella) => {
            let (icono, tinta) = match o {
                Opinion::Conocida { malos: 1.., .. } => (&icons::MALWARE, l.tk.bad),
                Opinion::Conocida { raros: 1.., .. } => (&icons::ALERTA, l.tk.warn),
                Opinion::Conocida { .. } => (&icons::HECHO, l.tk.ok),
                Opinion::NoLaConoce => (&icons::DUDOSO, l.tk.tinta[1]),
            };
            let conocida = matches!(o, Opinion::Conocida { .. });
            let ver = pagina(huella).filter(|_| conocida).map(|url| {
                Button::new(t!("Ver quién dice qué"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::navegador::puente::abrir_web(s, &url, tx);
                    })
                    .build(&l.k)
                    .key("ver-en-virustotal")
            });
            col()
                .w_full()
                .gap(4.0)
                .child(estado(l, icono, opinion::dicha(*o), tinta))
                .children(ver.map(|v| row().child(a_su_columna(v, Lado::Izquierdo))))
        }
    };
    Some(
        col()
            .key(format!("opinion-{}", ruta.display()))
            .w_full()
            .live_region(LiveRegion::Polite)
            .child(suya),
    )
}

/// El botón con lo que se envía debajo, para la ficha de un archivo.
pub(in crate::vista) fn en_la_ficha(s: &State, l: &Lienzo, ruta: &Path) -> El {
    col()
        .w_full()
        .gap(6.0)
        .children(dicha(s, l, ruta))
        .child(row().child(a_su_columna(boton(s, l, ruta, None), Lado::Izquierdo)))
        .child(
            dato(
                l,
                t!("Otra opinión, de decenas de antivirus. A VirusTotal, que es de Google, solo le llega un código que lo identifica, nunca el archivo."),
            )
            .max_lines(0),
        )
}
