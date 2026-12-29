//! Los cuadros de casa: a quién se manda, quién manda, y los códigos.

use crate::idioma::text;
use rune::{Align, El, LiveRegion, TextEdit, TextStyle, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput};
use undaload_casa::INTENTOS;
use undaload_casa::pagina::{Enlace, Espera};
use undaload_casa::vecindad::{Aparato, Como, Paso, Respuesta};

use super::super::Lienzo;
use super::super::carpetas::cuadros::codigo;
use super::super::dialogos::{
    Partes, alto_del_cuerpo, botones, cerrar_y_ya, con_salida, hueco, pie,
};
use super::super::marea::olita;
use super::super::piezas::{ayuda, dato, estado, linea, principal};
use super::super::trama::{Agua, tramado};
use super::{dibujo_de, que_es};
use crate::casa::{self, Cuadro, Emparejar, Lejos};
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State, Tono};
use crate::vista::dialogos::por_dentro;
use crate::vista::tira::{self, Cabida};

pub(in crate::vista) fn partes(s: &State, l: &Lienzo, c: &Cuadro) -> Partes {
    match c {
        Cuadro::Enviar {
            rutas,
            titulo,
            bytes,
            ancla,
            lejos,
        } => enviar(s, l, (rutas, titulo, *lejos), *bytes, ancla.as_deref()),
        Cuadro::Clave { a, clave, mal, .. } => pide_clave(l, a, clave, *mal),
        Cuadro::Piden(id) => piden(s, l, *id),
        Cuadro::Numero(e) => numero(s, l, e),
        Cuadro::Movil(enlace) => movil(s, l, enlace),
        Cuadro::Aceptar(e) => aceptar(l, e),
        Cuadro::Invitado { enlace, lleva } => invitado(s, l, enlace, lleva.as_deref()),
        Cuadro::PorEnlace {
            titulo,
            bytes,
            fase,
            ..
        } => super::por_enlace::cuadro(l, (titulo, *bytes), fase),
        Cuadro::Direccion {
            texto,
            fallo,
            llamando,
        } => direccion(s, l, texto, fallo.as_deref(), *llamando),
        Cuadro::Nombre(texto) => nombre(l, texto),
    }
}

fn parrafo(l: &Lienzo, dicho: impl Into<String>) -> El {
    text(dicho.into())
        .font(l.k.ty.ui)
        .color(l.tk.tinta[1])
        .wrap()
}

fn lo_principal(
    l: &Lienzo,
    clave: &'static str,
    nombre: &str,
    hacer: impl Fn(&mut State) + 'static,
) -> El {
    Button::new(crate::idioma::dicho(nombre.to_owned()))
        .skin(principal(&l.k, &l.tk))
        .on_press(move |s: &mut State| hacer(s))
        .build(&l.k)
        .key(clave)
}

/// Un campo con su nombre encima, que se edita donde diga `cual`.
fn campo(
    l: &Lienzo,
    clave: &'static str,
    nombre: &'static str,
    ejemplo: &str,
    texto: &TextEdit,
    enviar: fn(&mut State),
) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(nombre).font(l.k.ty.text_small).color(l.tk.tinta[1]))
        .child(hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(crate::idioma::dicho(nombre))
                .placeholder(ayuda(ejemplo))
                .width(None)
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Casa(
                        Cuadro::Clave { clave: texto, .. }
                        | Cuadro::Direccion { texto, .. }
                        | Cuadro::Nombre(texto),
                    )) => texto,
                    _ => &mut s.consulta,
                })
                .on_submit(move |s: &mut State, _: &mut Tx| enviar(s))
                .build(&l.k)
                .key(clave),
        ))
}

/// A quién: los de casa, uno que no tiene nada o alguien que está lejos.
fn enviar(
    s: &State,
    l: &Lienzo,
    (rutas, titulo, lejos): (&[std::path::PathBuf], &str, Option<Lejos>),
    bytes: Option<u64>,
    ancla: Option<&str>,
) -> Partes {
    let c = &s.casa;
    let mut cuerpo = col().w_full().gap(14.0).child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(icon(&icons::DOCUMENTO, 18.0).color(l.tk.tinta[1]))
            .child(
                text(titulo.to_owned())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .children(bytes.map(|n| dato(l, formato::tamano(n)))),
    );
    if c.encendida() {
        let mut lista = col().w_full();
        let mut alguno = false;
        for a in c.presentes().filter(|a| a.cifrado) {
            if alguno {
                lista = lista.child(linea(l));
            }
            alguno = true;
            lista = lista.child(a_uno(s, l, a, rutas));
        }
        cuerpo = cuerpo.child(if alguno {
            lista
        } else if let Some(falla) = super::que_falla(s, l) {
            falla
        } else {
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .role("status")
                .child(olita(l))
                .child(
                    parrafo(
                        l,
                        t!("Buscando. Abre Undaload o LocalSend en el otro aparato, en esta misma red."),
                    )
                    .shrink(),
                )
        });
    } else {
        cuerpo = cuerpo
            .child(parrafo(
                l,
                t!("Para verlos hay que mirar quién hay en tu red. Es solo en casa, y se apaga cuando quieras \
                 en Compartir. macOS puede pedirte permiso."),
            ))
            .child(
                row().child(
                    Button::new(t!("Ver los aparatos de casa"))
                        .on_press(|s: &mut State| casa::encender(s, true))
                        .build(&l.k)
                        .key("encender-para-enviar"),
                ),
            );
    }
    let (suyas, uno) = (rutas.to_vec(), rutas.first().cloned());
    let por_enlace = rutas.to_vec();
    let con_otra = ancla.map(|ancla| {
        let (ancla, rutas, titulo) = (ancla.to_owned(), rutas.to_vec(), titulo.to_owned());
        Button::new(t!("AirDrop, Mensajes y más"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.dialogo = None;
                crate::entregar::con_macos(tx, rutas.clone(), ancla.clone(), titulo.clone());
            })
            .build(&l.k)
            .key("enviar-con-macos")
    });
    // Los dos que se abren en un navegador, uno debajo del otro: se distinguen de un vistazo.
    let en_un_navegador = col()
        .items_start()
        .gap(8.0)
        .child(
            Button::new(t!("Un código, en tu misma red"))
                .variant(ButtonVariant::Ghost)
                .icon(&icons::MUNDO)
                .on_press(move |s: &mut State| casa::invitar(s, suyas.clone()))
                .build(&l.k)
                .help(t!(
                    "Se escanea y abre una página desde la que se descarga, sin instalar nada"
                ))
                .key("enviar-a-un-navegador"),
        )
        .child(
            Button::new(t!("Un enlace, para quien no tiene Undaload"))
                .variant(ButtonVariant::Ghost)
                .icon(&icons::MUNDO)
                .on_press(move |s: &mut State| {
                    crate::por_enlace::proponer(s, por_enlace.clone(), bytes);
                })
                .build(&l.k)
                .help(t!("Lo abre en su navegador, esté donde esté, y lo guarda"))
                .key("enviar-por-enlace"),
        );
    let otras = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .children(con_otra)
        // Lejos va por Tor y de uno en uno.
        .children(uno.zip(lejos).map(|(ruta, lejos)| {
            let ayuda = match lejos {
                Lejos::Archivo => {
                    t!("Un enlace que vale una vez y caduca. Va cifrado por la red Tor")
                }
                Lejos::Carpeta => {
                    t!("Una invitación para cada persona. Va cifrada por la red Tor")
                }
            };
            Button::new(t!("A alguien que está lejos"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    s.dialogo = None;
                    match lejos {
                        Lejos::Archivo => crate::carpetas::proponer_mandar(s, ruta.clone()),
                        Lejos::Carpeta => crate::carpetas::proponer(s, ruta.clone()),
                    }
                })
                .build(&l.k)
                .help(ayuda)
                .key("enviar-lejos")
        }));
    (
        t!("Mandar a otro aparato"),
        t!("Va directo por tu red, cifrado y sin pasar por Internet."),
        cuerpo.child(linea(l)).child(
            col()
                .w_full()
                .ml(-10.0)
                .gap(8.0)
                .child(otras)
                .child(en_un_navegador),
        ),
        cerrar_y_ya(l),
    )
}

fn a_uno(s: &State, l: &Lienzo, a: &Aparato, rutas: &[std::path::PathBuf]) -> El {
    let (huella, rutas) = (a.huella, rutas.to_vec());
    let (_, dibujo) = dibujo_de(a.clase);
    row()
        .key(format!("enviar-a-{huella}"))
        .w_full()
        .py(8.0)
        .px(8.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "Mandarlo a {}. {}",
            a.nombre,
            que_es(s, a)
        )))
        .on_press(move |s: &mut State| casa::enviar(s, huella, rutas.clone(), None))
        .child(tramado(
            s,
            l,
            dibujo,
            32.0,
            l.tk.tinta[0],
            (0.5, Agua::Marea),
            &format!("enviar-{huella}"),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(a.nombre.clone())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, que_es(s, a)).truncate()),
        )
}

fn pide_clave(l: &Lienzo, a: &Aparato, clave: &TextEdit, mal: bool) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(campo(
            l,
            "clave-de-casa",
            t!("Su clave"),
            t!("La que ha puesto en su LocalSend"),
            clave,
            casa::enviar_con_clave,
        ))
        .children(mal.then(|| {
            estado(
                l,
                &icons::ALERTA,
                tf!("Esa no es la de {}", a.nombre),
                l.tk.bad,
            )
        }));
    (
        t!("Pide una clave para recibir"),
        t!("Está en los ajustes de su LocalSend, en «Requerir PIN»."),
        cuerpo,
        botones(
            l,
            Button::new(t!("Mandarlo"))
                .skin(principal(&l.k, &l.tk))
                .aria_disabled(clave.text.trim().is_empty())
                .on_press(|s: &mut State| casa::enviar_con_clave(s))
                .build(&l.k)
                .key("mandar-con-clave"),
        ),
    )
}

fn boton_no(l: &Lienzo, nombre: &'static str, hacer: impl Fn(&mut State) + 'static) -> El {
    Button::new(crate::idioma::dicho(nombre))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| hacer(s))
        .build(&l.k)
        .key("casa-no")
}

fn piden(s: &State, l: &Lienzo, id: u64) -> Partes {
    let hay = s.casa.gente.peticiones.iter().find(|p| p.id == id);
    let Some(p) = hay else {
        return (t!("Ya no espera"), "", el(), cerrar_y_ya(l));
    };
    let (_, dibujo) = dibujo_de(p.de.clase);
    let mut cuerpo = col().w_full().gap(14.0).child(
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(tramado(
                s,
                l,
                dibujo,
                40.0,
                l.tk.tinta[0],
                (0.5, Agua::Marea),
                &format!("pide-{id}"),
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(p.de.nombre.clone())
                            .font(l.k.ty.body_medium)
                            .color(l.tk.tinta[0])
                            .truncate(),
                    )
                    .child(
                        // De un navegador no hay huella que comparar: solo consta que tiene el enlace.
                        dato(
                            l,
                            if p.de_paso {
                                t!("Ha abierto el enlace que le has dado").to_owned()
                            } else {
                                tf!("Huella {}", p.de.huella.a_la_vista())
                            },
                        )
                        .wrap()
                        .max_lines(2),
                    ),
            ),
    );
    if let Some(texto) = &p.texto {
        let enlace = crate::enlace::Enlace::de_fuera(texto).is_some();
        cuerpo = cuerpo.child(
            text(formato::partible(texto))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .selectable(true)
                .wrap_anywhere()
                .max_lines(12),
        );
        let boton = if enlace {
            lo_principal(l, "aceptar-enlace", t!("Añadirlo"), move |s| {
                casa::responder(s, id, Respuesta::Si);
            })
        } else {
            let texto = texto.clone();
            Button::new(t!("Copiarlo"))
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(texto.clone());
                    casa::responder(s, id, Respuesta::Si);
                })
                .build(&l.k)
                .key("copiar-mensaje")
        };
        let descartar = boton_no(l, t!("Descartarlo"), move |s| {
            casa::responder(s, id, Respuesta::No);
        });
        let pie = pie(l, vec![descartar], boton);
        let titulo = if enlace {
            t!("Te manda un enlace")
        } else {
            t!("Te manda un mensaje")
        };
        return (titulo, t!("Comprueba que sabes de quién es."), cuerpo, pie);
    }
    let mas = p.archivos.saturating_sub(p.muestra.len());
    cuerpo = cuerpo
        .child(
            col()
                .w_full()
                .gap(4.0)
                .children(p.muestra.iter().map(|n| {
                    text(n.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                }))
                .children((mas > 0).then(|| {
                    dato(l, tf!("y {} más", formato::cantidad(mas as u64)))
                })),
        )
        .child(parrafo(
            l,
            tf!(
                "{} en total. Se guarda en tu carpeta de descargas y se analiza antes de poder abrirlo.",
                formato::tamano(p.bytes)
            ),
        ));
    let rechazar = boton_no(l, t!("Rechazar"), move |s| {
        casa::responder(s, id, Respuesta::No);
    });
    let siempre = (!p.de_paso).then(|| {
        Button::new(t!("Siempre de este aparato"))
            .on_press(move |s: &mut State| casa::responder(s, id, Respuesta::Siempre))
            .build(&l.k)
            .key("aceptar-siempre")
    });
    let recibir = lo_principal(l, "aceptar-peticion", t!("Recibir"), move |s| {
        casa::responder(s, id, Respuesta::Si);
    });
    let otros = [Some(rechazar), siempre].into_iter().flatten().collect();
    let pie = pie(l, otros, recibir);
    (
        if p.archivos == 1 {
            t!("¿Recibir este archivo?")
        } else {
            t!("¿Recibir estos archivos?")
        },
        t!("Comprueba que sabes de quién es."),
        cuerpo,
        pie,
    )
}

/// Un renglón que se lee solo cuando cambia.
fn aviso_del_numero(l: &Lienzo, dicho: String, mal: bool) -> El {
    let que = if mal {
        estado(l, &icons::ALERTA, dicho, l.tk.bad)
    } else {
        parrafo(l, dicho).align(Align::Center)
    };
    row()
        .key("aviso-del-numero")
        .w_full()
        .max_w(340.0)
        .justify_center()
        .live_region(LiveRegion::Polite)
        .child(que.shrink())
}

/// Mientras se espera a que pase algo.
fn esperando(l: &Lienzo, dicho: String) -> El {
    row()
        .key("esperando-el-numero")
        .w_full()
        .max_w(340.0)
        .gap(10.0)
        .items_center()
        .justify_center()
        .role("status")
        .live_region(LiveRegion::Polite)
        .child(olita(l))
        .child(parrafo(l, dicho).shrink())
}

/// En un Mac sale el número y en el otro se escribe.
fn numero(s: &State, l: &Lienzo, e: &Emparejar) -> Partes {
    if let Some(como) = e.fin {
        return numero_acabado(s, l, e, como);
    }
    let paso = s.casa.gente.pareja.as_ref().map(|p| &p.paso);
    if e.escribe {
        return escribir_numero(l, e, paso);
    }
    textos! { const LUEGO: &str = t!("Una vez emparejados, lo que manden entra sin preguntar."); }
    let otro = &e.con.nombre;
    let (titulo, cuerpo, pie) = match paso {
        Some(Paso::Ensena { numero, quedan }) => {
            let sueltas: Vec<String> = numero.cifras().chars().map(String::from).collect();
            let dicho = match *quedan {
                INTENTOS => tf!("En {otro} ha salido un cuadro para escribirlo."),
                1 => tf!("En {otro} lo han escrito mal. Queda un intento."),
                n => tf!("En {otro} lo han escrito mal. Quedan {n} intentos."),
            };
            let cuerpo = col()
                .child(
                    text(numero.leido())
                        .font(l.k.text(TextStyle::new(40.0, 350.0)))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0])
                        // Cifra a cifra: de corrido se leería como una cantidad.
                        .label(crate::idioma::dicho(tf!("Número: {}", sueltas.join(" ")))),
                )
                .child(aviso_del_numero(l, dicho, *quedan < INTENTOS));
            (t!("Escribe este número en el otro Mac"), cuerpo, None)
        }
        Some(Paso::Confirma) => (
            t!("Ya lo han escrito"),
            col().child(aviso_del_numero(
                l,
                tf!("En {otro} han puesto el número bien. Falta que lo confirmes."),
                false,
            )),
            Some(lo_principal(
                l,
                "confirmar-pareja",
                t!("Emparejar"),
                casa::confirmar_pareja,
            )),
        ),
        Some(_) => (
            t!("Ya lo han escrito"),
            col().child(esperando(l, tf!("Diciéndoselo a {otro}"))),
            None,
        ),
        // Ya no hay ninguna y falta un instante para saber en qué ha quedado.
        None => (t!("Emparejar"), el(), None),
    };
    (
        titulo,
        *LUEGO,
        cuerpo.w_full().gap(12.0).items_center(),
        botones(l, pie),
    )
}

/// El lado que escribe. Solo sabe del número lo que se pone aquí.
fn escribir_numero(l: &Lienzo, e: &Emparejar, paso: Option<&Paso>) -> Partes {
    let otro = e.el_otro();
    let nombre = tf!("El número que sale en {otro}");
    let cifras = casa::cifras_de(&e.texto.text);
    let (abierto, mal) = match paso {
        Some(Paso::Escribe { quedan }) => {
            let mal = if cifras.len() > 6 {
                Some(t!("Son seis cifras, y ahí hay más.").to_owned())
            } else if *quedan == INTENTOS || !cifras.is_empty() && cifras != e.malo {
                None
            } else if !cifras.is_empty() {
                Some(t!("Ese ya lo has probado, y no era.").to_owned())
            } else if *quedan == 1 {
                Some(t!("Ese no es. Queda un intento.").to_owned())
            } else {
                Some(tf!("Ese no es. Quedan {quedan} intentos."))
            };
            (true, mal)
        }
        _ => (false, None),
    };
    let grande = l.k.text(TextStyle::new(28.0, 400.0));
    let mut campo = TextInput::new(&e.texto)
        .plain()
        .label(crate::idioma::dicho(nombre.clone()))
        .description(t!("Seis cifras"))
        .width(None)
        .text_style(grande)
        // Vacío no: saldría la ayuda en rojo, que no es lo que está mal.
        .invalid(mal.is_some() && !cifras.is_empty())
        .read_only(!abierto)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Casa(Cuadro::Numero(e))) => &mut e.texto,
            _ => &mut s.consulta,
        })
        .on_change(|s: &mut State, _: &mut Tx| casa::al_escribir_numero(s));
    if let Some(mal) = &mal {
        campo = campo.description(mal.clone());
    }
    let debajo = match (paso, mal) {
        (_, Some(mal)) => aviso_del_numero(l, mal, true),
        (Some(Paso::Falta), _) => esperando(l, tf!("Es ese. Falta que lo confirmen en {otro}.")),
        (Some(Paso::Escribe { .. }), None) => el(),
        _ => esperando(l, t!("Comprobando").to_owned()),
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(parrafo(l, nombre).align(Align::Center).max_w(340.0))
        .child(
            hueco(
                l,
                campo
                    .build(&l.k)
                    .font_features([(*b"tnum", 1)])
                    .key(casa::NUMERO),
            )
            // Lo justo para «482 913»: el campo empieza por la izquierda, y con más aire se vería descentrado.
            .w(l.k.text_size(168.0)),
        )
        .child(debajo);
    (
        t!("Escribe el número del otro Mac"),
        t!(
            "Así se sabe que es él y no otro que se le parece. Después, lo que mande entra sin preguntar."
        ),
        cuerpo,
        botones(l, None),
    )
}

fn numero_acabado(s: &State, l: &Lienzo, e: &Emparejar, como: Como) -> Partes {
    let otro = if e.escribe {
        e.el_otro()
    } else {
        e.con.nombre.clone()
    };
    let (titulo, dicho) = match (como, e.escribe) {
        (Como::Hecha, _) => (
            t!("Emparejados"),
            tf!("{otro} es de confianza: lo que mande entra sin preguntar."),
        ),
        (Como::Agotada, true) => (
            t!("Ese número ya no vale"),
            tf!(
                "Se ha escrito mal tres veces. Vuelve a pulsar «Emparejar» en {otro} y saldrá otro."
            ),
        ),
        (Como::Agotada, false) => (
            t!("Ese número ya no vale"),
            tf!("En {otro} se ha escrito mal tres veces."),
        ),
        (_, true) => (
            t!("Se ha pasado el tiempo"),
            tf!("Vuelve a pulsar «Emparejar» en {otro} y saldrá otro número."),
        ),
        (_, false) => (
            t!("Se ha pasado el tiempo"),
            tf!("En {otro} no se ha escrito a tiempo."),
        ),
    };
    let hecha = como == Como::Hecha;
    let dibujo = if hecha {
        // Los dos, uno al lado del otro y llenos: ya están unidos.
        let uno = |de: &str| {
            let lleno = (1.0, Agua::Marea);
            tramado(
                s,
                l,
                &icons::grande::PORTATIL,
                48.0,
                l.tk.tinta[0],
                lleno,
                de,
            )
        };
        row()
            .gap(10.0)
            .child(el().key("este").child(uno("emparejado-aqui")))
            .child(el().key("el-otro").child(uno(&otro)))
    } else {
        icon(&icons::ALERTA, 28.0).color(l.tk.warn)
    };
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(dibujo)
        .child(aviso_del_numero(l, dicho, false));
    // Empezar otra vez solo se puede donde sale el número.
    let seguir = (!hecha && !e.escribe)
        .then(|| lo_principal(l, "otro-numero", t!("Sacar otro número"), casa::otro_numero));
    (titulo, "", cuerpo, con_salida(l, t!("Cerrar"), seguir))
}

fn paso(l: &Lienzo, n: usize, dicho: &str) -> El {
    row()
        .key(format!("paso-{n}"))
        .role("listitem")
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            text(n.to_string())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                // Que el texto empiece en el mismo sitio tras un uno que tras un dos.
                .w(9.0),
        )
        .child(parrafo(l, dicho).grow(1.0).min_w(0.0))
}

/// Por qué red se enseña, si hay varias de verdad: la de fuera puede estar en la otra.
fn por_que_red(s: &State, l: &Lienzo) -> Option<El> {
    let hay = &s.casa.web.ofrecidas;
    let puesta = s.casa.donde_se_ensena()?.ip;
    if hay.len() < 2 {
        return None;
    }
    let nombres: Vec<String> = hay
        .iter()
        .map(|d| {
            let otra = hay.iter().any(|o| o.ip != d.ip && o.nombre == d.nombre);
            if otra {
                format!("{} · {}", d.nombre, d.ip)
            } else {
                d.nombre.clone()
            }
        })
        .collect();
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let ips: Vec<_> = hay.iter().map(|d| d.ip).collect();
    let cual = ips.iter().position(|ip| *ip == puesta);
    Some(
        col()
            .key("por-que-red")
            .w_full()
            .gap(6.0)
            .items_center()
            .child(dato(l, t!("El otro aparato está en la red de")))
            .child(tira::elegir(
                l,
                t!("En qué red está el otro aparato"),
                &nombres,
                None,
                cual,
                Cabida::Hasta(por_dentro(l)),
                move |s, i, _| {
                    if let Some(ip) = ips.get(i) {
                        casa::elegir_red(s, *ip);
                    }
                },
            )),
    )
}

/// Lo que hace falta saber para mandar una foto. Comparar la huella queda a mano, y a la vista donde aún no ha
/// entrado nadie.
fn para_un_invitado(s: &State, l: &Lienzo, deja: bool) -> El {
    let abierto = s.casa.huella_a_la_vista;
    let titulo = row()
        .key("comparar-la-huella")
        .role("button")
        .label(t!("En una wifi que no es tuya, compara antes la huella"))
        .expanded(abierto)
        .w_full()
        .mx(-8.0)
        .px(8.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
        .press_fill(l.tk.fill[2])
        .on_press(|s: &mut State| s.casa.huella_a_la_vista = !s.casa.huella_a_la_vista)
        .child(
            icon(&icons::DESPLEGAR, 14.0)
                .color(l.tk.tinta[2])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(
            parrafo(l, t!("En una wifi que no es tuya, compara antes la huella"))
                .grow(1.0)
                .min_w(0.0),
        );
    col()
        .w_full()
        .gap(10.0)
        // Los largos dicen que aún no se siga: juntos se contradirían.
        .children((!abierto).then(|| {
            col()
                .w_full()
                .gap(8.0)
                .key("que-hay-que-hacer")
                .role("list")
                .label(t!("Qué hay que hacer"))
                .child(paso(
                    l,
                    1,
                    t!("El navegador dirá que no conoce a este Mac: es normal, sigue."),
                ))
                .children(deja.then(|| paso(l, 2, t!("Acéptalo aquí cuando salga."))))
        }))
        .child(titulo)
        .children(abierto.then(|| {
            let y_luego = if deja {
                t!(", y acepta aquí lo que mande")
            } else {
                ""
            };
            antes_de_seguir(s, l, y_luego).key("como-comparar-la-huella")
        }))
}

/// Lo que hay que mirar en el navegador antes de seguir. Quien se ponga en medio enseña otra huella, y es lo
/// único que lo delata. A un móvil que va a poder entrar siempre se le pide; a quien manda una foto, se le ofrece.
fn antes_de_seguir(s: &State, l: &Lienzo, y_luego: &str) -> El {
    let huella = s.casa.pagina.as_ref().map(|p| p.huella().a_la_vista());
    col()
        .w_full()
        .gap(8.0)
        .role("list")
        .label(t!("Antes de seguir en el móvil"))
        .child(paso(
            l,
            1,
            t!("El navegador avisará de que no conoce a este Mac. No sigas todavía."),
        ))
        .child(paso(
            l,
            2,
            t!("Abre el certificado: en iPhone, «Mostrar detalles» y «ver el certificado»; en Android, toca el \
             aviso junto a la dirección. Su huella SHA-256 tiene que empezar así:"),
        ))
        .children(huella.map(|h| {
            text(h)
                .key("huella-del-mac")
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .pl(18.0)
                .selectable(true)
                .wrap()
        }))
        .child(paso(
            l,
            3,
            &tf!(
                "Si es otra, cierra la página: alguien se ha puesto en medio. Si es la misma, sigue{y_luego}."
            ),
        ))
}

/// Un móvil ha traído el código. Hasta que se diga que sí, no ve nada.
fn aceptar(l: &Lienzo, e: &Espera) -> Partes {
    let (si, no) = (e.id.clone(), e.id.clone());
    let (pregunta, que_ve, donde) = if e.lector {
        (
            t!("¿Dejas entrar a este lector?"),
            t!(
                "Verá tus libros y podrá copiarlos, y nada más. Si pasa un mes sin venir, se olvida."
            ),
            t!(
                "En su catálogo tiene que salir este mismo número. Después, vuelve a abrirlo en él."
            ),
        )
    } else {
        (
            t!("¿Dejas entrar a este móvil?"),
            t!(
                "Verá tus descargas y tu Biblioteca, y podrá añadir cosas. Si pasa un mes sin venir, se olvida."
            ),
            if e.lejos {
                t!("En tu móvil tiene que salir este mismo número. Si es otro, no es el tuyo.")
            } else {
                t!(
                    "En tu móvil tiene que salir este mismo número. Acéptalo solo si has comprobado la huella."
                )
            },
        )
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(e.nombre.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
        .child(dato(
            l,
            if e.lejos {
                t!("Llama desde fuera de casa, por Tor").to_owned()
            } else {
                tf!("Llama desde {}", e.ip)
            },
        ))
        .child(
            text(e.cifras.clone())
                .font(l.k.text(TextStyle::new(40.0, 350.0)))
                .color(l.tk.tinta[0])
                .label(crate::idioma::dicho(tf!("Número: {}", e.cifras))),
        )
        .child(parrafo(l, donde).align(Align::Center).max_w(340.0));
    let ajeno = boton_no(l, t!("No es el mío"), move |s| {
        casa::aceptar_movil(s, &no, false);
    });
    let entra = lo_principal(l, "aceptar-movil", t!("Dejar entrar"), move |s| {
        casa::aceptar_movil(s, &si, true);
    });
    let pie = pie(l, vec![ajeno], entra);
    (pregunta, que_ve, cuerpo, pie)
}

/// Lo mismo para un lector de libros, que no abre páginas ni escanea nada: su catálogo y su clave.
fn lector(s: &State, l: &Lienzo, e: &Enlace, clave: &str) -> Partes {
    // Casi ningún lector sabe buscar un Mac por su nombre.
    let e = &s.casa.por_su_red(e);
    let linea = |que: &'static str, dicho: String| {
        col()
            .w_full()
            .gap(4.0)
            .child(dato(l, que).max_lines(0))
            .child(
                text(dicho)
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .selectable(true)
                    .wrap_anywhere(),
            )
    };
    // Lo que se escribe en otro aparato puede llegar allí por el portapapeles compartido.
    let copiable = |que: &'static str, dicho: String, copiada: &'static str| {
        let suyo = dicho.clone();
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(linea(que, dicho).grow(1.0).flex_basis(0.0).min_w(0.0))
            .child(
                IconButton::new(&icons::COPIAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(crate::idioma::dicho(tf!("Copiar: {que}")))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        tx.copy(suyo.clone());
                        s.avisar(Tono::Bien, copiada);
                    })
                    .build(&l.k),
            )
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(parrafo(
            l,
            t!("En KOReader, Moon+ Reader o cualquiera que lea catálogos OPDS, añade uno con estos datos. En usuario, pon lo que quieras."),
        ))
        .child(copiable(
            t!("Dirección del catálogo"),
            format!("{}/opds", e.direccion),
            t!("Dirección copiada"),
        ))
        .child(copiable(t!("Contraseña"), clave.to_owned(), t!("Contraseña copiada")))
        .child(parrafo(
            l,
            t!("Ábrelo y saldrá un número: el mismo que te enseñará este Mac para que le digas que sí."),
        ))
        .children(s.casa.pagina.as_ref().map(|p| {
            linea(
                t!("Si te enseña el certificado, su huella tiene que empezar así; si es otra, no sigas"),
                p.huella().a_la_vista(),
            )
        }))
        .child(dato(l, casa::para_abrirlo(e.hasta)).max_lines(0))
        .child(cambiar_de_aparato(l, true).ml(-12.0));
    (
        t!("Lee tus libros en otro aparato"),
        t!("Tiene que estar en la misma wifi que este Mac."),
        cuerpo
            .max_h(alto_del_cuerpo(l))
            .scroll(rune::ScrollSpec::default())
            .scroll_margin(24.0)
            .scroll_edge_fade(24.0),
        con_salida(
            l,
            t!("Cerrar"),
            Button::new(t!("Otra contraseña"))
                .on_press(casa::otra_contrasena)
                .build(&l.k)
                .key("otro-codigo"),
        ),
    )
}

/// De lo del móvil a lo de un lector de libros, y al revés, en el mismo cuadro.
fn cambiar_de_aparato(l: &Lienzo, en_lector: bool) -> El {
    let nombre = if en_lector {
        t!("Es un móvil")
    } else {
        t!("Es un lector de libros")
    };
    row().child(
        Button::new(crate::idioma::dicho(nombre))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| s.casa.para_un_lector = !en_lector)
            .build(&l.k)
            .key("de-que-aparato"),
    )
}

/// El código para entrar desde fuera. La cámara del iPhone lo abriría en Safari, que no llega: se lee desde el navegador de
/// Tor o se manda el enlace.
fn desde_fuera(l: &Lienzo, e: &Enlace) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .items_center()
        .children(codigo(
            &e.url,
            t!("Código para abrir Undaload en el navegador de Tor del móvil"),
            PUNTO,
        ))
        .child(dato(l, casa::cuanto_vale(e.hasta)).max_lines(0))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .role("list")
                .label(t!("Qué hay que hacer"))
                .child(paso(
                    l,
                    1,
                    t!("En el móvil, abre el enlace con Tor Browser (Android) u Onion Browser (iPhone). Con otro no se abre."),
                ))
                .child(paso(l, 2, t!("Acéptalo aquí cuando salga.")))
                .child(paso(
                    l,
                    3,
                    t!("Guarda en marcadores el enlace que te dé la página: esos navegadores lo olvidan todo al cerrarse."),
                )),
        );
    let copiar = {
        let url = e.url.clone();
        Button::new(t!("Copiar el enlace"))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(url.clone());
                s.avisar(
                    crate::state::Tono::Bien,
                    t!("Enlace copiado: vale cinco minutos y una sola vez"),
                );
            })
            .build(&l.k)
            .key("copiar-enlace-de-fuera")
    };
    (
        t!("Ábrelo en el navegador de Tor del móvil"),
        t!("Vale aunque el móvil no esté en tu wifi."),
        cuerpo,
        con_salida(l, t!("Cerrar"), copiar),
    )
}

fn movil(s: &State, l: &Lienzo, e: &Enlace) -> Partes {
    if e.de_lejos() {
        return desde_fuera(l, e);
    }
    if let Some(clave) = e.lector.as_deref().filter(|_| s.casa.para_un_lector) {
        return lector(s, l, e, clave);
    }
    let cifras = e.cifras.as_deref().unwrap_or_default();
    let (antes, despues) = cifras.split_at(cifras.len().min(3));
    let a_mano = col()
        .gap(4.0)
        .grow(1.0)
        .min_w(170.0)
        .child(dato(l, t!("Sin cámara, escribe en el navegador")).max_lines(0))
        .child(
            text(e.direccion.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .selectable(true)
                .wrap_anywhere(),
        )
        .child(dato(l, t!("y estas cifras")).mt(6.0))
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .flex_wrap()
                .child(
                    text(format!("{antes} {despues}"))
                        .font(l.k.text(TextStyle::new(26.0, 350.0)))
                        .color(l.tk.tinta[0])
                        .selectable(true),
                )
                .children(e.lector.is_some().then(|| cambiar_de_aparato(l, false))),
        )
        .child(dato(l, casa::cuanto_vale(e.hasta)).max_lines(0).mt(6.0));
    let cuerpo = col()
        .w_full()
        .gap(16.0)
        .child(
            row()
                .w_full()
                .gap(20.0)
                .items_center()
                .flex_wrap()
                .children(codigo(
                    &e.url,
                    t!("Código para abrir Undaload en el navegador del móvil"),
                    PUNTO,
                ))
                .child(a_mano),
        )
        .children(por_nombre_o_direccion(s, l).or_else(|| por_que_red(s, l)))
        .child(antes_de_seguir(s, l, t!(", y acepta el móvil aquí")));
    (
        t!("Escanéalo con la cámara del móvil"),
        t!("Tiene que estar en la misma wifi que este Mac."),
        cuerpo,
        con_salida(
            l,
            t!("Cerrar"),
            Button::new(t!("Otro código"))
                .on_press(casa::emparejar_movil)
                .build(&l.k)
                .key("otro-codigo"),
        ),
    )
}

/// Por el nombre del Mac, que aguanta un cambio de dirección, o por la dirección, para el móvil que no lo encuentre.
fn por_nombre_o_direccion(s: &State, l: &Lienzo) -> Option<El> {
    s.casa.web.por_nombre.as_ref()?;
    let hay = &s.casa.web.ofrecidas;
    let ips: Vec<_> = hay.iter().map(|d| d.ip).collect();
    let mut nombres = vec![t!("Por el nombre del Mac").to_owned()];
    match hay.as_slice() {
        [] => return None,
        [_] => nombres.push(t!("Por su dirección").to_owned()),
        varias => nombres.extend(varias.iter().map(|d| format!("{} · {}", d.nombre, d.ip))),
    }
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let puesta = s.casa.donde_se_ensena()?.ip;
    let cual = ips.iter().position(|ip| *ip == puesta).map_or(0, |i| i + 1);
    let cual = if casa::por_direccion(s) { cual } else { 0 };
    Some(
        col()
            .key("por-nombre-o-direccion")
            .w_full()
            .gap(6.0)
            .child(
                dato(
                    l,
                    t!(
                        "Por su nombre seguirá valiendo si cambia la dirección del Mac. Si el móvil no lo abre, prueba con la \
                         dirección."
                    ),
                )
                .max_lines(0),
            )
            .child(tira::elegir(
                l,
                t!("Cómo encuentra el móvil a este Mac"),
                &nombres,
                None,
                Some(cual),
                Cabida::Hasta(por_dentro(l)),
                move |s, i, _| match i.checked_sub(1).and_then(|i| ips.get(i)) {
                    Some(ip) => casa::elegir_red(s, *ip),
                    None => casa::elegir_nombre(s),
                },
            )),
    )
}

/// Lo que mide cada cuadrito de un código que se lee con la cámara del móvil.
const PUNTO: f32 = 4.0;

fn invitado(s: &State, l: &Lienzo, e: &Enlace, lleva: Option<&str>) -> Partes {
    let dentro = s.casa.web.invitados;
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .items_center()
        .children(codigo(
            &e.url,
            if lleva.is_some() {
                t!("Código para descargarlo con un navegador")
            } else {
                t!("Código para mandar algo desde un navegador")
            },
            PUNTO,
        ))
        .children(por_que_red(s, l))
        .children(lleva.map(|que| {
            text(tf!("«{que}»"))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .align(Align::Center)
                .wrap_anywhere()
                .max_lines(2)
        }))
        .children((dentro > 0).then(|| {
            let quien = casa::se_lo_llevan(&s.casa.web).unwrap_or_else(|| {
                if dentro == 1 {
                    t!("Un aparato ha entrado").to_owned()
                } else {
                    tf!("{dentro} aparatos han entrado")
                }
            });
            estado(l, &icons::HECHO, quien, l.tk.ok)
        }))
        .child(para_un_invitado(s, l, lleva.is_none()));
    let copiar = {
        let url = e.url.clone();
        Button::new(t!("Copiar el enlace"))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(url.clone());
                s.avisar(
                    crate::state::Tono::Bien,
                    t!("Enlace copiado: vale media hora"),
                );
            })
            .build(&l.k)
            .key("copiar-enlace-de-casa")
    };
    (
        if lleva.is_some() {
            t!("Que lo escanee quien lo va a recibir")
        } else {
            t!("Que lo escanee quien te va a mandar algo")
        },
        t!(
            "Se abre en su navegador, sin instalar nada. Tiene que estar en tu misma red, y vale media hora."
        ),
        cuerpo,
        con_salida(l, t!("Cerrar"), copiar),
    )
}

fn direccion(
    s: &State,
    l: &Lienzo,
    texto: &TextEdit,
    fallo: Option<&str>,
    llamando: bool,
) -> Partes {
    let mia = casa::donde(s).map(|d| {
        parrafo(
            l,
            tf!("La de este Mac es {d}. En la otra app se puede escribir para que te encuentre."),
        )
    });
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(campo(
            l,
            "direccion-de-casa",
            t!("Su dirección"),
            t!("Por ejemplo, 192.168.1.20"),
            texto,
            casa::llamar,
        ))
        .children(fallo.map(|f| estado(l, &icons::ALERTA, f.to_owned(), l.tk.bad)))
        .children(mia);
    (
        t!("Buscarlo por su dirección"),
        t!(
            "Hay redes que no dejan que los aparatos se encuentren solos. La suya sale en su LocalSend, en \
         «Recibir»."
        ),
        cuerpo,
        botones(
            l,
            Button::new(crate::idioma::dicho(if llamando {
                t!("Llamando")
            } else {
                t!("Buscarlo")
            }))
            .skin(principal(&l.k, &l.tk))
            .aria_disabled(llamando || texto.text.trim().is_empty())
            .on_press(|s: &mut State| casa::llamar(s))
            .build(&l.k)
            .key("llamar-direccion"),
        ),
    )
}

fn nombre(l: &Lienzo, texto: &TextEdit) -> Partes {
    (
        t!("Cómo te ven los demás"),
        t!("Lo ve cualquiera que esté en tu red. De fábrica dice qué Mac es, y no de quién."),
        campo(
            l,
            "nombre-en-casa",
            t!("Nombre"),
            t!("El del estudio"),
            texto,
            casa::llamarse,
        ),
        botones(
            l,
            lo_principal(l, "guardar-nombre-en-casa", t!("Guardar"), casa::llamarse),
        ),
    )
}
