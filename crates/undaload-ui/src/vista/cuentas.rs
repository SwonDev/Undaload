//! Cuentas: su apartado en Ajustes, el cuadro para conectar una y lo que se dice donde hace falta.

use crate::idioma::text;
use rune::{El, LiveRegion, TextEdit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, TextInput};
use undaload_engines::directa::{Puerta, servidor_del_origen};
use undaload_sources::cuentas::{Falta, Sitio};

use super::Lienzo;
use super::ajustes::{Ajuste, Mando, fila, fila_con_mas};
use super::dialogos::{Partes, botones, campo_con_titulo, hueco};
use super::marea::olita;
use super::piezas::{DIANA, casilla, dato, estado, principal};
use crate::icons;
use crate::state::{Dialogo, State};
use crate::{accesos, claves, cuentas, cuentas_web};

/// Sus filas en Ajustes.
pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let mut filas = Vec::new();
    for sitio in Sitio::TODOS {
        if sitio.se_entra() && !crate::compras::se_ofrece(s) {
            continue;
        }
        let nombre = sitio.nombre();
        let (nota, control) = match cuentas::nombre(s, sitio) {
            Some(quien) => {
                // Los de subtítulos no dicen de quién es la clave.
                let entrada = if quien == nombre {
                    t!("Conectada").to_owned()
                } else {
                    tf!("Has entrado como {quien}")
                };
                let nota = if cuentas::callada(s, sitio) {
                    tf!("{entrada}. Con la búsqueda privada no se usa")
                } else if s.preferencias.privada {
                    tf!("{entrada}. Con la búsqueda privada también se usa")
                } else if sitio.se_entra() {
                    tf!("{entrada}. La sesión está en el Llavero")
                } else {
                    tf!("{entrada}. La clave está en el Llavero")
                };
                let (dicho, entero) = if sitio.se_entra() {
                    (t!("Cerrar sesión"), tf!("Cerrar tu sesión de {nombre}"))
                } else {
                    (t!("Quitar"), tf!("Quitar la cuenta de {nombre}"))
                };
                let quitar = Button::new(crate::idioma::dicho(dicho))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| cuentas::quitar(s, sitio))
                    .build(&l.k)
                    .label(crate::idioma::dicho(entero))
                    .key(format!("quitar-cuenta-{}", sitio.id()));
                (nota, quitar)
            }
            None => (
                if cuentas::callada(s, sitio) {
                    t!("Con la búsqueda privada no se usa").to_owned()
                } else {
                    sitio.para_que().to_owned()
                },
                Button::new(crate::idioma::dicho(if sitio.se_entra() {
                    t!("Entrar")
                } else {
                    t!("Conectar")
                }))
                .disabled(cuentas::callada(s, sitio))
                .on_press(move |s: &mut State, tx: &mut Tx| cuentas::conectar(s, sitio, tx))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Conectar la cuenta de {nombre}")))
                .key(format!("conectar-cuenta-{}", sitio.id())),
            ),
        };
        let sin_clave = s.sin_clave.get(sitio.en_el_llavero()).map(|motivo| {
            super::piezas::percance(
                l,
                &format!("sin-clave-{}", sitio.id()),
                tf!("Ahora no se usa: {motivo}"),
                [Button::new(t!("Reintentar"))
                    .on_press(crate::runtime::releer_llavero)
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Volver a leer la clave de {nombre}"
                    )))
                    .key("releer-clave")],
            )
        });
        let aviso = s.avisos_de_cuentas.get(&sitio).map(|aviso| {
            col()
                .key(format!("aviso-cuenta-{}", sitio.id()))
                .w_full()
                .items_start()
                .gap(8.0)
                .pb(12.0)
                .child(estado(l, &icons::ALERTA, (*aviso).to_owned(), l.tk.warn))
                .child(
                    Button::new(t!("Crear otra clave"))
                        .disabled(cuentas::callada(s, sitio))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            cuentas::conectar(s, sitio, tx);
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Crear otra clave de {nombre}")))
                        .key(format!("otra-clave-{}", sitio.id())),
                )
        });
        filas.push(
            fila(l, nombre, &nota, Mando::pequeno(control))
                .debajo(sin_clave.or(aviso))
                .tambien(t!("clave api entrar")),
        );
    }
    if crate::compras::dentro(s) {
        filas.push(
            fila(
                l,
                t!("Tus compras en itch.io"),
                t!("Míralas y guárdalas en tu disco, o en uno externo"),
                Mando::pequeno(
                    Button::new(t!("Ver"))
                        .on_press(crate::compras::ir)
                        .build(&l.k)
                        .label(t!("Ver tus compras en itch.io"))
                        .key("ver-compras"),
                ),
            )
            .tambien(t!("juegos copia de seguridad")),
        );
        let solas = t!("Guardar solas las versiones nuevas");
        let control = super::ajustes::interruptor(
            l,
            solas,
            s.preferencias.compras.solas,
            crate::compras::guardar::alternar_solas,
        );
        filas.push(
            fila(
                l,
                solas,
                t!("Una vez al día se mira si hay otra versión de lo que tienes guardado de itch.io. La anterior no se toca"),
                control,
            )
            .tambien(t!("juegos copia de seguridad")),
        );
    }
    for suya in crate::navegador::puente::con_sesion(s) {
        let nombre = suya.nombre();
        let control = Button::new(t!("Cerrar sesión"))
            .on_press(move |s: &mut State| {
                crate::navegador::puente::olvidar_sesion(s, suya, true);
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Cerrar tu sesión en la web de {nombre}"
            )))
            .key(format!("cerrar-sesion-{}", suya.quien()));
        filas.push(
            fila(
                l,
                &tf!("Web de {nombre}"),
                t!("Si entras en su página desde Undaload, se recuerda aparte y solo en este Mac. Con la búsqueda privada \
                 no se usa"),
                Mando::pequeno(control),
            )
            .tambien(t!("sesión navegador entrar salir contraseña")),
        );
    }
    if Sitio::DE_SUBTITULOS
        .iter()
        .any(|x| cuentas::nombre(s, *x).is_some())
    {
        let solos = t!("Subtítulos para lo que sigues");
        let tambien = t!("series episodios");
        let control =
            super::ajustes::interruptor(l, solos, s.preferencias.cine.subtitulos_solos, |s| {
                crate::runtime::preferir(s, |p| {
                    p.cine.subtitulos_solos = !p.cine.subtitulos_solos;
                });
            });
        filas.push(
            fila(
                l,
                solos,
                t!("Al llegar un episodio sin nada en tu idioma, se buscan y se dejan junto a él"),
                control,
            )
            .tambien(tambien),
        );
    }
    for sitio in &s.preferencias.cuentas_web {
        let nota = if s.preferencias.privada {
            t!("Has entrado con tu cuenta. Con la búsqueda privada no se usa")
        } else {
            t!(
                "Has entrado con tu cuenta. Solo se usa con sus vídeos que la piden; la sesión está en el Llavero"
            )
        };
        let suyo = sitio.clone();
        let quitar = Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| cuentas_web::quitar(s, &suyo))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Quitar la cuenta de {sitio}")))
            .key(format!("quitar-cuenta-{sitio}"));
        filas.push(fila(l, sitio, nota, quitar).tambien(t!("vídeos web sesión entrar")));
    }
    for (origen, usuario) in &s.preferencias.accesos {
        let servidor = servidor_del_origen(origen);
        let nota = if s.preferencias.privada {
            tf!("Entras como {usuario}. Con la búsqueda privada no se usa")
        } else {
            tf!("Entras como {usuario}. La contraseña está en el Llavero")
        };
        let suyo = origen.clone();
        let quitar = Button::new(t!("Quitar"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| accesos::quitar(s, &suyo))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Quitar el usuario y la contraseña de {servidor}"
            )))
            .key(format!("quitar-acceso-{origen}"));
        filas.push(
            fila(l, servidor, &nota, Mando::pequeno(quitar))
                .tambien(t!("usuario contraseña servidor entrar")),
        );
    }
    if s.preferencias.cuentas_web.is_empty() {
        filas.push(
            fila(
                l,
                t!("Webs de vídeos"),
                t!("Si una pide entrar para ver un vídeo, podrás hacerlo con tu cuenta al pegar su dirección"),
                el(),
            )
            .tambien(t!("sesión entrar")),
        );
    }
    filas
}

/// El cuadro para entrar en una web de vídeos: qué va a pasar y el botón que abre la ventana.
pub(super) fn entrar_en_una_web(
    l: &Lienzo,
    web: &str,
    abierta: bool,
    fallo: Option<&str>,
) -> Partes {
    let mut dichos = vec![
        tf!(
            "Se abre una ventana con {web} y entras tú, como en el navegador. Undaload no lee ni guarda tu contraseña."
        ),
        t!("Se queda solo con la sesión, en el Llavero de este Mac. La usa únicamente con los vídeos de esa web \
         que la piden, y se borra en Ajustes, en «Cuentas».")
            .to_owned(),
        t!("Vale para lo que tu cuenta ya puede ver. No abre lo que hay que pagar ni lo que lleva protección de \
         copia.")
            .to_owned(),
        t!("Hay webs que no quieren que se descarguen sus vídeos y pueden cerrar la cuenta de quien lo hace.")
            .to_owned(),
    ];
    if cuentas_web::es_de_google(web) {
        dichos.push(
            t!("Google no suele dejar entrar desde otras apps. Si no te deja, no se podrá.")
                .to_owned(),
        );
    }
    let dichos = dichos.into_iter().map(|dicho| {
        text(dicho)
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap()
            .w_full()
    });
    let estado = match fallo {
        _ if abierta => Some(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(
                    dato(
                        l,
                        t!("Entra en la otra ventana y pulsa allí «Ya he entrado» (o ⌘↩). Si cierras este cuadro, se cierra."),
                    )
                    .max_lines(0)
                    .grow(1.0)
                    .flex_basis(0.0)
                    .min_w(0.0),
                )
                .live_region(LiveRegion::Polite),
        ),
        Some(motivo) => Some(
            estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad).live_region(LiveRegion::Polite),
        ),
        None => None,
    };
    let cuerpo = col().w_full().gap(12.0).children(dichos).children(estado);
    let pie = botones(
        l,
        Button::new(t!("Abrir la ventana"))
            .skin(principal(&l.k, &l.tk))
            .disabled(abierta)
            .on_press(cuentas_web::entrar)
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Abrir la ventana de {web}")))
            .key("abrir-la-web"),
    );
    (
        t!("Entrar con tu cuenta"),
        t!("Para descargar los vídeos que solo se ven habiendo entrado."),
        cuerpo,
        pie,
    )
}

/// El cuadro para el usuario y la contraseña que pide el servidor de una descarga.
pub(super) fn acceso(
    l: &Lienzo,
    nombre: El,
    puerta: &Puerta,
    [usuario, clave]: [&TextEdit; 2],
    recordar: bool,
    probando: bool,
    fallo: Option<&str>,
) -> Partes {
    let servidor = puerta.servidor();
    let campo = |que: &TextEdit, rotulo: &'static str, llave: &'static str| {
        TextInput::new(que)
            .plain()
            .label(rotulo)
            .width(None)
            .on_edit(move |s: &mut State| match &mut s.dialogo {
                Some(Dialogo::Acceso { usuario, .. }) if llave == "acceso-usuario" => usuario,
                Some(Dialogo::Acceso { clave, .. }) => clave,
                _ => &mut s.consulta,
            })
            .on_submit(|s: &mut State, _: &mut Tx| accesos::probar(s))
            .build(&l.k)
            .key(llave)
    };
    let campos = col()
        .w_full()
        .gap(12.0)
        .child(campo_con_titulo(
            l,
            t!("Usuario"),
            campo(usuario, t!("Usuario"), "acceso-usuario"),
        ))
        .child(campo_con_titulo(
            l,
            t!("Contraseña"),
            campo(clave, t!("Contraseña"), "acceso-clave"),
        ));
    let dice = match fallo {
        _ if probando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, tf!("Probándolos en {servidor}"))),
        Some(motivo) => {
            estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad).live_region(LiveRegion::Polite)
        }
        // Sin cifrar, los lee cualquiera que esté en medio: hay que saberlo antes de escribirlos.
        None if puerta.en_claro() => estado(
            l,
            &icons::ALERTA,
            tf!("{servidor} no cifra: quien esté en tu misma red podría verlos"),
            l.tk.warn,
        ),
        None => dato(l, tf!("Solo se le enseñan a {servidor}.")).max_lines(0),
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(nombre)
        .child(campos)
        .child(dice)
        .child(
            casilla(recordar, t!("Guardarlos en el Llavero"))
                .on_toggle(|s: &mut State| {
                    if let Some(Dialogo::Acceso { recordar, .. }) = &mut s.dialogo {
                        *recordar = !*recordar;
                    }
                })
                .build(&l.k)
                .min_h(DIANA)
                .key("recordar-acceso"),
        );
    let pie = botones(
        l,
        Button::new(t!("Entrar"))
            .skin(principal(&l.k, &l.tk))
            .disabled(probando || usuario.text.trim().is_empty())
            .on_press(accesos::probar)
            .build(&l.k)
            .key("probar-acceso"),
    );
    (
        t!("Pide usuario y contraseña"),
        t!("Los da quien lleva ese servidor. Valen para todo lo que descargues de él."),
        cuerpo,
        pie,
    )
}

/// El cuadro para conectar una: dos pasos y un campo.
pub(super) fn cuadro(
    l: &Lienzo,
    sitio: Sitio,
    clave: &TextEdit,
    comprobando: bool,
    fallo: Option<&str>,
) -> Partes {
    let pasos = sitio.pasos().into_iter().enumerate().map(|(i, paso)| {
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(
                text(format!("{}", i + 1))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.accent)
                    .w(12.0),
            )
            .child(
                text(paso)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .min_w(0.0)
                    .grow(1.0),
            )
    });
    let campo = TextInput::new(clave)
        .plain()
        .label(crate::idioma::dicho(match sitio {
            Sitio::HuggingFace => t!("Clave de Hugging Face"),
            Sitio::Civitai => t!("Clave de Civitai"),

            Sitio::VirusTotal => t!("Clave de VirusTotal"),
            // En él se entra en su web: este cuadro no sale.
            Sitio::Itch => sitio.nombre(),
        }))
        .placeholder(super::piezas::ayuda(t!("Pega aquí la clave")))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Cuenta { clave, .. }) => clave,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| cuentas::comprobar(s))
        .build(&l.k)
        .key("clave-cuenta");
    let dice = match fallo {
        _ if comprobando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, tf!("Preguntando a {} de quién es", sitio.nombre()))),
        Some(motivo) => estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad)
            .live_region(LiveRegion::Polite),
        None => dato(
            l,
            match sitio {
                Sitio::HuggingFace => {
                    t!("Se guarda en el Llavero de este Mac y solo se le enseña a Hugging Face, cuando un archivo la pide.")
                }
                Sitio::Civitai => {
                    t!("Se guarda en el Llavero de este Mac y solo se le enseña a Civitai, al mirar su catálogo y al descargar de él. Con ella sale todo lo que tu cuenta deja ver, también lo de adultos.")
                }

                Sitio::VirusTotal => {
                    t!("Se guarda en el Llavero de este Mac y solo se le enseña a VirusTotal, que es de Google. Al preguntar le llega un código que identifica el archivo, nunca el archivo.")
                }
                Sitio::Itch => sitio.para_que(),
            },
        )
        .max_lines(0),
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .children(pasos)
        .child(hueco(l, campo))
        .child(dice)
        .child(
            row().child(
                Button::new(t!("Abrir la página otra vez"))
                    .icon(&icons::ABRIR)
                    .on_press(move |s: &mut State, tx: &mut Tx| cuentas::abrir_pagina(s, sitio, tx))
                    .build(&l.k)
                    .key("abrir-pagina-cuenta"),
            ),
        );
    let pie = botones(
        l,
        Button::new(t!("Conectar"))
            .skin(principal(&l.k, &l.tk))
            .disabled(comprobando || clave.text.trim().is_empty())
            .on_press(cuentas::comprobar)
            .build(&l.k)
            .key("conectar-cuenta"),
    );
    (
        match sitio {
            Sitio::HuggingFace => t!("Conectar Hugging Face"),
            Sitio::Civitai => t!("Conectar Civitai"),

            Sitio::VirusTotal => t!("Conectar VirusTotal"),
            Sitio::Itch => t!("Entrar en itch.io"),
        },
        match sitio {
            Sitio::HuggingFace => {
                t!("Solo hace falta para los modelos que piden aceptar sus condiciones.")
            }
            Sitio::Civitai => {
                t!(
                    "Sus condiciones piden que cada persona use su propia cuenta para ver su catálogo desde otro programa."
                )
            }
            Sitio::VirusTotal => {
                t!(
                    "Compara un archivo con decenas de antivirus. Solo se le pregunta cuando tú lo pides."
                )
            }
            Sitio::Itch => sitio.para_que(),
        },
        cuerpo,
        pie,
    )
}

/// Las claves con las que entra el asistente: cuáles hay, y guardar, ver, cambiar o quitar.
pub(super) fn claves(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    let anadir = row()
        .gap(8.0)
        .flex_wrap()
        .child(
            Button::new(t!("La del router…"))
                .on_press(|s: &mut State| claves::abrir(s, true))
                .build(&l.k)
                .label(t!("Guardar la clave del router"))
                .key("clave-del-router"),
        )
        .child(
            Button::new(t!("La de una web…"))
                .on_press(|s: &mut State| claves::abrir(s, false))
                .build(&l.k)
                .label(t!("Guardar la clave de una web"))
                .key("clave-de-una-web"),
        );
    let cabeza = fila_con_mas(
        s,
        l,
        t!("Claves guardadas"),
        t!("Para que Undine entre por ti sin verlas"),
        t!(
            "Las pone Undaload en su sitio y en ningún otro. Están en el Llavero de este Mac y no van en la copia"
        ),
        Mando::ancho(anadir),
    );
    let suyas = &s.preferencias.claves;
    let filas = suyas.iter().map(|g| {
        let nombre = g.para.dicho();
        let boton = |dice: &'static str, clave: &str, que: fn(&mut State, &str)| {
            let id = g.id.clone();
            Button::new(crate::idioma::dicho(dice))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| que(s, &id))
                .build(&l.k)
                .label(crate::idioma::dicho(format!("{dice}: {nombre}")))
                .key(format!("{clave}-{}", g.id))
        };
        row()
            .key(format!("clave-{}", g.id))
            .w_full()
            .gap(4.0)
            .items_center()
            .flex_wrap()
            .child(
                text(nombre.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(2)
                    .min_w(120.0)
                    .grow(1.0),
            )
            .child(boton(t!("Ver"), "ver-clave", claves::ver))
            .child(boton(t!("Cambiar"), "cambiar-clave", claves::cambiar))
            .child(boton(t!("Quitar"), "quitar-clave", claves::quitar))
    });
    let filas: Vec<El> = filas.collect();
    let cabeza = cabeza
        .con(|fila| col().w_full().gap(8.0).child(fila).children(filas))
        .tambien(t!("undine contraseña router web asistente llavero"));
    let mut todas = vec![cabeza];
    if !suyas.is_empty() {
        let nombre = t!("Pedir Touch ID para usarlas");
        let mando = super::ajustes::interruptor(
            l,
            nombre,
            s.preferencias.claves_con_touch,
            claves::alternar_touch,
        );
        let nota = t!("O la contraseña del Mac. Si no estás delante, Undine no podrá entrar");
        todas.push(fila(l, nombre, nota, mando).tambien(t!("claves guardadas huella")));
    }
    todas
}

/// El cuadro para guardar una, cambiarla o verla.
pub(super) fn clave(l: &Lienzo, c: &claves::Cuadro) -> Partes {
    fn el_suyo(s: &mut State, que: fn(&mut claves::Cuadro) -> &mut TextEdit) -> &mut TextEdit {
        match &mut s.dialogo {
            Some(Dialogo::Clave(c)) => que(c),
            _ => &mut s.consulta,
        }
    }
    let campo = |valor: &TextEdit,
                 nombre: &'static str,
                 ayuda: &'static str,
                 clave: &'static str,
                 que: fn(&mut claves::Cuadro) -> &mut TextEdit| {
        hueco(
            l,
            TextInput::new(valor)
                .plain()
                .label(crate::idioma::dicho(nombre))
                .placeholder(super::piezas::ayuda(ayuda))
                .width(None)
                .on_edit(move |s: &mut State| el_suyo(s, que))
                .on_submit(|s: &mut State, _: &mut Tx| claves::guardar(s))
                .build(&l.k)
                .key(clave),
        )
    };
    let nueva = c.id.is_none();
    let donde = (!c.router && nueva).then(|| {
        campo(
            &c.donde,
            t!("Dirección de la web"),
            t!("biblioteca.example"),
            "clave-donde",
            |c| &mut c.donde,
        )
    });
    let de_cual = (!c.router && !nueva)
        .then(|| dato(l, c.donde.text.trim_start_matches("https://").to_owned()));
    let nota = match &c.fallo {
        _ if c.guardando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Guardándola"))),
        Some(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad)
            .live_region(LiveRegion::Polite),
        // Entera también en estrecho: dice dónde vale la clave.
        None if c.ahora => text(t!(
            "Suele venir en una pegatina, debajo del router. Va de este campo a su página y a ningún otro sitio: Undine no la ve."
        ))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap(),
        None => text(if c.router {
            t!("Vale solo para el router de la red en la que estás ahora. Con otro, aunque tenga la misma dirección, no se usa.")
        } else {
            t!("Vale solo para esa dirección exacta. En una que se le parezca no se pone, y te lo digo.")
        })
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap(),
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .children(de_cual)
        .children(donde)
        .child(campo(
            &c.usuario,
            t!("Usuario"),
            if c.router {
                t!("Usuario, si lo pide")
            } else {
                t!("Usuario o correo")
            },
            "clave-usuario",
            |c| &mut c.usuario,
        ))
        .child(campo(
            &c.clave,
            t!("Clave"),
            t!("Clave"),
            "clave-valor",
            |c| &mut c.clave,
        ))
        .children(c.ahora.then(|| {
            casilla(c.recordar, t!("Guardarla para la próxima"))
                .on_toggle(claves::alternar_recordar)
                .build(&l.k)
                .min_h(DIANA)
                .key("recordar-clave")
        }))
        .child(nota);
    let pie = botones(
        l,
        Button::new(if c.ahora {
            t!("Entrar y abrirlos")
        } else {
            t!("Guardar")
        })
        .skin(principal(&l.k, &l.tk))
        .disabled(c.guardando || c.clave.text.is_empty())
        .on_press(claves::guardar)
        .build(&l.k)
        .key("guardar-clave"),
    );
    if c.ahora {
        return (
            t!("La clave de tu router"),
            t!(
                "Con ella, Undaload entra en su página, abre los puertos y los mantiene al día. Solo toca las reglas que pone."
            ),
            cuerpo,
            pie,
        );
    }
    (
        match (c.router, nueva) {
            (true, true) => t!("Guardar la clave del router"),
            (true, false) => t!("La clave del router"),
            (false, true) => t!("Guardar la clave de una web"),
            (false, false) => t!("La clave de una web"),
        },
        t!("Va del campo al Llavero, y de ahí a su sitio. Undine no la ve."),
        cuerpo,
        pie,
    )
}

/// El botón que arregla lo que le falta a una descarga.
pub(super) fn boton(l: &Lienzo, falta: Falta, pagina: Option<String>, cual: &str, id: &str) -> El {
    let nombre = cuentas::arreglo(falta);
    Button::new(crate::idioma::dicho(nombre))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            cuentas::arreglar(s, falta, pagina.as_deref(), tx);
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("{nombre} para {cual}")))
        .key(format!("cuenta-{id}"))
}
