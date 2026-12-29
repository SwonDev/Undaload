//! Lo que se abre encima de un vídeo mientras se ve, y lo visto.

use std::path::PathBuf;
use std::time::Instant;

use rune::TextEdit;
use undaload_engines::detalle::Archivo;
use undaload_engines::store::Visto;
use undaload_engines::tecnica::{Imagen, Luz, Sonido, Tecnica, Texto};
use undaload_reproductor::{Capitulo, Medidas, Tipo};

use super::{pista, recordar, reproductor, reproductor_siguiente};
use crate::biblioteca::acciones::{Cuadro, cuadro};
use crate::reproduccion::detras::{self, PorVer};
use crate::reproduccion::repetir::Repite;
use crate::reproduccion::{Lista, Salida, aspecto};
use crate::state::State;

const CAPITULOS: [(&str, f64); 9] = [
    ("Prólogo", 0.0),
    ("La ciudad de los hijos", 412.0),
    ("El corazón de la máquina", 1_180.0),
    ("Chapter 04", 2_040.0),
    ("Rotwang", 3_305.0),
    ("El sermón de María en las catacumbas", 4_420.0),
    ("La máquina con forma humana", 5_610.0),
    ("La inundación", 7_020.0),
    ("Mediador", 8_390.0),
];

fn con_capitulos(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        v.capitulos = CAPITULOS
            .map(|(titulo, desde)| Capitulo {
                titulo: Some(titulo.into()),
                desde,
            })
            .to_vec();
    }
}

/// La barra con sus cortes y un trozo marcado, y el capítulo que se señala.
pub fn capitulos(s: &mut State) {
    recordar::previa(s);
    con_capitulos(s);
    if let Some(v) = &mut s.viendo {
        v.repite = Repite::Trozo(5_900.0, 6_700.0);
    }
}

fn salidas(s: &mut State) {
    s.salidas.todas = [
        ("altavoces", "Altavoces del MacBook Pro"),
        ("cascos", "Auriculares del salón"),
        ("tele", "LG OLED65B9 por HDMI"),
    ]
    .map(|(id, nombre)| Salida {
        id: id.into(),
        nombre: nombre.into(),
    })
    .to_vec();
    s.salidas.actual = s.salidas.todas.get(1).cloned();
    s.preferencias.cine.salida = Some(crate::reproduccion::salidas::Elegida {
        id: "cascos".into(),
        nombre: "Auriculares del salón".into(),
    });
}

pub fn suena_por(s: &mut State) {
    reproductor(s);
    salidas(s);
    if let Some(v) = &mut s.viendo {
        v.lista = Some(Lista::Audio);
    }
}

/// La elegida no está enchufada.
pub fn suena_ausente(s: &mut State) {
    suena_por(s);
    s.salidas.todas.remove(1);
    s.salidas.actual = s.salidas.todas.first().cloned();
}

pub fn subtitulos(s: &mut State) {
    reproductor(s);
    s.preferencias.cine.aspecto.letra = "Avenir Next".into();
    aspecto::poner_estilo(s, aspecto::ESTILOS[1]);
    aspecto::abrir(s);
}

/// Los de un Mac con los subtítulos cambiados en Accesibilidad: salen así sin tocar nada.
pub fn subtitulos_del_mac(s: &mut State) {
    use undaload_sistema::accesibilidad::{Pedido, Subtitulos};
    reproductor(s);
    aspecto::pedir_de_muestra(
        s,
        Pedido {
            subtitulos: Some(Subtitulos {
                letra: String::new(),
                color: [255, 221, 64],
                fondo: [12, 24, 72],
                opacidad: 0.8,
                sombra: false,
                tamano: 1.5,
            }),
            ..Pedido::default()
        },
    );
    aspecto::abrir(s);
}

/// Con un sonido que cuenta lo que se ve, puesto.
pub fn con_descripcion(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        for p in v.pistas.iter_mut().filter(|p| p.tipo == Tipo::Audio) {
            p.puesta = false;
        }
        let mut suya = pista(3, Tipo::Audio, "spa", "", true);
        suya.para_ciegos = true;
        v.pistas.push(suya);
    }
}

/// Los de un disco: de ellos solo cambia el tamaño.
pub fn subtitulos_de_disco(s: &mut State) {
    subtitulos(s);
    if let Some(v) = &mut s.viendo {
        for p in v.pistas.iter_mut().filter(|p| p.tipo == Tipo::Subtitulos) {
            p.codec = Some("hdmv_pgs_subtitle".into());
        }
    }
}

pub fn dos_subtitulos(s: &mut State) {
    super::reproductor_subtitulos(s);
    if let Some(v) = &mut s.viendo {
        v.pistas.push(pista(4, Tipo::Subtitulos, "ger", "", false));
        for p in &mut v.pistas {
            p.segunda = p.tipo == Tipo::Subtitulos && p.id == 2;
        }
    }
}

/// El panel de la imagen, con algo cambiado.
pub fn imagen(s: &mut State) {
    reproductor(s);
    crate::reproduccion::revelado::cambiar(s, false, |r| {
        r.brillo = 18;
        r.saturacion = -24;
        r.llenar = true;
        r.forma = Some(16.0 / 9.0);
    });
    s.cine.panel = Some(crate::reproduccion::cine::Panel::Imagen);
}

fn por_ver(titulo: &str) -> PorVer {
    PorVer {
        n: 0,
        descarga: None,
        ruta: Some(PathBuf::from("/Volumes/Cine").join(format!("{titulo}.mkv"))),
        titulo: titulo.into(),
        adulta: false,
        privado: false,
    }
}

pub fn lista(s: &mut State) {
    reproductor(s);
    let suyos = [
        "Nosferatu (1922)",
        "El gabinete del doctor Caligari (1920)",
        "Pioneros del cine · T1 · E4",
        "La pasión de Juana de Arco (1928), restaurada por la Filmoteca con su partitura original",
        "Viaje a la Luna (1902)",
    ];
    detras::a_continuacion(s, suyos.map(por_ver).into());
    s.pasar_aviso();
    s.cine.lista = true;
}

pub fn lista_vacia(s: &mut State) {
    reproductor_siguiente(s);
    if let Some(v) = &mut s.viendo {
        v.acabado = false;
        v.mostrar(900.0, 3_118.0, 1.0);
    }
    s.cine.lista = true;
}

pub fn minuto(s: &mut State) {
    reproductor(s);
    s.cine.minuto = Some(TextEdit::new("1:05:30"));
}

pub fn minuto_fuera(s: &mut State) {
    reproductor(s);
    s.cine.minuto = Some(TextEdit::new("190"));
}

pub fn datos(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.medidas = Some(Box::new(Medidas {
            envase: Some("mkv".into()),
            imagen: Some([1_440, 1_080]),
            codec: Some("hevc".into()),
            por_el_chip: true,
            bits: Some(10),
            fotogramas: Some(24_000.0 / 1_001.0),
            caudal_imagen: Some(8_430_000.0),
            sonido: Some("flac".into()),
            muestreo: Some(48_000),
            canales: Some(6),
            caudal_sonido: Some(1_530_000.0),
            por_delante: Some(42.6),
            ..Medidas::default()
        }));
    }
}

/// Acaba uno y el siguiente está a punto de empezar.
pub fn cuenta(s: &mut State) {
    reproductor_siguiente(s);
    detras::contar_de_muestra(s, Some(Instant::now() + detras::ESPERA));
}

/// Lleva muchos seguidos sin que nadie toque nada.
pub fn sigues(s: &mut State) {
    reproductor_siguiente(s);
    detras::contar_de_muestra(s, None);
}

fn pelicula() -> Tecnica {
    Tecnica {
        segundos: Some(8_954.0),
        caudal: Some(8_430),
        imagen: Some(Imagen {
            codec: "hevc".into(),
            ancho: 1_440,
            alto: 1_080,
            fotogramas: Some(23.98),
            bits: 10,
            luz: Luz::Hdr10,
            entrelazada: false,
        }),
        sonidos: vec![
            Sonido {
                codec: "eac3".into(),
                idioma: Some("ger".into()),
                canales: 6,
                hercios: Some(48_000),
                caudal: Some(768),
                envolvente: true,
            },
            Sonido {
                codec: "aac".into(),
                idioma: Some("spa".into()),
                canales: 2,
                hercios: Some(48_000),
                caudal: Some(192),
                envolvente: false,
            },
        ],
        textos: ["spa", "eng", "ger"]
            .map(|i| Texto {
                codec: "subrip".into(),
                idioma: Some(i.into()),
            })
            .to_vec(),
        capitulos: 9,
    }
}

/// La ficha de una película, con lo que lleva dentro.
pub fn tecnica(s: &mut State) {
    super::biblioteca::con_ficha(s);
    let entradas = &s.biblioteca.entradas;
    let Some(e) = entradas.iter().find(|e| e.titulo.starts_with("Metropolis")) else {
        return;
    };
    let (clave, id) = (e.clave.clone(), e.ids[0]);
    let ruta = s.biblioteca.ficha(id).map(|f| f.e.ruta.clone());
    s.biblioteca.abierta = Some(clave);
    if let Some(ruta) = ruta {
        s.cine.tecnicas.poner(ruta, Some(pelicula()));
    }
    s.cine.tecnicas.abierta = true;
}

pub fn vistos(s: &mut State) {
    let ahora = crate::consultor::ahora();
    let cosas = [
        ("Silo · T2 · E5", 3_600),
        ("Silo · T2 · E4", 7_000),
        ("Metropolis (1927)", 26 * 3_600),
        ("Nosferatu (1922)", 5 * 86_400),
        ("El gabinete del doctor Caligari (1920)", 5 * 86_400 + 9_000),
        ("Pioneros del cine · T1 · E3", 40 * 86_400),
    ];
    let marcas = cosas.map(|(titulo, hace)| {
        let visto = Visto {
            visto: true,
            cuando: ahora - hace,
            titulo: titulo.into(),
            ..Visto::default()
        };
        (titulo.to_owned(), visto)
    });
    s.vistos.poner_de_muestra(marcas);
    cuadro(s, Cuadro::Vistos);
}

/// Con muchos idiomas: cada uno con su nombre y el de la persona, el primero.
pub fn idiomas(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.pistas.retain(|p| p.tipo != Tipo::Subtitulos);
        let suyos = [
            "en", "de", "es", "fr", "it", "pt-BR", "nl", "swe", "da", "fi", "no",
        ];
        for (i, id) in suyos.iter().zip(1..) {
            v.pistas
                .push(pista(id, Tipo::Subtitulos, i, "full", *i == "es"));
        }
        v.pistas
            .push(pista(12, Tipo::Subtitulos, "es", "Forced", false));
        v.lista = Some(Lista::Subtitulos);
    }
}

/// Lo que se ve un momento al pulsar la S.
pub fn letrero(s: &mut State) {
    idiomas(s);
    crate::reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(3));
}

/// Una película suelta que no trae ninguno: el botón los busca.
pub fn sin_subtitulos(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.pistas.retain(|p| p.tipo != Tipo::Subtitulos);
    }
}

/// Sin ninguno y sin cuenta para buscarlos: se pueden poner de otro archivo o sacarlos del sonido.
pub fn del_sonido(s: &mut State) {
    sin_subtitulos(s);
    s.lengua = crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas {
        oye: ["en_US", "es_ES", "de_DE"].map(str::to_owned).to_vec(),
        traduce: ["en", "es", "de", "zh"].map(str::to_owned).to_vec(),
    });
    if let Some(v) = &mut s.viendo {
        v.archivos = vec![Archivo {
            indice: 0,
            ruta: PathBuf::from("Metropolis (1927).mkv"),
            tamano: 1,
            bajado: 1,
            elegido: true,
            prioritario: false,
            recuperable: None,
        }];
    }
    s.cine.panel = Some(crate::reproduccion::cine::Panel::Traer);
}

/// A medio escuchar.
pub fn oyendo(s: &mut State) {
    del_sonido(s);
    if let Some(v) = &mut s.viendo {
        v.oido = Some(crate::reproduccion::oido::Oyendo::de_muestra(0.42));
    }
}

/// Los de otro archivo, que no está en Unicode, y al final de la lista cómo poner más.
pub fn de_otro_archivo(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.lista = Some(Lista::Subtitulos);
        v.pausa = true;
        for p in v.pistas.iter_mut().filter(|p| p.tipo == Tipo::Subtitulos) {
            p.puesta = false;
        }
        let mut suya = pista(4, Tipo::Subtitulos, "rus", "Metropolis restaurada", true);
        suya.origen = Some("http://127.0.0.1/ruso.srt".into());
        v.pistas.push(suya);
        let mut suya = pista(5, Tipo::Subtitulos, "spa", "Automáticos", false);
        suya.origen = Some("http://127.0.0.1/es.srt".into());
        v.pistas.push(suya);
    }
}

/// Unos subtítulos a punto de caer encima del vídeo.
pub fn soltar_encima(s: &mut State) {
    reproductor(s);
    s.arrastrando = true;
}

/// Buscar subtítulos fuera sin ninguna cuenta.
pub fn traer_sin_cuenta(s: &mut State) {
    use crate::reproduccion::cine::Panel;
    reproductor(s);
    s.cine.panel = Some(Panel::Traer);
}

/// Ha llegado la cabecera: se ofrece saltarla.
pub fn cabecera(s: &mut State) {
    use crate::reproduccion::tramos::{Que, Tramo, Tramos};
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.pausa = false;
        v.tramos = Tramos::sabidos(vec![Tramo {
            que: Que::Cabecera,
            desde: v.segundo_de_verdad() - 2.0,
            hasta: v.segundo_de_verdad() + 80.0,
        }]);
    }
}

/// Han llegado los créditos y hay otro episodio detrás.
pub fn creditos(s: &mut State) {
    use crate::reproduccion::tramos::{Que, Tramo, Tramos};
    reproductor_siguiente(s);
    if let Some(v) = &mut s.viendo {
        let dura = v.duracion.unwrap_or(3_118.0);
        (v.pausa, v.acabado) = (false, false);
        v.mostrar(dura - 60.0, dura, 1.0);
        v.tramos = Tramos::sabidos(vec![Tramo {
            que: Que::Creditos,
            desde: dura - 64.0,
            hasta: dura,
        }]);
    }
}

/// Un vídeo en su propia ventana: `--window otra`. En la de la app hay otro.
pub fn otra(s: &mut State) {
    reproductor_siguiente(s);
    crate::reproduccion::otras::de_muestra(s, true);
    recordar::previa(s);
}

pub fn otra_quieta(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.pausa = false;
    }
    crate::reproduccion::otras::de_muestra(s, false);
}

pub fn otra_fallo(s: &mut State) {
    super::reproductor_fallo(s);
    crate::reproduccion::otras::de_muestra(s, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{self, Sobre};

    /// Lo que lleva el del botón derecho, también dentro de sus líneas.
    #[test]
    fn el_menu_del_boton_derecho_lleva_lo_que_se_puede_hacer_con_ese_video() {
        let mut s = State::default();
        reproductor(&mut s);
        salidas(&mut s);
        let titulos = |s: &State| -> Vec<String> {
            let menu = menus::hoja(s, &Sobre::Cine).para_macos();
            menu.validate(&mut Default::default()).expect("sin repetir");
            menus::elegibles(&menu)
        };
        let sin = titulos(&s);
        for que in [
            "Pausar",
            "Ir a un minuto…",
            "Por donde suene el Mac",
            "No parar solo",
        ] {
            assert!(sin.iter().any(|t| t == que), "{que}: {sin:?}");
        }
        assert!(
            !sin.iter().any(|t| t.contains("apítulo")),
            "no tiene: {sin:?}"
        );
        con_capitulos(&mut s);
        let con = titulos(&s);
        assert!(con.contains(&"Capítulo siguiente".to_owned()));
        // En la tele no hay imágenes sueltas ni otra salida.
        assert!(
            menus::hoja(&s, &Sobre::Cine)
                .para_macos()
                .find("salida:cascos")
                .is_some_and(|i| i.is_checked())
        );
    }
}
