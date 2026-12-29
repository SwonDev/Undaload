//! Diálogos: añadir una descarga, compartir algo propio y confirmar lo que no se deshace.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{
    Color, Curve, Easing, El, ScrollSpec, Share, ShareError, TextEdit, TextStyle, Transition, Tx,
    col, el, icon, row,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, RadioGroup, RadioItem,
    TextArea, TextInput,
};
use undaload_brain::acciones::Panel;
use undaload_engines::amule::{Id, Kad, OrdenEd2k, RedEd2k, Servidor};
use undaload_engines::compartir::{Formato, leer_webs};
use undaload_engines::componentes::{Componente, EstadoComponente};
use undaload_engines::emule::Perfil;
use undaload_engines::explicacion::explicar;
use undaload_engines::importar::{Descartado, Examen};
use undaload_engines::instalar::Firma;
use undaload_engines::linea::Respiro;
use undaload_engines::manager::{CARPETA_ED2K, Causa};
use undaload_engines::video::Calidad;
use undaload_sources::texto::al_derecho;

use super::marea::olita;
use super::piezas::{
    DIANA, VIDRIO, al_borde, avance_largo, casilla, cristal, dato, esperando, estado, grupo,
    letra_grande, peligro, principal,
};
use super::tira::{self, Cabida};
use super::trama::{Agua, tramado};
use super::{Lienzo, Turno, ajustes, al_paso, por_turnos};
use crate::al_acabar::AlAcabar;
use crate::canales::Regla;
use crate::enlace::Enlace;
use crate::formato;
use crate::herencia::{COPIA, LoGuardado};
use crate::icons;
use crate::la_vpn::SeVe;
use crate::licencias::{Enlace as EnlaceDeLicencia, Ficha};
use crate::marcha::Marcha;
use crate::paginas::{self, QueHay};
use crate::percances::{Percance, Salida, Toca};
use crate::programas::Instalacion;
use crate::relevo::{self, Paso};
use crate::reproduccion::{Clase, Directo, Viendo};
use crate::runtime;
use crate::state::{
    ComoSeHace, DeOtros, Dialogo, EnOtros, Luego, Pantalla, PruebaCanal, Reparto, State, Tono,
    Traida, Verificacion,
};
use crate::vista::piezas::Dice as _;
use undaload_engines::fallos::HaFallado as _;

/// El diálogo abierto, si lo hay, como capa sobre la ventana.
pub fn capa(s: &State, l: &Lienzo, capas: &mut Vec<El>) {
    let vidrio = &l.en_vidrio();
    let paleta = super::paleta::capa(s, vidrio);
    let pieza = pieza(s, vidrio);
    // El velo y la pieza son hermanos, y sus sitios están siempre: dentro de algo que se está
    // fundiendo, el vidrio no vería lo que hay detrás y el esmerilado llegaría tarde.
    let velo = match (&paleta, &pieza) {
        (Some(_), _) => Some([0.24, 0.12]),
        (None, Some(_)) => Some([0.30, 0.16]),
        (None, None) => None,
    };
    capas.extend(velo.map(|[oscuro, claro]| {
        let velo = el();
        // La paleta se va de golpe: su velo, con ella.
        let velo = if paleta.is_some() {
            velo.key("velo-paleta").transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.0, Easing::LINEAR),
            )
        } else {
            velo.key("velo-dialogo")
        };
        velo.absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .fill(Color {
                a: if l.tk.dark { oscuro } else { claro },
                ..Color::BLACK
            })
    }));
    let sitio = |clave: &str| {
        col()
            .key(clave)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .items_center()
    };
    capas.push(
        sitio("fondo-paleta")
            .pt(if l.compacto { 64.0 } else { 110.0 })
            .children(paleta),
    );
    capas.push(sitio("fondo-dialogo").justify_center().children(pieza));
}

/// El diálogo abierto, sin la paleta, que va por su cuenta.
fn pieza(s: &State, l: &Lienzo) -> Option<El> {
    let dialogo = s.dialogo.as_ref()?;
    let quieto = s.oceano.quieto.get();
    let (titulo, explicacion, cuerpo, pie) = match dialogo {
        Dialogo::Ordenes { .. } => return None,
        Dialogo::Estreno => return Some(super::estreno::pieza(s, l)),
        Dialogo::Anadir { .. } => anadir(s, l),
        Dialogo::Noche(d) => super::noche::cuadro(l, d),
        Dialogo::Hoy(h) => super::hoy::cuadro(s, l, h),
        Dialogo::Compras(c) => super::biblioteca::compras::partes(s, l, c),
        Dialogo::Regla(b) => super::reglas::cuadro(l, b),
        Dialogo::Proxy(_) => super::webs::cuadro_proxy(s, l),
        Dialogo::Web(_) => super::webs::cuadro(s, l),
        Dialogo::Indexador { .. } => indexador(s, l),
        Dialogo::Canal { .. } => canal(s, l),
        Dialogo::Seguir { .. } => super::seguir::cuadro(s, l),
        Dialogo::Cuenta {
            sitio,
            clave,
            comprobando,
            fallo,
        } => super::cuentas::cuadro(l, *sitio, clave, *comprobando, fallo.as_deref()),
        Dialogo::ClaveDeComprimido {
            id,
            nombre,
            clave,
            recordar,
            probando,
            fallo,
        } => super::comprimidos::clave(
            l,
            con_su_nombre(s, l, id, nombre),
            clave,
            *recordar,
            *probando,
            fallo.as_deref(),
        ),
        Dialogo::Acceso {
            id,
            nombre,
            puerta,
            usuario,
            clave,
            recordar,
            probando,
            fallo,
        } => super::cuentas::acceso(
            l,
            con_su_nombre(s, l, id, nombre),
            puerta,
            [usuario, clave],
            *recordar,
            *probando,
            fallo.as_deref(),
        ),
        Dialogo::Danado { cual, .. } => super::comprimidos::danado(l, cual),
        Dialogo::QueEs(asunto) => super::que_es::cuadro(s, l, asunto),
        Dialogo::Comprimir(pedido) => super::comprimidos::comprimir(l, pedido),
        Dialogo::ServidorMcp(f) => super::agente::servidor(l, f),
        Dialogo::Clave(c) => super::cuentas::clave(l, c),
        Dialogo::CuentaWeb {
            web,
            ventana,
            fallo,
            ..
        } => super::cuentas::entrar_en_una_web(l, web, ventana.is_some(), fallo.as_deref()),
        Dialogo::ListaBloqueo {
            direccion,
            leyendo,
            fallo,
        } => lista_bloqueo(l, direccion, *leyendo, fallo.as_deref()),
        Dialogo::Compartir(reparto) => compartir(s, l, reparto),
        Dialogo::Llegar(cuadro) => super::llegar::partes(s, l, cuadro),
        Dialogo::Carpetas(cuadro) => super::carpetas::cuadros::partes(s, l, cuadro),
        Dialogo::Casa(cuadro) => super::casa::cuadros::partes(s, l, cuadro),
        Dialogo::Quitar {
            id,
            nombre,
            borra,
            propia,
            trozos,
        } => {
            let suyo = if *trozos > 1 {
                text(nombre.clone())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(3)
            } else {
                con_su_nombre(s, l, id, nombre)
            };
            quitar(l, suyo, *borra, *propia, *trozos > 1)
        }
        Dialogo::PorApagar => por_apagar(s, l),
        Dialogo::SinVpn(se_ve) => sin_vpn(s, l, *se_ve),
        Dialogo::QuitarVarias {
            ids,
            bytes,
            propias,
            se_borran,
            la_que_se_borra,
            sin_copia,
        } => {
            let sin_copia = sin_copia.as_deref();
            let se_borran = (*se_borran, la_que_se_borra.as_deref());
            quitar_varias(l, ids.len(), *bytes, *propias, se_borran, sin_copia)
        }
        Dialogo::Nombres { arbol, fallo, .. } => nombres(l, arbol, fallo.as_deref()),
        Dialogo::GuardarCopia {
            con_privados,
            con_adultos,
            con_conversaciones,
        } => super::copia::guardar(l, *con_privados, *con_adultos, *con_conversaciones),
        Dialogo::TraerCopia(traer) => super::copia::traer(s, l, traer),
        Dialogo::CopiasDeAntes(elegidas) => super::copia::de_antes(s, l, elegidas),
        Dialogo::Biblioteca(cuadro) => super::biblioteca::partes(s, l, cuadro),
        Dialogo::QuitarArchivo {
            nombre,
            libera,
            queda,
            ..
        } => quitar_archivo(l, nombre, *libera, *queda),
        Dialogo::SinGarantias {
            id,
            nombre,
            repetir,
            luego,
            ..
        } => {
            let nombre = con_su_nombre(s, l, id, nombre);
            // El porqué de este archivo, que lo de abajo vale para todos.
            let r = match s.verificaciones.get(id) {
                Some(Verificacion::Hecha(r)) => Some(r),
                _ => None,
            };
            // Aquí se decide si abrirlo sin garantías: que a Undine le encaje no es una, y se puede provocar.
            let opinion = crate::opinion::si_avisa(s.opiniones.get(id));
            let que = r
                .map(|r| explicar(r).que)
                .filter(|_| !matches!(r, Some(r) if r.dudosos.is_empty() && r.grandes.is_empty() && !r.parcial && r.recuperados.is_empty() && r.sin_analizar.is_empty() && opinion.is_some_and(|o| o.veredicto.escala())));
            let caso = match r {
                _ if *repetir => Caso::SinMirar,
                Some(r) if !r.recuperados.is_empty() => Caso::Recuperado,
                Some(r) if !r.grandes.is_empty() => Caso::Grande,
                _ => Caso::Visto,
            };
            let nombre = col()
                .w_full()
                .gap(8.0)
                .child(nombre)
                .children(que.map(|q| dato(l, q).max_lines(0).key("por-que")))
                .children(opinion.map(|op| super::descargas::opinion_linea(l, op)));
            sin_garantias(l, nombre, caso, luego)
        }
        Dialogo::Licencias {
            fichas,
            filtro,
            abierta,
        } => licencias(s, l, fichas, filtro, *abierta),
        Dialogo::Instalar { id, nombre, paso } => instalar(s, l, id, nombre, paso),
        Dialogo::DeWindows { id } => super::de_windows::partes(s, l, id)?,
        Dialogo::Desinstalar {
            que,
            elegidos,
            con_datos,
            paso,
        } => super::desinstalar::partes(s, l, que, elegidos, *con_datos, paso),
        Dialogo::Despedida {
            con_lo_bajado,
            paso,
        } => super::despedida::partes(l, *con_lo_bajado, paso),
        Dialogo::Errores(lista) => super::errores::cuadro(l, lista),
        Dialogo::Percance => percance(l, s.percances.first()?),
        Dialogo::LoGuardado => lo_guardado(l, s.lo_guardado.as_ref()?),
        Dialogo::Puertos { comprobado } => puertos(s, l, *comprobado),
        Dialogo::Cuarentena { devolver } => super::cuarentena::cuadro(s, l, devolver.as_ref()),
        Dialogo::Rastreadores { texto, fallo, .. } => rastreadores(l, texto, fallo.as_deref()),
        Dialogo::Comentario { texto, .. } => comentario(l, texto),
        Dialogo::Apunte { tema, texto, .. } => super::apuntes::cuadro(l, tema, texto),
        Dialogo::Velocidad { cual, texto } => velocidad(l, cual, texto),
        Dialogo::Juntar {
            archivos,
            nombre,
            haciendo,
            fallo,
        } => juntar(l, archivos, nombre, *haciendo, fallo.as_deref()),
        Dialogo::LoDelCanal { id, paso } => lo_del_canal(s, l, id, paso),
        Dialogo::Extension(c) => super::extensiones::cuadro(l, c),
        Dialogo::PanelDeExtension(id) => super::extensiones::panel(s, l, id)?,
        Dialogo::Totales(meses) => (
            t!("Lo que has descargado"),
            "",
            super::totales::cuerpo(l, s.historial.as_ref().map(|h| &h.1), meses.as_deref()),
            el(),
        ),
        Dialogo::OtroEnlace {
            id,
            nombre,
            texto,
            paso,
        } => otro_enlace(l, con_su_nombre(s, l, id, nombre), texto, paso, quieto),
        Dialogo::Traer(paso) => traer(s, l, paso),
        Dialogo::Asistente {
            panorama,
            todo,
            borrar,
        } => super::calidad::partes(s, l, panorama.as_ref(), *todo, *borrar),
        Dialogo::Ayuda => super::ayuda::ayuda(s, l),
        Dialogo::AcercaDe => super::acerca::cuadro(s, l),
        Dialogo::Conexion => conexion(s, l),
        Dialogo::Navegador { id } => super::fuera::cuadro(l, id)?,
        Dialogo::NoCabe {
            titulo,
            tamano,
            libre,
            pendiente,
        } => no_cabe(l, titulo, *tamano, *libre, pendiente.admite_otra()),
        Dialogo::Mudar {
            nueva,
            cuantas,
            ocupan,
            no_caben,
        } => mudar(s, l, nueva, *cuantas, *ocupan, *no_caben),
        Dialogo::Mudado {
            movidas,
            total,
            quedan,
        } => mudado(l, *movidas, *total, quedan),
        Dialogo::Salir => super::ayuda::salir(l, Marcha::de(s).por_acabar()),
        Dialogo::Ed2k {
            direccion,
            red,
            ocupado,
        } => ed2k(l, direccion, red.as_ref(), *ocupado),
    };
    let titulo = match dialogo {
        Dialogo::Salir => Marcha::de(s).pregunta(),
        Dialogo::PanelDeExtension(id) => s.mis_extensiones.una(id)?.nombre().to_owned(),
        _ => titulo.to_owned(),
    };
    let cabecera = con_equis(
        match dialogo {
            Dialogo::QueEs(asunto) => {
                super::que_es::cabeza(s, l, asunto, super::que_es::Sitio::Cuadro)
            }
            _ => nombre_y_porque(l, titulo.clone(), explicacion),
        },
        (!sin_salida(s)).then(|| equis(l, cerrar).key("cerrar-dialogo")),
    );
    let sin_cuerpo = matches!(dialogo, Dialogo::Salir);
    let sin_pie = matches!(
        dialogo,
        Dialogo::Ayuda
            | Dialogo::LoDelCanal { .. }
            | Dialogo::Totales(_)
            | Dialogo::PanelDeExtension(_)
    );
    // El relleno lo pone la pieza entera: nada de dentro puede tocar el borde.
    let pieza = cristal(l, col().w((l.ancho - 2.0 * MARGEN).min(ANCHO)))
        .key("dialogo")
        .role("dialog")
        .label(crate::idioma::dicho(titulo))
        // Con algo escrito, un clic fuera no lo cierra: se sale con la equis, con Escape o con «Cancelar».
        .modal(!s.se_perderia_lo_escrito(), cerrar);
    let mut dentro = col()
        .key(cara(s, dialogo))
        .w_full()
        .max_h(l.alto - 2.0 * (MARGEN + RELLENO))
        .gap(22.0)
        .child(cabecera);
    if !sin_cuerpo {
        dentro = dentro.child(que_cede(cuerpo));
    }
    if !sin_pie {
        dentro = dentro.child(al_paso(pie, quieto));
    }
    // Al abrirse va ya con todo; si un paso da lugar a otro, se turnan. Mientras la pieza cambia de alto,
    // lo que aún no cabe no asoma por fuera.
    let hoja = el()
        .key("dentro-del-dialogo")
        .w_full()
        .padding(RELLENO)
        // Aquí y no en la pieza, que perdería su sombra.
        .clip_rounded(VIDRIO)
        .mount_whole()
        .child(por_turnos(dentro, Turno::Releva, quieto));
    Some(al_paso(pieza, quieto).child(al_paso(hoja, quieto)))
}

/// Lo que mide de ancho lo de dentro de un cuadro.
pub(crate) fn por_dentro(l: &Lienzo) -> f32 {
    (l.ancho - 2.0 * MARGEN).min(ANCHO) - 2.0 * RELLENO
}

/// Lo primero de un cuadro: qué es, a la izquierda, y cómo se cierra.
fn con_equis(que_es: El, equis: Option<El>) -> El {
    row()
        .w_full()
        .gap(16.0)
        .items_start()
        .child(que_es.grow(1.0).min_w(0.0))
        .children(equis)
}

fn nombre_y_porque(l: &Lienzo, titulo: String, explicacion: &str) -> El {
    col()
        .gap(6.0)
        .child(
            text(titulo)
                .role("heading")
                .font(l.k.text(TextStyle::new(17.0, 600.0)))
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .children((!explicacion.is_empty()).then(|| {
            text(explicacion)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap()
        }))
}

fn equis(l: &Lienzo, cerrar: fn(&mut State)) -> El {
    IconButton::new(&icons::QUITAR)
        .variant(IconButtonVariant::GhostMuted)
        .dice(t!("Cerrar este cuadro"))
        .on_press(cerrar)
        .build(&l.k)
}

/// Un cuadro que lleva por su cuenta una sección, sin ser un [`Dialogo`]: por fuera, igual que los demás. `ancho` es lo
/// que mide lo de dentro donde sobra sitio. Con algo `escrito`, un clic fuera no lo cierra.
pub(super) fn suelto(
    l: &Lienzo,
    clave: &'static str,
    ancho: Option<f32>,
    titulo: String,
    [cuerpo, pie]: [El; 2],
    (cerrar, escrito): (fn(&mut State), bool),
) -> El {
    let ancho = ancho.map_or(ANCHO, |dentro| dentro + 2.0 * RELLENO);
    let dentro = col()
        .w_full()
        .max_h(l.alto - 2.0 * (MARGEN + RELLENO))
        .gap(22.0)
        .child(con_equis(
            nombre_y_porque(l, formato::partible(&titulo), ""),
            Some(equis(l, cerrar).key(format!("cerrar-{clave}"))),
        ))
        .child(que_cede(cuerpo))
        .child(pie);
    cristal(
        l,
        col()
            .w((l.ancho - 2.0 * MARGEN).min(ancho))
            .padding(RELLENO),
    )
    .key(clave)
    .role("dialog")
    .label(crate::idioma::dicho(titulo))
    .modal(!escrito, cerrar)
    .child(dentro)
}

/// El cuerpo de un cuadro: si no cabe todo, cede él y se desplaza. El título, la equis y los botones no se van de la
/// ventana.
fn que_cede(cuerpo: El) -> El {
    /// Lo que asoma por los lados sin que se corte: el anillo del foco y el fondo de una fila señalada.
    const ASOMA: f32 = 10.0;
    let en_y = |e: &El| e.style.overflow().y;
    // El que ya se desplaza tiene su tope y su fundido.
    let caja = if en_y(&cuerpo) == en_y(&el().scroll(ScrollSpec::default())) {
        cuerpo
    } else {
        col()
            .key("cuerpo-del-cuadro")
            .self_stretch()
            .mx(-ASOMA)
            .px(ASOMA)
            .scroll(ScrollSpec::default())
            .scroll_margin(FUNDIDO)
            .scroll_edge_fade(FUNDIDO)
            .child(cuerpo)
    };
    caja.shrink().min_h(0.0)
}

/// Una lista dentro de un cuadro, con su propio tope. Con la letra grande no lo tiene: se desplaza el cuadro entero, y
/// no una cosa dentro de otra.
pub(super) fn con_tope(l: &Lienzo, lista: El, alto: f32) -> El {
    if letra_grande(l) {
        lista
    } else {
        lista
            .max_h(alto)
            .scroll(ScrollSpec::default())
            .scroll_margin(FUNDIDO)
            .scroll_edge_fade(FUNDIDO)
    }
}

/// Lo que se ve en un diálogo: si cambia, cambia entero.
fn cara(s: &State, dialogo: &Dialogo) -> String {
    let tipo = std::mem::discriminant(dialogo);
    let paso = match dialogo {
        Dialogo::Compartir(paso) => format!("{:?}", std::mem::discriminant(paso)),
        Dialogo::Carpetas(cuadro) => format!("{:?}", std::mem::discriminant(cuadro)),
        Dialogo::Casa(cuadro) => format!("{:?}", std::mem::discriminant(cuadro)),
        Dialogo::Llegar(cuadro) => format!("{cuadro:?} {}", super::llegar::cara(s, cuadro)),
        Dialogo::Traer(paso) => format!("{:?}", std::mem::discriminant(paso)),
        Dialogo::Instalar { paso, .. } => format!("{:?}", std::mem::discriminant(paso)),
        Dialogo::DeWindows { id } => super::de_windows::cara(s, id),
        Dialogo::Desinstalar { paso, .. } => format!("{:?}", std::mem::discriminant(paso)),
        Dialogo::Despedida { paso, .. } => format!("{:?}", std::mem::discriminant(paso)),
        Dialogo::Licencias { abierta, .. } => format!("{abierta:?}"),
        Dialogo::Cuarentena { devolver } => devolver.is_some().to_string(),
        Dialogo::Asistente {
            panorama,
            todo,
            borrar,
        } => format!("{} {todo} {}", panorama.is_some(), borrar.is_some()),
        _ => String::new(),
    };
    format!("{tipo:?} {paso}")
}

/// Un percance que pide algo se queda hasta que se hace, y a media desinstalación no hay dónde volver.
fn sin_salida(s: &State) -> bool {
    crate::despedida::sin_vuelta(s)
        || matches!(s.dialogo, Some(Dialogo::Percance))
            && s.percances
                .first()
                .is_some_and(|p| !matches!(p.salida, Salida::Leido | Salida::Contado))
}

fn cerrar(s: &mut State) {
    if sin_salida(s) {
        return;
    }
    if matches!(s.dialogo, Some(Dialogo::PorApagar)) {
        // Quitarlo de delante también es decir que no.
        crate::al_acabar::elegir(s, AlAcabar::Nada);
        return;
    }
    if matches!(s.dialogo, Some(Dialogo::Percance)) {
        crate::percances::cerrar(s);
    } else {
        s.dialogo = None;
    }
}

fn lo_guardado(l: &Lienzo, g: &LoGuardado) -> Partes {
    let parrafo = |texto: String, tinta| text(texto).font(l.k.ty.ui).color(tinta).wrap();
    let cuerpo = col()
        .w_full()
        .gap(8.0)
        .child(parrafo(
            tf!(
                "Ocupa {}. ¿La mando a la Papelera?",
                formato::tamano(g.ocupa)
            ),
            l.tk.tinta[0],
        ))
        .child(parrafo(
            t!("Se hizo al estrenar Undaload. Tus descargas y tus ajustes de ahora no están en ella: no se \
             pierde nada de lo que usas.")
                .to_owned(),
            l.tk.tinta[1],
        ));
    let tirar = Button::new(t!("A la Papelera"))
        .skin(peligro(&l.k))
        .on_press(crate::herencia::tirar_lo_guardado)
        .build(&l.k)
        .key("tirar-lo-guardado");
    (*COPIA, "", cuerpo, con_salida(l, t!("Ahora no"), tirar))
}

/// ¿Hace falta otro botón para salir?
fn con_salir_aparte(salida: Salida) -> bool {
    matches!(salida, Salida::Ajenos(toca) if toca != Toca::Salir)
}

fn percance(l: &Lienzo, p: &Percance) -> Partes {
    let copia = p.copia.clone().map(|copia| {
        Button::new(t!("Ver la dañada en el Finder"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if tx.reveal_path(&copia).ha_fallado("macOS") {
                    s.avisar(
                        Tono::Mal(Sujeto::archivo(&copia)),
                        t!("No se encuentra el archivo"),
                    );
                }
            })
            .build(&l.k)
            .key("percance-copia")
    });
    let salida = p.salida;
    if salida == Salida::Esperar {
        let espera = row().w_full().justify_end().child(super::marea::olita(l));
        let texto = text(p.texto.clone()).font(l.k.ty.ui);
        return (p.titulo, "", texto.color(l.tk.tinta[1]).wrap(), espera);
    }
    let primero = Button::new(crate::idioma::dicho(match salida {
        Salida::Leido | Salida::Contado => t!("Entendido"),
        Salida::Salir => t!("Salir de Undaload"),
        Salida::ElegirRed => t!("Elegir la VPN"),
        Salida::Ajenos(Toca::AbrirLaOtra) => t!("Abrir la otra"),
        Salida::Ajenos(Toca::Salir) => t!("Salir de Undaload"),
        Salida::Ajenos(Toca::Buscar) => t!("Buscar la versión nueva"),
        Salida::Ajenos(Toca::Colocar) => t!("Pasar a Aplicaciones"),
        Salida::Esperar | Salida::Ajenos(Toca::Esperar) => "",
    }))
    .skin(principal(&l.k, &l.tk))
    .on_press(move |s: &mut State, tx: &mut Tx| match salida {
        Salida::Leido | Salida::Contado => crate::percances::cerrar(s),
        Salida::Salir => tx.quit(),
        Salida::ElegirRed => crate::percances::elegir_vpn(s),
        Salida::Ajenos(toca) => crate::percances::con_los_ajenos(s, tx, toca),
        Salida::Esperar => {}
    })
    .build(&l.k)
    .key("percance-leido");
    let primero = if salida == Salida::Ajenos(Toca::Esperar) {
        super::marea::olita(l)
    } else {
        primero
    };
    // Con otra cosa que hacer, salir también tiene que estar a mano: aquí no se puede seguir.
    let salir = con_salir_aparte(salida).then(|| {
        Button::new(t!("Salir de Undaload"))
            .variant(ButtonVariant::Ghost)
            .on_press(|_: &mut State, tx: &mut Tx| tx.quit())
            .build(&l.k)
            .key("percance-salir")
    });
    let sin_vpn = (salida == Salida::ElegirRed).then(|| {
        Button::new(t!("Seguir sin VPN"))
            .variant(ButtonVariant::Ghost)
            .on_press(crate::percances::seguir_sin_vpn)
            .build(&l.k)
            .key("seguir-sin-vpn")
    });
    (
        p.titulo,
        "",
        text(p.texto.clone())
            .font(l.k.ty.ui)
            .color(l.tk.tinta[1])
            .wrap(),
        pie(
            l,
            [copia, sin_vpn, salir].into_iter().flatten().collect(),
            primero,
        ),
    )
}

/// Dejar la VPN elegida: qué dirección se verá, y las dos salidas.
fn sin_vpn(s: &State, l: &Lienzo, se_ve: SeVe) -> Partes {
    let vpn = crate::la_vpn::dicha(&s.preferencias);
    let (cual, dice) = match se_ve {
        SeVe::LaSuya(ip) => (
            ip.map_or_else(|| t!("La de tu conexión").to_owned(), |ip| ip.to_string()),
            if crate::la_vpn::falta(&s.preferencias) {
                tf!(
                    "«{vpn}» no está conectada, y las descargas la están esperando. Sin ella, quien comparta contigo y las webs de las que descargues verán la dirección de tu conexión."
                )
            } else {
                tf!(
                    "Quien comparta contigo y las webs de las que descargues verán la dirección de tu conexión, y no la de «{vpn}»."
                )
            },
        ),
        SeVe::LaDeLaVpn => (
            tf!("La de «{vpn}»"),
            tf!(
                "Mientras «{vpn}» siga conectada, todo este Mac sale por ella. Si se corta, las descargas ya no la \
                 esperarán, y se verá la dirección de tu conexión."
            ),
        ),
        SeVe::LaDelProxy => (
            t!("La de tu proxy").to_owned(),
            t!("Las descargas siguen yendo por tu proxy.").to_owned(),
        ),
    };
    let renglon = row()
        .key("se-vera")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .flex_wrap()
        .radius(12.0)
        .fill(l.tk.fill[1])
        .child(
            text(t!("Dirección que se verá"))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1]),
        )
        .child(
            text(cual)
                .font(l.k.ty.ui_medium)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0])
                .selectable(true),
        );
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(text(dice).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap())
        .child(renglon);
    let sin = Button::new(t!("Seguir sin VPN"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| {
            s.dialogo = None;
            runtime::elegir_red(s, None);
        })
        .build(&l.k)
        .key("seguir-sin-vpn");
    let con = Button::new(t!("Seguir con la VPN"))
        .skin(principal(&l.k, &l.tk))
        .on_press(cerrar)
        .build(&l.k)
        .key("seguir-con-vpn");
    (
        t!("¿Descargar sin tu VPN?"),
        "",
        cuerpo,
        pie(l, vec![sin], con),
    )
}

/// Ancho de un diálogo y aire entre su borde y lo que lleva dentro.
const ANCHO: f32 = 500.0;
const RELLENO: f32 = 26.0;
/// Y entre el cuadro y la ventana.
const MARGEN: f32 = 16.0;
/// Lo que tarda en apagarse lo que sigue por debajo.
const FUNDIDO: f32 = 24.0;
/// Lo que ocupan en «Añadir» el título, los botones y el aire de alrededor.
const FUERA_DEL_CUERPO: f32 = 210.0;

/// Lo que puede medir el cuerpo de un cuadro sin echar de la ventana su título ni sus botones, que crecen con la
/// letra.
pub(super) fn alto_del_cuerpo(l: &Lienzo) -> f32 {
    (l.alto - l.k.text_size(FUERA_DEL_CUERPO)).max(160.0)
}

/// Lo que queda para lo de dentro de un diálogo.
pub(super) fn interior(l: &Lienzo) -> f32 {
    (l.ancho - 2.0 * MARGEN).min(ANCHO) - 2.0 * RELLENO
}

/// Campo hundido en el vidrio, con aire alrededor del texto.
pub(crate) fn hueco(l: &Lienzo, campo: El) -> El {
    row()
        .w_full()
        .px(14.0)
        .py(8.0)
        .items_center()
        .radius(12.0)
        .fill(l.tk.relleno_campo())
        .border(1.0, l.tk.line[2])
        .child(campo.grow(1.0).min_w(0.0))
}

/// Un campo entre otros mandos, con su título encima: escrito algo, el texto de ayuda ya no está para decirlo.
pub(super) fn campo_con_titulo(l: &Lienzo, titulo: &str, campo: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(dato(l, titulo))
        .child(hueco(l, campo))
}

pub(super) type Partes = (&'static str, &'static str, El, El);

/// El pie de un cuadro. En una línea, a la derecha, y el principal el último. Con más de dos botones en estrecho o con
/// la letra grande, o con dos si se juntan las dos cosas, no caben: van como en [`pie_de_varios`].
pub(super) fn pie(l: &Lienzo, otros: Vec<El>, principal: El) -> El {
    let caben = match (l.compacto, letra_grande(l)) {
        (false, false) => true,
        (true, true) => false,
        _ => otros.len() < 2,
    };
    if caben {
        en_una_linea(otros, principal)
    } else {
        pie_de_varios(l, otros, principal)
    }
}

fn en_una_linea(otros: Vec<El>, principal: El) -> El {
    row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .flex_wrap()
        .children(otros)
        .child(principal)
}

/// Un pie de nombres largos: en estrecho o con la letra grande, el principal va arriba, a lo ancho, y los demás se
/// reparten lo de abajo, aunque sea uno.
pub(super) fn pie_de_varios(l: &Lienzo, otros: Vec<El>, principal: El) -> El {
    let grande = letra_grande(l);
    if !l.compacto && !grande {
        return en_una_linea(otros, principal);
    }
    let abajo = row().w_full().gap(8.0);
    let abajo = if grande {
        // Dos nombres largos no caben a medias: el que no quepa pasa a la siguiente.
        abajo
            .flex_wrap()
            .children(otros.into_iter().map(|b| b.grow(1.0)))
    } else {
        // A partes iguales, salvo el que mida más que la suya.
        abajo.children(otros.into_iter().map(|b| b.grow(1.0).flex_basis(0.0)))
    };
    col()
        .w_full()
        .gap(8.0)
        .child(principal.w_full())
        .child(abajo)
}

/// La salida de un cuadro, sin peso.
pub(super) fn cancelar(l: &Lienzo) -> El {
    Button::new(t!("Cancelar"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| s.dialogo = None)
        .build(&l.k)
        .key("cancelar")
}

pub(super) fn botones(l: &Lienzo, primero: impl Into<Option<El>>) -> El {
    con_salida(l, t!("Cancelar"), primero)
}

/// Lo que ya ha acabado no se cancela: su salida es «Cerrar».
pub(super) fn con_salida(l: &Lienzo, salida: &'static str, primero: impl Into<Option<El>>) -> El {
    let boton =
        Button::new(crate::idioma::dicho(salida)).on_press(|s: &mut State| s.dialogo = None);
    let Some(primero) = primero.into() else {
        // Ella sola es lo único que hay que hacer: con fondo, y sin el color de lo principal.
        return row()
            .w_full()
            .justify_end()
            .child(boton.build(&l.k).key("cancelar"));
    };
    let salida = boton
        .variant(ButtonVariant::Ghost)
        .build(&l.k)
        .key("cancelar");
    pie(l, vec![salida], primero)
}

/// Lo que solo se puede cerrar.
pub(super) fn cerrar_y_ya(l: &Lienzo) -> El {
    con_salida(l, t!("Cerrar"), None)
}

fn no_cabe(l: &Lienzo, titulo: &str, tamano: u64, libre: u64, admite_otra: bool) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(8.0)
        .child(
            text(crate::obra::titulo(titulo))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            text(crate::sitio::medidas(tamano, libre))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap(),
        )
        .children((!admite_otra).then(|| {
            dato(
                l,
                t!("Mientras se descarga, eD2k la guarda en el disco del Mac: elegir otra carpeta no serviría."),
            )
            .max_lines(0)
        }));
    let otra = admite_otra.then(|| {
        Button::new(t!("Otra carpeta"))
            .on_press(|_: &mut State, tx: &mut Tx| crate::sitio::otra_carpeta(tx))
            .build(&l.k)
            .key("otra-carpeta")
    });
    let hacer = Button::new(t!("Hacer sitio"))
        .skin(principal(&l.k, &l.tk))
        .on_press(crate::sitio::hacer)
        .build(&l.k)
        .key("hacer-sitio");
    let otros = [Some(cancelar(l)), otra].into_iter().flatten().collect();
    let pie = pie(l, otros, hacer);
    (t!("No cabe"), "", cuerpo, pie)
}

/// Qué se hace con lo que ya hay al cambiar de carpeta. Dejarlo es lo que no toca nada.
fn mudar(
    s: &State,
    l: &Lienzo,
    nueva: &std::path::Path,
    cuantas: usize,
    ocupan: u64,
    no_caben: Option<u64>,
) -> Partes {
    let hay = match (cuantas, ocupan) {
        (1, 0) => t!("Tienes 1 descarga").to_owned(),
        (n, 0) => tf!("Tienes {n} descargas"),
        (1, b) => tf!("Tienes 1 descarga, de {}", formato::tamano(b)),
        (n, b) => tf!("Tienes {n} descargas, que ocupan {}", formato::tamano(b)),
    };
    let parrafo = |texto: String, tinta| text(texto).font(l.k.ty.ui).color(tinta).wrap();
    let cuerpo = col()
        .w_full()
        .gap(8.0)
        .child(parrafo(
            tf!("Lo nuevo se guardará en {}.", formato::ruta_visible(nueva)),
            l.tk.tinta[0],
        ))
        .child(parrafo(
            tf!(
                "{hay} en la carpeta de ahora. Si se quedan, siguen funcionando igual; solo lo de eD2k \
                 deja de compartirse."
            ),
            l.tk.tinta[1],
        ));
    let sonando = s.viendo.as_ref().is_some_and(Viendo::es_musica);
    let ojo = match no_caben {
        Some(libre) => Some(tf!("Allí no caben: quedan {}.", formato::tamano(libre))),
        None if sonando => Some(t!("Si las mueves, se para la música.").to_owned()),
        None if s.viendo.is_some() || s.aparte.is_some() => {
            Some(t!("Si las mueves, se cierra lo que estás viendo.").to_owned())
        }
        None => None,
    };
    let cuerpo = cuerpo.children(ojo.map(|dicho| parrafo(dicho, l.tk.warn).key("mudar-ojo")));
    let (a, b) = (nueva.to_owned(), nueva.to_owned());
    let llevar = Button::new(t!("Moverlas"))
        .disabled(no_caben.is_some())
        .on_press(move |s: &mut State| runtime::cambiar_carpeta(s, a.clone(), true))
        .build(&l.k)
        .key("moverlas-tambien");
    let dejar = Button::new(t!("Dejarlas ahí"))
        .skin(principal(&l.k, &l.tk))
        .on_press(move |s: &mut State| runtime::cambiar_carpeta(s, b.clone(), false))
        .build(&l.k)
        .key("dejar-donde-estan");
    let pie = pie(l, vec![cancelar(l), llevar], dejar);
    (t!("Cambiar la carpeta de descargas"), "", cuerpo, pie)
}

fn mudado(l: &Lienzo, movidas: usize, total: usize, quedan: &[(String, String)]) -> Partes {
    let mut lista = col()
        .w_full()
        .gap(10.0)
        .max_h((l.alto - 260.0).max(120.0))
        .scroll(ScrollSpec::default())
        .child(
            dato(
                l,
                tf!("Se han movido {movidas} de {total}. Estas siguen donde estaban:"),
            )
            .max_lines(0),
        );
    for (i, (nombre, motivo)) in quedan.iter().enumerate() {
        lista = lista.child(
            col()
                .key(format!("queda-{i}"))
                .w_full()
                .gap(2.0)
                .child(
                    text(crate::obra::titulo(nombre))
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .child(dato(l, formato::mayuscula(motivo)).max_lines(0)),
        );
    }
    (
        t!("No se ha podido mover todo"),
        t!("No se ha perdido nada, y todo sigue en tu lista."),
        lista,
        cerrar_y_ya(l),
    )
}

fn conexion(s: &State, l: &Lienzo) -> Partes {
    use crate::conexion::Arreglo;
    let c = crate::conexion::de(s);
    let (titulo, subtitulo) = match c.arreglo {
        Some(Arreglo::QuitarTranquilo) => (t!("Modo tranquilo"), c.texto),
        Some(Arreglo::QuitarLimite) => (t!("Límite de descarga"), c.texto),
        Some(Arreglo::QuitarHorario) => (t!("Horario de descarga"), c.texto),
        None if s.respiro == Respiro::DejaSitio => (t!("Dejando sitio"), c.texto),
        _ => (c.texto, ""),
    };
    let cuerpo = col()
        .w_full()
        .gap(6.0)
        .child(text(c.causa).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
        .children(
            c.motivo
                .map(|m| text(m).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap()),
        );
    let ajustes = Button::new(t!("Ajustes de conexión"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| {
            ajustes::abrir_tras_el_cuadro(s, ajustes::Apartado::Conexion);
        })
        .build(&l.k)
        .key("ajustes-de-conexion");
    let arreglar = c.arreglo.map(|arreglo| {
        Button::new(crate::idioma::dicho(arreglo.nombre()))
            .skin(principal(&l.k, &l.tk))
            .on_press(move |s: &mut State| crate::conexion::arreglar(s, arreglo))
            .build(&l.k)
            .key("arreglar-conexion")
    });
    let pie = match arreglar {
        // «Quitar el modo tranquilo» no cabe al lado en estrecho.
        Some(arreglar) => pie_de_varios(l, vec![ajustes], arreglar),
        None => row().w_full().justify_end().child(ajustes),
    };
    (titulo, subtitulo, cuerpo, pie)
}

fn nombres(l: &Lienzo, arbol: &crate::nombres::Arbol, fallo: Option<&str>) -> Partes {
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(super::nombres::lista(l, arbol, crate::nombres::del_dialogo))
        .children(fallo.map(|f| estado(l, &icons::ALERTA, f.to_owned(), l.tk.warn)));
    let pie = botones(
        l,
        Button::new(t!("Cambiar"))
            .skin(principal(&l.k, &l.tk))
            .on_press(crate::nombres::aplicar)
            .build(&l.k)
            .key("cambiar-nombres"),
    );
    let (titulo, donde) = if arbol.filas.len() == 1 {
        (
            t!("Cambiar el nombre"),
            t!("Cambia en tu Mac. A los demás se les sigue compartiendo igual."),
        )
    } else {
        (
            t!("Cambiar nombres"),
            t!("Cambian en tu Mac. A los demás se les sigue compartiendo igual."),
        )
    };
    (titulo, donde, cuerpo, pie)
}

/// Con la búsqueda privada puesta: si va por Tor o, si no puede, que saldría con la conexión de la persona. Se dice antes de
/// que lo pida.
fn por_donde_va(s: &State, l: &Lienzo, enlaces: &[Enlace]) -> Option<El> {
    let por_la_normal = s.pagina.as_ref().is_some_and(|p| p.modo.por_la_normal);
    if !s.preferencias.privada || enlaces.is_empty() || por_la_normal {
        return None;
    }
    let por_tor = |e: &Enlace| matches!(e, Enlace::Pagina(_));
    let (alguno_no, alguno_si) = (!enlaces.iter().all(por_tor), enlaces.iter().any(por_tor));
    let dice = match (alguno_no, alguno_si) {
        (false, _) if crate::si_tor_falla::por_la_normal(s) => {
            t!("Tor no responde: irá por tu conexión normal, y quien lo da verá tu dirección")
        }
        (false, _) => return Some(estado(l, &icons::RED, t!("Va por Tor"), l.tk.tinta[1])),
        (true, false) => t!(
            "Esto no puede ir por Tor: sale con tu conexión, y quienes lo comparten ven tu dirección. Si no quieres, cierra este cuadro"
        ),
        (true, true) => t!(
            "Los torrents y eD2k no pueden ir por Tor: salen con tu conexión, y quienes los comparten ven tu dirección. Lo demás va por Tor"
        ),
    };
    Some(estado(l, &icons::ALERTA, dice, l.tk.warn).key("por-donde-va"))
}

fn anadir(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Anadir { texto, carpeta }) = &s.dialogo else {
        return ("", "", el(), el());
    };
    let varios = Enlace::varios(&texto.text);
    let enlace = varios.first().cloned();
    let mal = enlace.is_none() && !texto.text.trim().is_empty();
    let es_pagina = varios.len() == 1 && matches!(enlace, Some(Enlace::Pagina(_)));
    let lote = s.lote.as_ref();
    let aviso = match &enlace {
        _ if let Some(lote) = lote => super::lote::cuerpo(s, l, lote),
        Some(e @ Enlace::Pagina(_)) => {
            col()
                .w_full()
                .gap(6.0)
                .child(super::pagina::pagina(s, l))
                .children(super::nombrar::lo_que_se_comprueba(s, l))
                .children(
                    s.pagina
                        .as_ref()
                        .map_or_else(
                            || runtime::ya_esta(s, e, Calidad::default()),
                            |p| paginas::ya_esta(s, p),
                        )
                        .then(|| dato(l, t!("Ya está en tus descargas"))),
                )
        }
        Some(enlace) => {
            // Un magnet sin nombre lo trae en cuanto se sabe qué hay dentro.
            let nombre = s
                .nombrar
                .as_ref()
                .and_then(|n| n.nombre_del_torrent(enlace.texto()))
                .map_or_else(|| enlace.nombre(), str::to_owned);
            let visto = estado(l, &icons::HECHO, crate::obra::titulo(&nombre), l.tk.ok);
            if runtime::ya_esta(s, enlace, Calidad::default()) {
                col()
                    .w_full()
                    .gap(6.0)
                    .child(visto)
                    .child(dato(l, t!("Ya está en tus descargas")))
            } else {
                visto
            }
        }
        None if mal => estado(
            l,
            &icons::ALERTA,
            t!("No parece un enlace que se pueda descargar"),
            l.tk.warn,
        ),
        None => dato(
            l,
            t!("Puede ser un vídeo, un archivo, un enlace magnet o un enlace eD2k. También puedes soltar un .torrent en la \
             ventana."),
        )
        .max_lines(0),
    };
    // Con varios lo dice su lista.
    let cortados = (lote.is_none() && enlace.is_some())
        .then(|| crate::enlace::Hallado::en(&texto.text).cortados)
        .and_then(|cuales| super::lote::cortados(l, &cuales));
    /// Con menos, Rune no le dejaría recibir el clic.
    const SIN_VERSE: f32 = 0.002;
    // Reconocido, debajo sale su nombre: basta con una línea, y entero al pulsar en él.
    let lineas = match (lote, &enlace) {
        (Some(_), _) => 2,
        (None, Some(_)) if !s.enlace_entero => 1,
        _ => 6,
    };
    let reconocido = lote.is_none() && enlace.is_some();
    let resumido = reconocido && !s.enlace_entero;
    // Leído lo que trae, el enlace ya no hace falta: se queda en un renglón, que se abre al pulsarlo.
    let leido = lote.is_none() && s.nombrar.as_ref().is_some_and(|n| n.torrent.is_some());
    let del_enlace = |campo: El| {
        if leido && resumido {
            // Con la misma forma que el campo, para que no pierda el cursor.
            row()
                .w_full()
                .h(l.k.text_size(22.0))
                .items_center()
                .child(campo.grow(1.0).min_w(0.0))
        } else {
            hueco(l, campo)
        }
    };
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(
            del_enlace(
                // El campo parte por la interrogación y enseñaría «magnet:?». Encima va el enlace seguido; debajo sigue él, con
                // su foco y sus teclas.
                el().child(
                    // De varias líneas para que una lista pegada no se junte en un solo enlace.
                    TextArea::new(texto)
                        .plain()
                        .label(t!("Enlace"))
                        .placeholder(super::piezas::ayuda("https://…, magnet: o ed2k://"))
                        // Con la lista debajo, lo pegado ya se lee en ella.
                        .auto_grow(1, lineas)
                        .wrap_anywhere()
                        .width(None)
                        .on_edit(|s: &mut State| match &mut s.dialogo {
                            Some(Dialogo::Anadir { texto, .. }) => texto,
                            _ => &mut s.consulta,
                        })
                        .on_change(|s: &mut State, _: &mut Tx| crate::paginas::al_escribir(s))
                        .on_submit(|s: &mut State, _: &mut Tx| runtime::anadir(s))
                        .build(&l.k)
                        .key("enlace")
                        .opacity(if resumido { SIN_VERSE } else { 1.0 }),
                )
                .children(resumido.then(|| {
                    row()
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .items_center()
                        // El aire que lleva el campo por dentro.
                        .px(if leido { 0.0 } else { 8.0 })
                        .inert()
                        .a11y_hidden()
                        .child(
                            rune::text(texto.text.trim().to_owned())
                                .key("enlace-resumido")
                                .font(if leido { l.k.ty.text_small } else { l.k.ty.ui })
                                .color(l.tk.tinta[if leido { 2 } else { 0 }])
                                .truncate(),
                        )
                })),
            )
            .on_any_press(move |s: &mut State, _, donde, _: &mut Tx| {
                let dentro =
                    (0.0..=donde.w).contains(&donde.x) && (0.0..=donde.h).contains(&donde.y);
                s.enlace_entero |= reconocido && dentro;
            }),
        )
        .child(aviso.min_h(l.k.text_size(20.0)))
        .children(por_donde_va(s, l, &varios))
        .children(cortados)
        .children(super::nombrar::partes(s, l, enlace.as_ref()))
        .children((enlace.is_none()).then(|| {
            row()
                .gap(8.0)
                .flex_wrap()
                .child(
                    Button::new(t!("Elegir un archivo .torrent"))
                        .icon(&icons::CARPETA)
                        .on_press(|_: &mut State, tx: &mut Tx| runtime::elegir_torrent(tx))
                        .build(&l.k)
                        .key("elegir-torrent"),
                )
                .child(
                    // Quien no tiene el enlace lo busca en su web, y de allí se baja con un toque.
                    Button::new(t!("Ir a una web"))
                        .icon(&icons::MUNDO)
                        .on_press(|s: &mut State| {
                            s.dialogo = None;
                            crate::navegador::puente::abrir(s, None);
                        })
                        .build(&l.k)
                        .help(t!("En el navegador de Undaload, sin anuncios"))
                        .key("ir-a-una-web"),
                )
        }))
        // De lo que no se ha podido mirar no hay nada que guardar todavía.
        .children(
            (!es_pagina
                || !matches!(
                    s.pagina.as_ref().and_then(|p| p.que.as_ref()),
                    Some(Err(_) | Ok(QueHay::Emision(_)))
                ))
            .then(|| destino(s, l, carpeta.as_deref(), &varios)),
        );
    // Con todas las opciones a la vista, o con la letra grande, puede no caber: se desplaza lo de en medio, y el
    // botón no se va.
    let cuerpo = cuerpo
        .key("cuerpo-de-anadir")
        .max_h(alto_del_cuerpo(l))
        .scroll(ScrollSpec::default())
        .scroll_margin(24.0)
        .scroll_edge_fade(24.0);
    let sin_nada = enlace.is_none()
        || s.nombrar.as_ref().is_some_and(|n| n.ninguno)
        || lote.is_some_and(|lote| lote.van() == 0)
        || es_pagina && s.pagina.as_ref().is_some_and(super::pagina::nada_que_bajar);
    // De una página que hay que abrir para seguir, volver a intentarlo da siempre lo mismo.
    let hay_que_abrirla = s
        .pagina
        .as_ref()
        .filter(|_| es_pagina)
        .is_some_and(super::pagina::hay_que_abrirla);
    let principal_suyo = Button::new(crate::idioma::dicho(
        match s.pagina.as_ref().filter(|_| es_pagina) {
            Some(_) if hay_que_abrirla => (*super::pagina::ABRIRLA).to_owned(),
            Some(p) => match &p.que {
                Some(Ok(QueHay::Lista(lista))) => super::pagina::boton_de_lista(p, lista),
                Some(Ok(QueHay::SinCifrar)) if s.preferencias.privada => {
                    t!("Seguir por mi conexión").to_owned()
                }
                Some(Ok(QueHay::SinCifrar)) => t!("Seguir sin cifrar").to_owned(),
                Some(Ok(QueHay::Copias(lista)))
                    if s.preferencias.privada && paginas::solo_en_claro(lista) =>
                {
                    t!("Descargar por mi conexión").to_owned()
                }
                Some(Ok(QueHay::Copias(lista))) if paginas::solo_en_claro(lista) => {
                    t!("Descargar sin cifrar").to_owned()
                }
                Some(Ok(QueHay::Copias(lista))) if lista.len() > 1 => {
                    tf!("Descargar los {}", lista.len())
                }
                Some(Err(_)) => t!("Volver a intentarlo").to_owned(),
                Some(Ok(QueHay::FaltanVideos | QueHay::FaltanGalerias)) => {
                    t!("Instalar y ver qué hay").to_owned()
                }
                Some(Ok(QueHay::Video(_))) => super::pagina::boton_de_video(p).to_owned(),
                Some(Ok(QueHay::Emision(e))) => match e.directo {
                    Directo::Radio => t!("Escuchar").to_owned(),
                    Directo::Imagen => t!("Ver"; "un vídeo").to_owned(),
                },
                _ => t!("Descargar").to_owned(),
            },
            None if es_pagina => t!("Ver qué hay").to_owned(),
            None if let Some(lote) = lote => match lote.van() {
                0 | 1 => t!("Descargar").to_owned(),
                n => tf!("Descargar los {n}"),
            },
            None => t!("Descargar").to_owned(),
        },
    ))
    .skin(principal(&l.k, &l.tk))
    .disabled(sin_nada)
    .on_press(move |s: &mut State, tx: &mut Tx| {
        if hay_que_abrirla {
            super::pagina::abrirla(s, tx);
        } else {
            runtime::anadir(s);
        }
    })
    .build(&l.k)
    .key("anadir");
    // Solo cuando el otro ya baja: si aún hay que mirar qué hay, no se sabe qué se dejaría en pausa. Y una
    // emisión en pausa se perdería.
    let se_baja = !sin_nada
        && (!es_pagina || s.pagina.as_ref().is_some_and(|p| {
            p.emision().is_none()
                && matches!(
                    &p.que,
                    Some(Ok(que)) if !matches!(que, QueHay::Emision(_) | QueHay::SinCifrar | QueHay::FaltanVideos | QueHay::FaltanGalerias)
                )
        }));
    let en_pausa = se_baja.then(|| {
        Button::new(t!("Añadir en pausa"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| runtime::anadir_en_pausa(s))
            .build(&l.k)
            .key("anadir-en-pausa")
    });
    let otra_vez = hay_que_abrirla.then(|| {
        Button::new(t!("Volver a intentarlo"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| runtime::anadir(s))
            .build(&l.k)
            .key("volver-a-intentarlo")
    });
    // Lo que se emite se graba o se ve: en pausa se perdería, así que ese sitio está libre.
    let se_ve = es_pagina
        && !sin_nada
        && s.pagina
            .as_ref()
            .and_then(paginas::Pagina::emision)
            .is_some_and(|e| !e.por_empezar);
    let ver = se_ve.then(|| {
        Button::new(t!("Ver"))
            .variant(ButtonVariant::Ghost)
            .on_press(paginas::ver_lo_que_se_emite)
            .build(&l.k)
            .label(t!("Verlo sin grabarlo"))
            .key("ver-lo-que-se-emite")
    });
    // Lo que se emite por su dirección no se baja: ni es una descarga ni hay nada que analizar.
    let emision = s
        .pagina
        .as_ref()
        .filter(|_| es_pagina)
        .and_then(|p| match &p.que {
            Some(Ok(QueHay::Emision(e))) => Some(e.directo),
            _ => None,
        });
    let seguirla = (emision == Some(Directo::Radio)).then(|| {
        Button::new(t!("Seguirla"))
            .variant(ButtonVariant::Ghost)
            .on_press(paginas::seguir_la_emisora)
            .build(&l.k)
            .help(t!("Se queda en Música, en Pódcast y radio"))
            .key("seguir-la-emisora")
    });
    let pie = if en_pausa.is_some() || otra_vez.is_some() || ver.is_some() || seguirla.is_some() {
        let otros = [Some(cancelar(l)), en_pausa, otra_vez, ver, seguirla];
        pie_de_varios(l, otros.into_iter().flatten().collect(), principal_suyo)
    } else {
        botones(l, principal_suyo)
    };
    if lote.is_some() {
        return (
            t!("Añadir varias descargas"),
            t!("Cada una va por su cuenta: si una falla, las demás siguen."),
            cuerpo,
            pie,
        );
    }
    let (titulo, explica) = match emision {
        Some(Directo::Radio) => (t!("Es una emisora"), ""),
        Some(Directo::Imagen) => (t!("Es una emisión en directo"), ""),
        None if leido => (
            t!("Añadir una descarga"),
            t!("Al terminar se analiza en busca de malware."),
        ),
        None => (
            t!("Añadir una descarga"),
            t!("Pega un enlace. Al terminar se analiza en busca de malware."),
        ),
    };
    (titulo, explica, cuerpo, pie)
}

/// Cuánto se lleva de lo que se instala la primera vez que se pide un vídeo.
pub(super) fn parte_de_videos(s: &State) -> f32 {
    let partes: Vec<f32> = Componente::VIDEO
        .iter()
        .map(|c| match s.componentes.get(c) {
            Some(EstadoComponente::Listo) => 1.0,
            Some(EstadoComponente::Preparando { progreso, .. }) => *progreso,
            _ => 0.0,
        })
        .collect();
    partes.iter().sum::<f32>() / partes.len() as f32
}

/// Cómo va, en una frase.
pub(crate) fn preparando_videos(s: &State) -> String {
    tf!(
        "Preparando lo necesario para vídeos, {:.0} %. Solo la primera vez.",
        parte_de_videos(s) * 100.0
    )
}

/// Dónde se guarda, y cómo cambiarlo solo para esta descarga.
fn destino(s: &State, l: &Lienzo, carpeta: Option<&std::path::Path>, enlaces: &[Enlace]) -> El {
    let suya = match s.pagina.as_ref().and_then(|p| p.que.as_ref()) {
        Some(Ok(QueHay::Lista(l))) if l.imagenes => crate::paginas::CARPETA_IMAGENES,
        Some(Ok(QueHay::Lista(l))) if l.archivos_directos => t!("Undaload"),
        Some(Ok(QueHay::Video(_) | QueHay::Lista(_))) => crate::paginas::CARPETA,
        _ => t!("Undaload"),
    };
    // La ruta entera: el nombre de la carpeta a secas no dice en qué disco ni dentro de qué está.
    let nombre = carpeta.map_or_else(
        || {
            let general = s.entorno.carpeta_de_descargas();
            let dentro = (suya != t!("Undaload")).then_some(suya);
            let entera = dentro.map_or_else(|| general.clone(), |d| general.join(d));
            // Sin carpeta general todavía, su nombre: nada detrás de «Se guarda en» no dice nada.
            Some(formato::ruta_visible(&entera))
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| suya.to_owned())
        },
        formato::ruta_visible,
    );
    // De una ruta se sigue la ruta; de un nombre a secas, se dice qué va dentro de qué.
    let dentro_de = |nombre: &str, suya: &str| {
        let separa = if nombre.contains('/') { "/" } else { " › " };
        format!("{nombre}{separa}{suya}")
    };
    // Una lista va a una carpeta con su nombre.
    let nombre = match s.pagina.as_ref().and_then(|p| p.que.as_ref()) {
        Some(Ok(QueHay::Lista(lista))) => {
            let suya = crate::lista_web::carpeta(std::path::Path::new(""), lista);
            dentro_de(&nombre, &suya.to_string_lossy())
        }
        _ => nombre,
    };
    // aMule comparte entera la carpeta que usa: lo suyo va en una propia, dentro de la elegida.
    let de_ed2k = enlaces.iter().filter(|e| matches!(e, Enlace::Ed2k(_)));
    let suya = dentro_de(&nombre, CARPETA_ED2K);
    let nombre = match de_ed2k.count() {
        0 => nombre,
        n if n == enlaces.len() => suya,
        _ => tf!("{nombre}; lo de eD2k, en {suya}"),
    };
    // En estrecho el nombre va debajo: al lado, con la letra grande, no le quedaba ni una palabra.
    let dicho = if l.compacto {
        col().gap(1.0)
    } else {
        row().gap(5.0)
    };
    al_paso(
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                dicho
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(t!("Se guarda en"))
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[2])
                            .nowrap(),
                    )
                    .child(
                        // A dónde va es lo que hay que saber antes de pulsar: en dos renglones si hace falta.
                        text(formato::partible(&nombre))
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[0])
                            .shrink()
                            .min_w(0.0)
                            .wrap_anywhere()
                            .max_lines(3)
                            .help_when_truncated(nombre),
                    ),
            )
            .child(
                al_borde(
                    Button::new(t!("Cambiar"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|_: &mut State, tx: &mut Tx| runtime::elegir_destino(tx))
                        .build(&l.k),
                )
                .key("cambiar-destino"),
            ),
        s.oceano.quieto.get(),
    )
}

fn indexador(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Indexador {
        base,
        clave,
        probando,
        fallo,
    }) = &s.dialogo
    else {
        return ("", "", el(), el());
    };
    let aviso = match fallo {
        _ if *probando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Preguntándole quién es"))),
        Some(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
        None => dato(l, t!("La clave se guarda en el Llavero de macOS")),
    };
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(hueco(
            l,
            TextInput::new(base)
                .plain()
                .label(t!("Dirección del buscador"))
                .placeholder(super::piezas::ayuda(
                    "http://127.0.0.1:9117/api/v2.0/indexers/…",
                ))
                .width(None)
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Indexador { base, .. }) => base,
                    _ => &mut s.consulta,
                })
                .on_submit(|s: &mut State, _: &mut Tx| runtime::anadir_indexador(s))
                .build(&l.k)
                .key("indexador-base"),
        ))
        .child(hueco(
            l,
            TextInput::new(clave)
                .plain()
                .label(t!("Clave de la API"))
                .placeholder(super::piezas::ayuda(t!("Clave de la API")))
                .secure()
                .width(None)
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Indexador { clave, .. }) => clave,
                    _ => &mut s.consulta,
                })
                .on_submit(|s: &mut State, _: &mut Tx| runtime::anadir_indexador(s))
                .build(&l.k)
                .key("indexador-clave"),
        ))
        .child(aviso.min_h(l.k.text_size(20.0)));
    let pie = botones(
        l,
        Button::new(t!("Comprobar y añadir"))
            .skin(principal(&l.k, &l.tk))
            .disabled(*probando || base.text.trim().is_empty())
            .on_press(|s: &mut State| runtime::anadir_indexador(s))
            .build(&l.k)
            .key("anadir-indexador"),
    );
    let explica = t!(
        "Copia la dirección que te da Jackett o Prowlarr, los programas que buscan en otras webs."
    );
    (t!("Añadir un buscador tuyo"), explica, cuerpo, pie)
}

/// Nombre visible de un campo: lleno, el texto de ayuda ya no se ve.
pub(super) fn etiqueta(l: &Lienzo, nombre: &str) -> El {
    text(nombre)
        .font(l.k.ty.text_small_medium)
        .color(l.tk.tinta[1])
        .mt(4.0)
        .mb(-4.0)
}

/// Títulos de muestra en la vista previa.
const MUESTRA: usize = 3;

fn lista_bloqueo(
    l: &Lienzo,
    direccion: &rune::TextEdit,
    leyendo: bool,
    fallo: Option<&str>,
) -> Partes {
    let campo = TextInput::new(direccion)
        .plain()
        .label(t!("Dirección de la lista"))
        .placeholder(super::piezas::ayuda("https://…/ipfilter.zip"))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::ListaBloqueo { direccion, .. }) => direccion,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| crate::bloqueo::poner_direccion(s))
        .build(&l.k)
        .key("bloqueo-direccion");
    let dice = match fallo {
        _ if leyendo => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Leyendo la lista"))),
        Some(motivo) => estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad),
        None => dato(
            l,
            t!("Vale la de eMule (ipfilter.dat), la de PeerGuardian (.p2p) o una de rangos de direcciones (CIDR), también \
             en .gz o .zip. La dirección se guarda en el Llavero, por si lleva una clave."),
        )
        .max_lines(0),
    };
    let cuerpo = col()
        .w_full()
        .gap(12.0)
        .child(hueco(l, campo))
        .child(
            row().child(
                Button::new(t!("Elegir un archivo de este Mac…"))
                    .disabled(leyendo)
                    .on_press(|_: &mut State, tx: &mut Tx| crate::bloqueo::elegir_archivo(tx))
                    .build(&l.k)
                    .key("bloqueo-archivo"),
            ),
        )
        .child(dice);
    let pie = botones(
        l,
        Button::new(t!("Poner la lista"))
            .skin(principal(&l.k, &l.tk))
            .disabled(leyendo || direccion.text.trim().is_empty())
            .on_press(crate::bloqueo::poner_direccion)
            .build(&l.k)
            .key("poner-bloqueo"),
    );
    (
        t!("Direcciones que Undaload evita"),
        t!("Undaload no se conectará con las direcciones que traiga. Se renueva sola cada día."),
        cuerpo,
        pie,
    )
}

fn canal(s: &State, l: &Lienzo) -> Partes {
    let Some(Dialogo::Canal {
        url,
        contiene,
        excluye,
        bajar,
        prueba,
        suyo,
        ..
    }) = &s.dialogo
    else {
        return ("", "", el(), el());
    };
    let direccion = runtime::la_del_canal(url, suyo.as_ref());
    let leido = matches!(prueba, PruebaCanal::Leido { url: u, .. } if u == direccion);
    // La regla de uno que ya se sigue se cambia aunque ahora no conteste.
    let el_mismo = suyo.as_ref().is_some_and(|(_, antes)| antes == direccion);
    let campo = |texto: &rune::TextEdit,
                 clave: &'static str,
                 nombre: &'static str,
                 ayuda: &'static str,
                 cual: fn(&mut State) -> &mut rune::TextEdit| {
        hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(crate::idioma::dicho(nombre))
                .placeholder(super::piezas::ayuda(ayuda))
                .width(None)
                .on_edit(cual)
                .on_submit(|s: &mut State, _: &mut Tx| runtime::anadir_canal(s))
                .build(&l.k)
                .key(clave),
        )
    };
    let mut cuerpo = col().w_full().gap(10.0).child(campo(
        url,
        "canal-url",
        t!("Dirección del canal"),
        if suyo.is_some() {
            t!("La de ahora, guardada en el Llavero")
        } else {
            "https://…/rss"
        },
        |s| match &mut s.dialogo {
            Some(Dialogo::Canal { url, .. }) => url,
            _ => &mut s.consulta,
        },
    ));
    if leido || el_mismo {
        cuerpo = cuerpo
            .child(etiqueta(l, t!("Solo si contiene estas palabras")))
            .child(campo(
                contiene,
                "canal-contiene",
                t!("Solo si contiene"),
                t!("castellano 1080p"),
                |s| match &mut s.dialogo {
                    Some(Dialogo::Canal { contiene, .. }) => contiene,
                    _ => &mut s.consulta,
                },
            ))
            .child(
                dato(
                    l,
                    t!("Para aceptar cualquiera de las dos, sepáralas con una barra: 1080p|2160p."),
                )
                .max_lines(0),
            )
            .child(etiqueta(l, t!("Nunca si contiene alguna de estas")))
            .child(campo(
                excluye,
                "canal-excluye",
                t!("Nunca si contiene"),
                "cam",
                |s| match &mut s.dialogo {
                    Some(Dialogo::Canal { excluye, .. }) => excluye,
                    _ => &mut s.consulta,
                },
            ))
            .child(
                row()
                    .w_full()
                    .py(4.0)
                    .gap(16.0)
                    .items_center()
                    .child(
                        text(t!("Descargar lo nuevo sin preguntar"))
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[0])
                            .wrap()
                            .min_w(0.0)
                            .grow(1.0),
                    )
                    .child(
                        super::ajustes::interruptor(
                            l,
                            t!("Descargar lo nuevo sin preguntar"),
                            *bajar,
                            |s| {
                                if let Some(Dialogo::Canal { bajar, .. }) = &mut s.dialogo {
                                    *bajar = !*bajar;
                                }
                            },
                        )
                        .el,
                    ),
            );
    }
    cuerpo = cuerpo.child(match prueba {
        PruebaCanal::Leyendo => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Leyendo el canal"))),
        PruebaCanal::Fallo(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
        PruebaCanal::Leido {
            nombre, titulos, ..
        } if leido => vista_previa(l, nombre, titulos, &contiene.text, &excluye.text),
        _ => dato(
            l,
            t!("La dirección se guarda en el Llavero, por si lleva una clave"),
        )
        .max_lines(0),
    });
    let pie = botones(
        l,
        Button::new(crate::idioma::dicho(
            if suyo.is_some() && (leido || el_mismo) {
                t!("Guardar")
            } else if leido {
                t!("Añadir canal")
            } else {
                t!("Comprobar")
            },
        ))
        .skin(principal(&l.k, &l.tk))
        .disabled(!el_mismo && (*prueba == PruebaCanal::Leyendo || direccion.is_empty()))
        .on_press(|s: &mut State| runtime::anadir_canal(s))
        .build(&l.k)
        .key("anadir-canal"),
    );
    (
        if suyo.is_some() {
            t!("Cambiar el canal")
        } else {
            t!("Añadir un canal RSS")
        },
        t!("Lo que salga a partir de ahora te llegará a Descargas."),
        cuerpo,
        pie,
    )
}

/// Qué cumpliría la regla con lo que trae el canal hoy.
fn vista_previa(l: &Lienzo, nombre: &str, titulos: &[String], contiene: &str, excluye: &str) -> El {
    let regla = Regla {
        contiene: contiene.to_owned(),
        excluye: excluye.to_owned(),
    };
    let cumplen: Vec<&String> = titulos.iter().filter(|t| regla.cumple(t)).collect();
    let resumen = if titulos.is_empty() {
        tf!("{nombre} no trae nada ahora mismo")
    } else {
        tf!(
            "De lo que trae hoy {nombre}, cumplen {} de {}",
            cumplen.len(),
            titulos.len()
        )
    };
    col()
        .key("vista-previa")
        .w_full()
        .gap(6.0)
        .child(if cumplen.is_empty() && !titulos.is_empty() {
            estado(l, &icons::ALERTA, resumen, l.tk.warn)
        } else {
            estado(l, &icons::HECHO, resumen, l.tk.ok)
        })
        .children(
            cumplen
                .into_iter()
                .take(MUESTRA)
                .map(|t| dato(l, t.clone()).pl(20.0)),
        )
}

fn compartir(s: &State, l: &Lienzo, reparto: &Reparto) -> Partes {
    let nombre = |texto: String| {
        text(texto)
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .wrap_anywhere()
            .max_lines(3)
    };
    match reparto {
        Reparto::Elegido {
            ruta,
            en_ed2k,
            privado,
            como,
        } => {
            let visible = ruta.file_name().unwrap_or_default().to_string_lossy();
            let cuerpo = col()
                .w_full()
                .gap(14.0)
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .items_center()
                        .child(tramado(
                            s,
                            l,
                            &icons::grande::CARPETA,
                            40.0,
                            l.tk.tinta[0],
                            (0.5, Agua::Marea),
                            "compartir",
                        ))
                        .child(nombre(visible.into_owned()).shrink()),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_start()
                        .child(icon(&icons::ALERTA, 16.0).color(l.tk.warn))
                        .child(
                            text(if privado.is_some() {
                                t!("Quien tenga su .torrent podrá descargarlo y ver tu dirección de \
                                 Internet. Comparte solo lo que sea tuyo o de libre difusión.")
                            } else if s.preferencias.torrents_por_proxy() {
                                t!("Los torrents van por tu proxy, y por él nadie puede llegar hasta este \
                                 Mac: no podrán descargarlo hasta que lo apagues.")
                            } else if s.preferencias.interfaz.is_empty() {
                                t!("Quien tenga el enlace podrá descargarlo y ver tu dirección de Internet. \
                                 Comparte solo lo que sea tuyo o de libre difusión.")
                            } else {
                                t!("Quien tenga el enlace podrá descargarlo y ver la dirección de tu \
                                 VPN, no la tuya. Comparte solo lo que sea tuyo o de libre difusión.")
                            })
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[1])
                            .wrap()
                            .shrink(),
                        ),
                )
                .child(
                    RadioGroup::new()
                        .key("con-quien-se-comparte")
                        .label(t!("Con quién se comparte"))
                        .hide_label()
                        .gap(12.0)
                        .item(
                            RadioItem::new(t!("Solo para quien yo diga"), privado.is_some())
                                .key("privado")
                                .on_select(|s: &mut State| {
                                    if let Some(Dialogo::Compartir(Reparto::Elegido {
                                        en_ed2k,
                                        privado,
                                        ..
                                    })) = &mut s.dialogo
                                    {
                                        privado.get_or_insert_default();
                                        // Al volver a «cualquiera», publicarlo se decide otra vez.
                                        *en_ed2k = en_ed2k.map(|_| false);
                                    }
                                }),
                        )
                        .item(
                            RadioItem::new(t!("Con cualquiera que tenga el enlace"), privado.is_none())
                                .key("publico")
                                .on_select(|s: &mut State| {
                                    if let Some(Dialogo::Compartir(Reparto::Elegido {
                                        privado, ..
                                    })) = &mut s.dialogo
                                    {
                                        *privado = None;
                                    }
                                }),
                        )
                        .build(&l.k),
                )
                .children(en_ed2k.filter(|_| privado.is_none()).map(|puesto| {
                    casilla(puesto, t!("Publicarlo también en eD2k y Kad"))
                        .on_toggle(|s: &mut State| {
                            if let Some(Dialogo::Compartir(Reparto::Elegido {
                                en_ed2k: Some(puesto),
                                ..
                            })) = &mut s.dialogo
                            {
                                *puesto = !*puesto;
                            }
                        })
                        .build(&l.k)
                        .min_h(DIANA)
                        .key("en-ed2k")
                        // Cuelga de «Con cualquiera».
                        .ml(26.0)
                }))
                .children((*en_ed2k == Some(true) && privado.is_none()).then(|| {
                    dato(
                        l,
                        t!("Ahí no hace falta el enlace: cualquiera puede encontrarlo buscando su nombre."),
                    )
                    .max_lines(0)
                    .pl(26.0)
                }))
                .children(privado.as_deref().map(rastreador_privado_en(l)))
                .child(como_se_hace(l, como));
            let falta = privado
                .as_ref()
                .is_some_and(|p| undaload_engines::rastreadores::leer(&p.text).is_empty())
                || leer_webs(&como.webs.text).is_none();
            let pie = botones(
                l,
                principal_boton(l, t!("Compartir"), !falta)
                    .on_press(|s: &mut State| runtime::compartir(s))
                    .build(&l.k)
                    .key("compartir-ya"),
            );
            (
                t!("Compartir desde este Mac"),
                t!("El original no se mueve ni se modifica."),
                cuerpo,
                pie,
            )
        }
        Reparto::Preparando { nombre: n } => (
            t!("Preparando el torrent"),
            t!("Se comprueba cada parte del torrent; con muchos gigas tarda un poco."),
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(nombre(n.clone()).shrink()),
            botones(l, None),
        ),
        Reparto::Hecho {
            nombre: n,
            privado: Some(id),
            ..
        } => ya_es_privado(l, nombre(n.clone()), id),
        Reparto::Hecho {
            nombre: n,
            magnet,
            en_ed2k,
            ed2k,
            aviso,
            privado: None,
        } => {
            let copiar = magnet.clone();
            let ofrecer = magnet.clone();
            (
                t!("Ya se está compartiendo"),
                t!("Mándaselo. Tu amigo lo abre con Undaload o con cualquier programa de torrents, y tu \
                 Mac tiene que seguir encendido y con Undaload abierta."),
                col()
                    .w_full()
                    .gap(12.0)
                    .child(nombre(n.clone()))
                    .child(
                        text(magnet.clone())
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[2])
                            .wrap_anywhere()
                            .max_lines(3)
                            .selectable(true),
                    )
                    .children(en_ed2k.then(|| {
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(
                                estado(
                                    l,
                                    &icons::HECHO,
                                    t!("También en eD2k y Kad"),
                                    l.tk.ok,
                                )
                                .grow(1.0),
                            )
                            .children(ed2k.clone().map(|enlace| {
                                Button::new(t!("Copiar enlace eD2k"))
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State, tx: &mut Tx| {
                                        tx.copy(enlace.clone());
                                        s.avisar(Tono::Bien, t!("Enlace copiado"));
                                    })
                                    .build(&l.k)
                                    .key("copiar-ed2k")
                            }))
                    }))
                    .children(
                        aviso
                            .clone()
                            .map(|a| estado(l, &icons::ALERTA, a, l.tk.warn)),
                    )
                    .child(
                        text(t!("Después lo tienes en Descargas: ábrelo y «Copiar el enlace para compartir»."))
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[2])
                            .wrap(),
                    ),
                pie(
                    l,
                    vec![
                        Button::new(t!("Compartir…"))
                            .on_press(move |_: &mut State, tx: &mut Tx| {
                                let enlace = ofrecer.clone();
                                tx.share(
                                    Share::new().text(ofrecer.clone()),
                                    "menu-compartir",
                                    move |s: &mut State, fin, tx| {
                                        // Cerrar la hoja sin elegir no es un fallo.
                                        if let Err(
                                            ShareError::Unsupported(_) | ShareError::Failed(_),
                                        ) = fin
                                        {
                                            tx.copy(enlace);
                                            s.avisar(Tono::Bien, t!("Enlace copiado"));
                                        }
                                    },
                                );
                            })
                            .build(&l.k)
                            .key("menu-compartir"),
                    ],
                        Button::new(t!("Copiar el enlace"))
                            .icon(&icons::COPIAR)
                            .skin(principal(&l.k, &l.tk))
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                tx.copy(copiar.clone());
                                s.dialogo = None;
                                s.avisar(Tono::Bien, t!("Enlace copiado"));
                            })
                            .build(&l.k)
                            .key("copiar-reparto"),
                    ),
            )
        }
        Reparto::Fallo(motivo) => (
            t!("No se pudo compartir"),
            t!("No se ha publicado nada."),
            estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
            row().w_full().justify_end().child(
                Button::new(t!("Cerrar"))
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cerrar"),
            ),
        ),
    }
}

fn quitar(l: &Lienzo, nombre: El, borra: bool, propia: bool, en_trozos: bool) -> Partes {
    (
        if propia {
            t!("¿Dejar de compartirlo?")
        } else if en_trozos {
            t!("¿Quitar todos sus trozos?")
        } else {
            t!("¿Quitar esta descarga?")
        },
        if propia {
            t!("Es tuyo: sale de la lista y se queda donde lo tienes.")
        } else if borra {
            t!("Si la quitas de eD2k, se borra lo que ya tenía descargado. No se puede deshacer.")
        } else {
            t!("Puedes dejar los archivos donde están o mandarlos a la Papelera.")
        },
        nombre,
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new(t!("Cancelar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cancelar"),
            )
            .children((!borra && !propia).then(|| {
                Button::new(t!("Mover a la Papelera"))
                    .variant(ButtonVariant::Danger)
                    .on_press(|s: &mut State| {
                        if let Some(Dialogo::Quitar { id, .. }) = s.dialogo.take() {
                            let ids = crate::comprimidos::con_ella(s, &id);
                            runtime::quitar_varias(s, ids, true);
                        }
                    })
                    .build(&l.k)
                    .key("a-la-papelera")
            }))
            .child(
                Button::new(crate::idioma::dicho(if propia {
                    t!("Dejar de compartir")
                } else if borra {
                    t!("Quitar y borrar")
                } else {
                    t!("Quitar de la lista")
                }))
                .skin(peligro(&l.k))
                .on_press(|s: &mut State| {
                    if let Some(Dialogo::Quitar { id, .. }) = s.dialogo.take() {
                        let ids = crate::comprimidos::con_ella(s, &id);
                        runtime::quitar_varias(s, ids, false);
                    }
                })
                .build(&l.k)
                .key("quitar-ya"),
            ),
    )
}

/// El minuto que se da para parar que el Mac se duerma o se apague.
fn por_apagar(s: &State, l: &Lienzo) -> Partes {
    let quedan = crate::al_acabar::quedan(s, std::time::Instant::now()).unwrap_or(0);
    let apaga = s.bandeja.al_acabar == AlAcabar::Apagar;
    (
        if apaga {
            t!("El Mac se va a apagar")
        } else {
            t!("El Mac se va a dormir")
        },
        t!("Ya ha acabado todo lo que se descargaba, como pediste."),
        text(match quedan {
            1 => t!("En 1 segundo").to_owned(),
            n => tf!("En {n} segundos"),
        })
        .key("cuenta-atras")
        .role("timer")
        .font(TextStyle::new(l.k.text_size(28.0), 350.0))
        .font_features([(*b"tnum", 1)])
        .color(l.tk.tinta[0]),
        row().w_full().justify_end().child(
            Button::new(crate::idioma::dicho(if apaga {
                t!("No apagar")
            } else {
                t!("No dormir")
            }))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| crate::al_acabar::elegir(s, AlAcabar::Nada))
            .build(&l.k)
            .key("no-apagar"),
        ),
    )
}

/// Lo mismo para varias. Dice lo que no va a pasar igual con todas.
fn quitar_varias(
    l: &Lienzo,
    cuantas: usize,
    bytes: u64,
    propias: usize,
    (se_borran, la_que_se_borra): (usize, Option<&str>),
    sin_copia: Option<&str>,
) -> Partes {
    let mut notas = Vec::new();
    // Las que tienen archivo que dejar o que tirar.
    let demas = cuantas.saturating_sub(propias + se_borran);
    if propias > 0 {
        notas.push(match propias {
            1 => t!("Una es tuya: deja de compartirse y se queda donde la tienes.").to_owned(),
            n => tf!("{n} son tuyas: dejan de compartirse y se quedan donde las tienes."),
        });
    }
    // Es lo único que no vuelve: va antes que nada, con su nombre.
    let se_pierde = (se_borran > 0).then(|| {
        let dicho = match la_que_se_borra {
            Some(una) => formato::mayuscula(&tf!(
                "{una} está a medias en eD2k: se borra y no se puede recuperar."
            )),
            None => tf!(
                "{} están a medias en eD2k: se borran y no se pueden recuperar.",
                formato::cantidad(se_borran as u64)
            ),
        };
        estado(l, &icons::ALERTA, dicho, l.tk.warn)
            .items_start()
            .key("se-pierde")
    });
    let sin_copia = sin_copia.map(|de| {
        text(tf!(
            "Si las mandas a la Papelera, no quedará ninguna copia de {de}."
        ))
        .key("sin-copia")
        .font(l.k.ty.text_small_medium)
        .color(l.tk.warn)
        .wrap()
    });
    let quitar = |a_la_papelera: bool| {
        move |s: &mut State| {
            if let Some(Dialogo::QuitarVarias { ids, .. }) = s.dialogo.take() {
                crate::elegidas::soltar(s);
                runtime::quitar_varias(s, ids, a_la_papelera);
            }
        }
    };
    let de_la_lista = Button::new(if demas == 0 && se_borran > 0 {
        t!("Quitar y borrar")
    } else {
        t!("Quitar de la lista")
    });
    let de_la_lista = if demas > 0 {
        de_la_lista
    } else {
        de_la_lista.variant(ButtonVariant::Danger)
    }
    .on_press(quitar(false))
    .build(&l.k)
    .key("quitar-ya");
    // Sin ninguna que tenga algo que tirar, solo queda quitarlas de la lista.
    let (otros, principal) = if demas > 0 {
        let tirar = Button::new(if se_borran > 0 {
            t!("Las demás, a la Papelera")
        } else {
            t!("Mover a la Papelera")
        })
        .skin(peligro(&l.k))
        .on_press(quitar(true))
        .build(&l.k)
        .key("a-la-papelera");
        (vec![cancelar(l), de_la_lista], tirar)
    } else {
        (vec![cancelar(l)], de_la_lista)
    };
    (
        t!("¿Quitar las elegidas?"),
        match (demas, se_borran) {
            (_, 0) => t!("Puedes dejar los archivos donde están o mandarlos a la Papelera."),
            (0, _) => t!("Salen de la lista. No se puede deshacer."),
            _ => t!(
                "Las demás pueden ir a la Papelera, o salir de la lista y dejar sus archivos donde están."
            ),
        },
        col()
            .w_full()
            .gap(8.0)
            .children(se_pierde)
            .child(
                text(tf!(
                    "{} descargas · {}",
                    formato::cantidad(cuantas as u64),
                    formato::tamano(bytes)
                ))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
            )
            .children(notas.into_iter().map(|n| dato(l, n).max_lines(0)))
            .children(sin_copia),
        pie_de_varios(l, otros, principal),
    )
}

fn quitar_archivo(l: &Lienzo, nombre: &str, libera: u64, queda: u64) -> Partes {
    let recupera = if libera > 0 {
        tf!(
            "Al vaciar la Papelera se liberan {}.",
            formato::tamano(libera)
        )
    } else {
        t!("No libera espacio: es tan pequeño que comparte una parte del torrent con otros archivos.")
            .to_owned()
    };
    let oculto = (queda > 0).then(|| {
        text(tf!(
            "Quedan ocultos {}, porque los necesitan los archivos de al lado para compartirse.",
            formato::tamano(queda)
        ))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[2])
        .wrap()
    });
    (
        t!("¿Mandar este archivo a la Papelera?"),
        t!(
            "Los demás siguen igual y se siguen compartiendo. Si vuelves a marcarlo, se descarga otra vez."
        ),
        col()
            .w_full()
            .gap(8.0)
            .child(
                text(nombre.to_owned())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(3),
            )
            .child(text(recupera).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap())
            .children(oculto),
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new(t!("Cancelar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cancelar"),
            )
            .child(
                Button::new(t!("Mover a la Papelera"))
                    .skin(peligro(&l.k))
                    .on_press(crate::torrents::quitar_archivo)
                    .build(&l.k)
                    .key("archivo-a-la-papelera"),
            ),
    )
}

fn rastreadores(l: &Lienzo, texto: &TextEdit, fallo: Option<&str>) -> Partes {
    let mut cuerpo = col().w_full().gap(10.0).child(hueco(
        l,
        TextArea::new(texto)
            .plain()
            .label(t!("Rastreadores"))
            .placeholder(super::piezas::ayuda("udp://…"))
            .auto_grow(3, 7)
            .wrap_anywhere()
            .width(None)
            // Uno por línea: Intro salta de línea y ⌘Intro añade.
            .return_inserts_newline(true)
            .on_submit(|s: &mut State, _: &mut Tx| crate::torrents::anadir_rastreadores(s))
            .on_edit(|s: &mut State| match &mut s.dialogo {
                Some(Dialogo::Rastreadores { texto, .. }) => texto,
                _ => &mut s.consulta,
            })
            .build(&l.k)
            .key("rastreadores"),
    ));
    if let Some(fallo) = fallo {
        cuerpo = cuerpo.child(estado(l, &icons::ALERTA, fallo, l.tk.warn));
    }
    (
        t!("Añadir rastreadores"),
        t!("Uno por línea. Sirven para encontrar a más gente que lo comparte."),
        cuerpo,
        botones(
            l,
            principal_boton(l, t!("Añadir"), !texto.text.trim().is_empty())
                .on_press(crate::torrents::anadir_rastreadores)
                .build(&l.k)
                .key("anadir-rastreadores-ya"),
        ),
    )
}

/// Con qué rastreador se junta la gente de uno privado.
fn rastreador_privado_en(l: &Lienzo) -> impl Fn(&TextEdit) -> El + '_ {
    move |texto| {
        col()
            .w_full()
            .gap(8.0)
            .child(hueco(
                l,
                TextInput::new(texto)
                    .plain()
                    .label(t!("Tu rastreador privado"))
                    .placeholder(super::piezas::ayuda("https://…/announce"))
                    .width(None)
                    .on_submit(|s: &mut State, _: &mut Tx| runtime::compartir(s))
                    .on_edit(|s: &mut State| match &mut s.dialogo {
                        Some(Dialogo::Compartir(Reparto::Elegido {
                            privado: Some(texto),
                            ..
                        })) => texto,
                        _ => &mut s.consulta,
                    })
                    .build(&l.k)
                    .key("rastreador-privado"),
            ))
            .child(
                text(
                    t!("Se encuentra solo por ese rastreador, y tendrás que mandar su .torrent. Si no usas ninguno, \
                     deja esto sin marcar."),
                )
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap()
                .w_full(),
            )
    }
}

/// Los tamaños de pieza que se ofrecen, además del que sale solo, y cómo los llaman los programas de torrents.
const PIEZAS: [(u32, &str); 3] = [(1 << 20, "1 MB"), (4 << 20, "4 MB"), (16 << 20, "16 MB")];

/// Lo que casi nadie toca, plegado: con qué reglas se hace, en qué piezas y de qué web se puede bajar también.
fn como_se_hace(l: &Lienzo, como: &ComoSeHace) -> El {
    fn suyo(s: &mut State) -> Option<&mut ComoSeHace> {
        match &mut s.dialogo {
            Some(Dialogo::Compartir(Reparto::Elegido { como, .. })) => Some(como),
            _ => None,
        }
    }
    const FORMATOS: [Formato; 3] = [Formato::V1, Formato::Ambos, Formato::V2];
    let abierto = como.desplegado;
    let titulo = row()
        .key("como-se-hace-el-torrent")
        .role("button")
        .label(t!("Cómo se hace el torrent"))
        .expanded(abierto)
        .w_full()
        .mx(-8.0)
        .px(8.0)
        .min_h(DIANA)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[0])
        .press_fill(l.tk.fill[2])
        .on_press(|s: &mut State| {
            if let Some(c) = suyo(s) {
                c.desplegado = !c.desplegado;
            }
        })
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
            text(t!("Cómo se hace el torrent"))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1]),
        );
    let caja = col().w_full().gap(12.0).child(titulo);
    if !abierto {
        return caja;
    }
    let con_su_nombre =
        |titulo, mando: El| col().w_full().gap(6.0).child(dato(l, titulo)).child(mando);
    let quien = match como.formato {
        Formato::V1 => t!("Lo abre cualquier programa de torrents."),
        Formato::Ambos => {
            t!("Lo abre cualquiera, y los que saben de v2 comprueban cada archivo por separado.")
        }
        Formato::V2 => {
            t!("Solo lo abren los programas que saben de v2, como Undaload o qBittorrent.")
        }
    };
    let mut medidas = vec![t!("Automático")];
    medidas.extend(PIEZAS.map(|(_, dicho)| dicho));
    let medida = match como.pieza {
        None => Some(0),
        Some(p) => PIEZAS.iter().position(|x| x.0 == p).map(|i| i + 1),
    };
    let webs = TextInput::new(&como.webs)
        .plain()
        .label(t!("Webs donde también está"))
        .placeholder(super::piezas::ayuda("https://…"))
        .width(None)
        .on_submit(|s: &mut State, _: &mut Tx| runtime::compartir(s))
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Compartir(Reparto::Elegido { como, .. })) => &mut como.webs,
            _ => &mut s.consulta,
        })
        .build(&l.k)
        .key("webs-del-torrent");
    let de_las_webs = if leer_webs(&como.webs.text).is_none() {
        dato(
            l,
            t!("Esa dirección no vale: empieza por https:// y no puede llevar una clave, que la leería cualquiera."),
        )
        .color(l.tk.warn)
    } else {
        dato(
            l,
            t!(
                "De ahí se descarga aunque tu Mac esté apagado. De una carpeta, la dirección donde está ella."
            ),
        )
    };
    caja.child(
        con_su_nombre(
            t!("Versión del torrent"),
            tira::elegir(
                l,
                t!("Versión del torrent"),
                &["v1", t!("v1 y v2"), "v2"],
                None,
                FORMATOS.iter().position(|f| *f == como.formato),
                Cabida::Hasta(por_dentro(l)),
                |s, i, _| {
                    if let Some(c) = suyo(s) {
                        c.formato = FORMATOS[i];
                    }
                },
            ),
        )
        .child(dato(l, quien).max_lines(0)),
    )
    .child(con_su_nombre(
        t!("Tamaño de cada pieza"),
        tira::elegir(
            l,
            t!("Tamaño de cada pieza"),
            &medidas,
            None,
            medida,
            Cabida::Hasta(por_dentro(l)),
            |s, i, _| {
                if let Some(c) = suyo(s) {
                    c.pieza = i.checked_sub(1).map(|i| PIEZAS[i].0);
                }
            },
        ),
    ))
    .child(campo_con_titulo(l, t!("Webs donde también está"), webs).child(de_las_webs.max_lines(0)))
}

/// Uno privado se da con su `.torrent`: con un enlace se buscaría por fuera de su rastreador.
fn ya_es_privado(l: &Lienzo, nombre: El, id: &str) -> Partes {
    let id = id.to_owned();
    (
        t!("Ya se está compartiendo"),
        t!(
            "Es privado: manda su .torrent a quien quieras. Tu Mac tiene que seguir encendido y con Undaload \
         abierta."
        ),
        nombre,
        botones(
            l,
            Button::new(t!("Guardar .torrent"))
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::a_fondo::guardar_torrent(s, &id, tx);
                    s.dialogo = None;
                })
                .build(&l.k)
                .key("guardar-privado"),
        ),
    )
}

/// Lo que trae un canal: cada cosa con su botón, y dónde se guarda.
fn lo_del_canal(s: &State, l: &Lienzo, id: &str, paso: &crate::canales::dentro::Paso) -> Partes {
    use crate::canales::dentro::{self, Paso};
    let carpeta = dentro::carpeta_de(s, id);
    let elegir = id.to_owned();
    let a_donde = dato(
        l,
        match &carpeta {
            Some(c) => tf!("Se guarda en {}", formato::ruta_visible(c)),
            None => t!("Se guarda donde lo demás").to_owned(),
        },
    )
    .elide_middle();
    let cambiar = row()
        .gap(8.0)
        .children(carpeta.is_some().then(|| {
            let quitar = id.to_owned();
            Button::new(t!("Donde lo demás"))
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State| dentro::poner_carpeta(s, &quitar, None))
                .build(&l.k)
                .key("carpeta-de-siempre")
        }))
        .child(
            Button::new(t!("Elegir carpeta"))
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |_: &mut State, tx: &mut Tx| {
                    dentro::elegir_carpeta(tx, elegir.clone());
                })
                .build(&l.k)
                .key("carpeta-del-canal"),
        );
    // En estrecho, al lado de los botones no quedaría sitio para leer cuál es.
    let renglon = |dicho: El, botones: El| {
        if l.compacto {
            col()
                .w_full()
                .gap(8.0)
                .child(dicho.w_full())
                .child(row().w_full().justify_end().child(botones))
        } else {
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(dicho.grow(1.0).min_w(0.0))
                .child(botones)
        }
    };
    let donde = renglon(a_donde, cambiar);
    let suyo = s.preferencias.canales.iter().find(|c| c.id == id);
    let que_hace = suyo.map(|c| {
        let (pausar, cambiar, en_pausa) = (id.to_owned(), id.to_owned(), c.en_pausa);
        let botones = row()
            .gap(8.0)
            .child(
                Button::new(if en_pausa {
                    t!("Seguir"; "lo que está parado")
                } else {
                    t!("Pausar")
                })
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State| runtime::pausar_canal(s, &pausar, !en_pausa))
                .build(&l.k)
                .key("pausar-canal"),
            )
            .child(
                Button::new(t!("Cambiar…"))
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(move |s: &mut State| runtime::cambiar_canal(s, &cambiar))
                    .build(&l.k)
                    .key("cambiar-canal"),
            );
        renglon(dato(l, super::fuentes::que_hace(c)), botones)
    });
    let dentro = match paso {
        Paso::Leyendo => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Leyendo el canal"))),
        Paso::Fallo(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
        Paso::Leido(trae) if trae.is_empty() => dato(l, t!("Ahora mismo no trae nada")),
        Paso::Leido(trae) => {
            let mut lista = col().w_full();
            for (i, r) in trae.iter().enumerate() {
                if i > 0 {
                    lista = lista.child(super::piezas::linea(l));
                }
                let titulo = r.hit.title.clone();
                let medida = r.hit.size.map(formato::tamano);
                lista = lista.child(
                    row()
                        .key(format!("del-canal-{i}"))
                        .role("listitem")
                        .w_full()
                        .py(8.0)
                        .gap(10.0)
                        .items_center()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(titulo.clone())
                                        .font(l.k.ty.text_small)
                                        .color(l.tk.tinta[0])
                                        .wrap_anywhere()
                                        .max_lines(2),
                                )
                                .children(medida.map(|m| dato(l, m))),
                        )
                        .children(r.descargable().then(|| {
                            Button::new(t!("Descargar"))
                                .control_size(rune_kit::ControlSize::Small)
                                .on_press(move |s: &mut State| dentro::bajar(s, i))
                                .build(&l.k)
                                .label(crate::idioma::dicho(tf!("Descargar {titulo}")))
                                .key(format!("bajar-del-canal-{i}"))
                        })),
                );
            }
            con_tope(l, lista, 360.0)
                .role("list")
                .label(t!("Lo que trae"))
        }
    };
    (
        t!("Lo que trae el canal"),
        "",
        col()
            .w_full()
            .gap(12.0)
            .children(suyo.map(|c| {
                text(c.nombre.clone())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .wrap()
            }))
            .child(dentro)
            .children(que_hace)
            .child(donde),
        el(),
    )
}

fn comentario(l: &Lienzo, texto: &TextEdit) -> Partes {
    let letras = texto.text.chars().count();
    let caben = undaload_engines::manager::LETRAS_DE_NOTA;
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(t!("Comentario"; "de quien comparte"))
                .placeholder(super::piezas::ayuda(t!("Buena imagen, en castellano")))
                .width(None)
                .on_submit(|s: &mut State, _: &mut Tx| crate::a_fondo::comentar(s))
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Comentario { texto, .. }) => texto,
                    _ => &mut s.consulta,
                })
                .build(&l.k)
                .key("comentario"),
        ))
        .child(
            dato(l, tf!("{letras} de {caben} letras")).color(if letras > caben {
                l.tk.warn
            } else {
                l.tk.tinta[2]
            }),
        );
    (
        t!("Tu comentario"),
        t!("Lo verá quien busque este archivo en eD2k. Vacío, se retira."),
        cuerpo,
        botones(
            l,
            principal_boton(l, t!("Publicar"), letras <= caben)
                .on_press(crate::a_fondo::comentar)
                .build(&l.k)
                .key("publicar-comentario"),
        ),
    )
}

/// Varios archivos del Finder, a una carpeta antes de compartirlos.
fn juntar(
    l: &Lienzo,
    archivos: &[std::path::PathBuf],
    nombre: &TextEdit,
    haciendo: bool,
    fallo: Option<&str>,
) -> Partes {
    /// Los que se nombran; de los demás se dice cuántos son.
    const SE_NOMBRAN: usize = 5;
    let mas = archivos.len().saturating_sub(SE_NOMBRAN);
    let suyos = archivos
        .iter()
        .take(SE_NOMBRAN)
        .map(|a| dato(l, a.file_name().unwrap_or_default().to_string_lossy()).elide_middle());
    let cuerpo =
        col()
            .w_full()
            .gap(10.0)
            .child(hueco(
                l,
                TextInput::new(nombre)
                    .plain()
                    .label(t!("Nombre de la carpeta"))
                    .width(None)
                    .on_submit(|s: &mut State, _: &mut Tx| crate::servicios::juntar(s))
                    .on_edit(|s: &mut State| match &mut s.dialogo {
                        Some(Dialogo::Juntar { nombre, .. }) => nombre,
                        _ => &mut s.consulta,
                    })
                    .build(&l.k)
                    .key("nombre-de-la-carpeta"),
            ))
            .child(col().w_full().gap(3.0).children(suyos).children(
                (mas > 0).then(|| dato(l, tf!("Y {} más", formato::cantidad(mas as u64)))),
            ))
            .children(fallo.map(|f| estado(l, &icons::ALERTA, f.to_owned(), l.tk.bad)))
            .children(haciendo.then(|| {
                row()
                    .gap(10.0)
                    .items_center()
                    .child(olita(l))
                    .child(dato(l, t!("Haciendo la carpeta")))
            }));
    (
        t!("Para compartirlos, van a una carpeta"),
        t!("Se hace a su lado, con copias que no ocupan más. Los tuyos siguen donde están."),
        cuerpo,
        botones(
            l,
            principal_boton(l, t!("Seguir"), !haciendo && !nombre.text.trim().is_empty())
                .on_press(crate::servicios::juntar)
                .build(&l.k)
                .key("juntar"),
        ),
    )
}

fn velocidad(l: &Lienzo, cual: &crate::velocidad::Cual, texto: &TextEdit) -> Partes {
    let leida = crate::velocidad::leer(&texto.text, cual);
    let queda = match leida {
        Some(0) => dato(l, t!("Sin límite")),
        Some(kib) => dato(
            l,
            tf!("Como mucho, {}", super::ajustes::nombre_velocidad(kib)),
        ),
        None => dato(l, t!("Escribe una velocidad, como 3 MB/s u 800 KB/s")).color(l.tk.warn),
    };
    let cuerpo = col()
        .w_full()
        .gap(10.0)
        .child(hueco(
            l,
            TextInput::new(texto)
                .plain()
                .label(cual.nombre())
                .placeholder(super::piezas::ayuda("3 MB/s"))
                .width(None)
                .on_submit(|s: &mut State, _: &mut Tx| crate::velocidad::aceptar(s))
                .on_edit(|s: &mut State| match &mut s.dialogo {
                    Some(Dialogo::Velocidad { texto, .. }) => texto,
                    _ => &mut s.consulta,
                })
                .build(&l.k)
                .key("velocidad-a-mano"),
        ))
        .child(queda.wrap().role("status"));
    (
        cual.nombre(),
        if cual.admite_sin_limite() {
            t!("En MB/s, si no dices otra cosa. Vacío, sin límite.")
        } else {
            t!("En MB/s, si no dices otra cosa.")
        },
        cuerpo,
        botones(
            l,
            principal_boton(l, t!("Poner"; "un límite"), leida.is_some())
                .on_press(crate::velocidad::aceptar)
                .build(&l.k)
                .key("poner-velocidad"),
        ),
    )
}

fn otro_enlace(l: &Lienzo, cual: El, texto: &TextEdit, paso: &Paso, quieto: bool) -> Partes {
    let mirando = matches!(paso, Paso::Comprobando(_));
    let campo = TextInput::new(texto)
        .plain()
        .label(t!("Enlace nuevo"))
        .placeholder(super::piezas::ayuda("https://…"))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::OtroEnlace { texto, .. }) => texto,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| relevo::comprobar(s))
        .build(&l.k)
        .key("otro-enlace");
    let dice = match paso {
        Paso::Escribir => dato(
            l,
            t!("Antes de seguir se comprueba que sea el mismo archivo. Lo ya descargado no se pierde."),
        )
        .max_lines(0),
        Paso::Comprobando(_) => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Comparándolo con lo ya descargado"))),
        Paso::Fallo(motivo) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
        Paso::Distinto { motivo, .. } => col()
            .w_full()
            .gap(6.0)
            .child(estado(
                l,
                &icons::ALERTA,
                tf!("No se puede seguir con ese enlace. {motivo}."),
                l.tk.warn,
            ))
            .child(
                dato(
                    l,
                    t!("Puedes descargarlo entero en otro archivo; lo que ya tenías se queda como está."),
                )
                .max_lines(0),
            ),
    };
    // Con otra dirección escrita, lo que se dijo de la anterior ya no vale.
    let primero = if matches!(paso, Paso::Distinto { url, .. } if relevo::direccion(&texto.text).as_ref() == Some(url))
    {
        principal_boton(l, t!("Empezar de cero en otro archivo"), true)
            .on_press(relevo::de_cero)
            .build(&l.k)
            .key("de-cero")
    } else {
        principal_boton(
            l,
            t!("Continuar"; "al paso siguiente"),
            !mirando && !texto.text.trim().is_empty(),
        )
        .on_press(relevo::comprobar)
        .build(&l.k)
        .key("cambiar-enlace")
    };
    (
        t!("Pegar otro enlace"),
        t!("Tiene que llevar al mismo archivo, aunque sea de otra web."),
        col()
            .w_full()
            .gap(12.0)
            .child(cual)
            .child(hueco(l, campo))
            .child(por_turnos(
                col()
                    .key(format!("{:?}", std::mem::discriminant(paso)))
                    .w_full()
                    .child(dice),
                Turno::Releva,
                quieto,
            )),
        botones(l, primero),
    )
}

/// El botón que hace lo que anuncia el diálogo.
pub(super) fn principal_boton(l: &Lienzo, nombre: &str, activo: bool) -> Button {
    Button::new(crate::idioma::dicho(nombre.to_owned()))
        .skin(principal(&l.k, &l.tk))
        .disabled(!activo)
}

/// Los que no se pueden traer que se nombran; el resto se cuentan.
const MUESTRA_DESCARTADOS: usize = 4;

fn torrents_de(n: usize) -> String {
    if n == 1 {
        t!("1 torrent").to_owned()
    } else {
        tf!("{} torrents", formato::cantidad(n as u64))
    }
}

/// La obra y, debajo, cómo se llama de verdad: puede haber otra copia con el mismo título.
fn con_su_nombre(s: &State, l: &Lienzo, id: &str, nombre: &str) -> El {
    let titulo = s.titulo_de(id, nombre);
    let original = al_derecho(nombre);
    let distinto = titulo != original && titulo != formato::titulo(nombre);
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(titulo)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .max_lines(3),
        )
        .children(distinto.then(|| dato(l, original.to_string()).wrap_anywhere().max_lines(3)))
}

/// Nombre y motivo de lo que se quedó fuera.
fn fuera(l: &Lienzo, descartados: &[Descartado]) -> Vec<El> {
    let mut filas: Vec<El> = descartados
        .iter()
        .take(MUESTRA_DESCARTADOS)
        .map(|d| {
            dato(
                l,
                // Aparte: con dos puntos dentro, el motivo no se reconoce una vez pegado al nombre.
                format!(
                    "{}: {}",
                    crate::obra::titulo(&d.nombre),
                    undaload_idioma::frase(&d.motivo)
                ),
            )
            .wrap()
            .max_lines(3)
        })
        .collect();
    if descartados.len() > MUESTRA_DESCARTADOS {
        filas.push(dato(
            l,
            tf!("y {} más", descartados.len() - MUESTRA_DESCARTADOS),
        ));
    }
    filas
}

/// Una frase que puede ocupar varios renglones.
fn dicho(l: &Lienzo, texto: impl Into<String>) -> El {
    dato(l, texto.into()).max_lines(0)
}

fn titular(l: &Lienzo, texto: String) -> El {
    text(texto)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap()
}

fn traer(s: &State, l: &Lienzo, paso: &Traida) -> Partes {
    let titulo = t!("Traer de otro programa");
    let espera = |texto: String| {
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, texto).max_lines(0))
    };
    let cerrar = || cerrar_y_ya(l);
    let explicacion = t!(
        "Undaload usa los datos donde están y los comprueba antes de compartir. No \
                       toca la configuración del otro programa."
    );
    let se_copia = t!(
        "En el otro programa no se toca nada. Los torrents siguen donde están; lo de eD2k se copia."
    );
    match paso {
        Traida::Mirando => (
            titulo,
            explicacion,
            espera(t!("Viendo qué hay en los otros programas").to_owned()),
            cerrar(),
        ),
        Traida::Hallado(hay) => {
            let (cuerpo, pie) = hallado(l, hay);
            let explicacion = if hay.emule.is_some() {
                se_copia
            } else if hay.torrents.is_empty() && !hay.tuyo.lotes.is_empty() {
                t!(
                    "En las otras apps no se toca nada, y lo que traigas se puede quitar cuando quieras."
                )
            } else {
                explicacion
            };
            (titulo, explicacion, cuerpo, pie.unwrap_or_else(cerrar))
        }
        Traida::Trayendo(va) => (
            titulo,
            if va.is_some() { se_copia } else { explicacion },
            match va {
                Some(va) => {
                    let dicho = tf!("Copiando y comprobando, {va} %. Puedes cerrar: sigue solo");
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(dato(l, dicho).max_lines(0).font_features([(*b"tnum", 1)]))
                        .child(avance_largo(
                            s,
                            l,
                            *va as f32 / 100.0,
                            t!("Copiando y comprobando"),
                        ))
                }
                None => espera(t!("Añadiéndolo. Puedes cerrar: sigue solo").to_owned()),
            },
            cerrar(),
        ),
        Traida::Hecho(hecho) => (
            titulo,
            if !hecho.torrents.is_empty() {
                t!("Se están comprobando; los verás en Descargas.")
            } else if hecho.emule.is_some() {
                t!("Lo verás en Descargas.")
            } else {
                t!("Ya está cada cosa en su sitio.")
            },
            traido(l, hecho),
            if hecho.tuyo.is_empty() {
                cerrar()
            } else {
                let listo = Button::new(t!("Cerrar"))
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cancelar");
                pie(l, vec![quitar_lo_traido(l)], listo)
            },
        ),
        Traida::Fallo(motivo) => (
            titulo,
            se_copia,
            estado(l, &icons::ALERTA, motivo.clone(), l.tk.bad),
            con_salida(
                l,
                t!("Cerrar"),
                Button::new(t!("Volver a intentarlo"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(crate::torrents::abrir_traer)
                    .build(&l.k)
                    .key("traer-otra-vez"),
            ),
        ),
    }
}

/// Lo que hay en cada programa, y el botón de traerlo si hay algo.
fn hallado(l: &Lienzo, hay: &EnOtros) -> (El, Option<El>) {
    use crate::{de_otras, torrents};
    let tuyo = &hay.tuyo;
    let con_algo = tuyo.lotes.iter().filter(|x| !x.vacio()).count();
    let de_emule_hay = hay
        .emule
        .as_deref()
        .is_some_and(|p| !p.abierto && p.trae_algo());
    let con_torrents = |e: &&Examen| !e.candidatos.is_empty();
    let programas = usize::from(de_emule_hay) + hay.torrents.iter().filter(con_torrents).count();
    // Con uno solo no hay nada que elegir: se trae o no se trae.
    let varios = con_algo + programas > 1;
    let mut lista = con_tope(l, col().key("hallado").w_full(), 320.0)
        .gap(16.0)
        .children(tuyo.antes.as_ref().map(|a| traido_antes(l, a)))
        .children(
            tuyo.lotes
                .iter()
                .enumerate()
                .map(|(i, x)| de_una_app(l, i, x, varios)),
        )
        .children(tuyo.fallos.iter().map(|(app, motivo)| {
            let dicho = format!("{}: {}", app.nombre(), undaload_idioma::frase(motivo));
            estado(l, &icons::ALERTA, dicho, l.tk.warn).items_start()
        }))
        .children(
            hay.emule
                .as_deref()
                .map(|p| de_emule(l, p, varios.then(|| !hay.fuera.contains(p.cual.nombre())))),
        )
        .children(hay.torrents.iter().map(|e| {
            let elegido = !hay.fuera.contains(e.programa.nombre());
            de_torrents(l, e, varios.then_some(elegido))
        }));
    if hay.emule.is_none()
        && hay.torrents.is_empty()
        && tuyo.lotes.is_empty()
        && tuyo.fallos.is_empty()
    {
        lista = lista.child(estado(
            l,
            &icons::ALERTA,
            t!("En este Mac no hay nada de otras apps que se pueda traer"),
            l.tk.tinta[1],
        ));
    }
    let n = torrents::cuantos(&torrents::elegidos(hay));
    let suyo = torrents::emule_a_punto(hay);
    let otro = |nombre: &'static str| {
        Button::new(crate::idioma::dicho(nombre))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(lista)
        .children(
            hay.fallo
                .as_ref()
                .map(|m| estado(l, &icons::ALERTA, al_principio(m), l.tk.warn).items_start()),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(4.0)
                        // Su texto empieza donde los demás.
                        .ml(-12.0)
                        .child(
                            otro(t!("Elegir un archivo o una carpeta…"))
                                .on_press(de_otras::elegir)
                                .build(&l.k)
                                .key("elegir-de-otro"),
                        )
                        .children((!tuyo.apple).then(|| {
                            otro(t!("Mirar en Libros y Podcasts de Apple"))
                                .on_press(de_otras::mirar_en_apple)
                                .build(&l.k)
                                .key("mirar-en-apple")
                        })),
                )
                .child(dicho(
                    l,
                    t!(
                        "Vale lo que exportan Apple Music (Archivo > Biblioteca > Exportar biblioteca…), Trakt, Simkl, \
                         Letterboxd e IMDb, una lista de pódcast, el «My Clippings.txt» de un Kindle, y la carpeta \
                         de eMule o la de un lector con KOReader."
                    ),
                )),
        )
        // Fuera de lo que se desplaza: es lo que se acepta al pulsar.
        .children((n > 0 || suyo.is_some()).then(|| {
            dicho(
                l,
                t!(
                    "Lo que traigas se analiza como cualquier descarga: queda marcado como venido de Internet, \
                 sin permiso para ejecutarse, y lo peligroso se aparta."
                ),
            )
        }));
    if con_algo + programas == 0 {
        return (cuerpo, None);
    }
    let mios: Vec<&de_otras::Lote> = tuyo
        .lotes
        .iter()
        .filter(|x| x.elegido && !x.vacio())
        .collect();
    let nombre = match (n, suyo, mios.as_slice()) {
        (0, Some(p), []) => tf!("Traer lo de {}", p.cual.nombre()),
        (0, None, [uno]) => tf!("Traer lo de {}", uno.app.nombre()),
        (n, None, []) if n > 0 => tf!("Traer {}", torrents_de(n)),
        _ if mios.len() == con_algo && hay.fuera.is_empty() => t!("Traer todo").to_owned(),
        _ => t!("Traer lo elegido").to_owned(),
    };
    let algo = n > 0 || suyo.is_some() || !mios.is_empty();
    let traer = principal_boton(l, &nombre, algo)
        .on_press(crate::torrents::traer)
        .build(&l.k)
        .key("traer");
    (cuerpo, Some(botones(l, traer)))
}

/// Cómo empieza lo de cada programa: con su nombre o, si hay varios, con una casilla para dejarlo fuera.
fn encabezado(
    l: &Lienzo,
    texto: String,
    elegido: Option<bool>,
    clave: String,
    al_pulsar: impl Fn(&mut State) + 'static,
) -> El {
    match elegido {
        Some(si) => casilla(si, texto)
            .on_toggle(al_pulsar)
            .build(&l.k)
            .key(clave),
        None => titular(l, texto),
    }
}

/// Lo que se traería de una app: qué es, cuánto y de qué.
fn de_una_app(l: &Lienzo, i: usize, x: &crate::de_otras::Lote, varios: bool) -> El {
    let elegido = (varios && !x.vacio()).then_some(x.elegido);
    col()
        .w_full()
        .gap(6.0)
        .child(encabezado(
            l,
            x.app.nombre().to_owned(),
            elegido,
            format!("app-{i}"),
            move |s: &mut State| crate::de_otras::alternar(s, i),
        ))
        .children(x.renglones().into_iter().map(|r| renglon_de_app(l, r)))
        .children(x.se_queda().map(|frase| dicho(l, frase)))
}

fn renglon_de_app(l: &Lienzo, r: crate::de_otras::Renglon) -> El {
    col()
        .w_full()
        .gap(1.0)
        .child(text(r.dicho).font(l.k.ty.ui).color(l.tk.tinta[0]).wrap())
        .children((!r.cuales.is_empty()).then(|| dato(l, r.cuales).wrap().max_lines(2)))
}

/// Lo que se trajo otro día, por si no se quiere.
fn traido_antes(l: &Lienzo, (apps, cuando): &(Vec<String>, i64)) -> El {
    let frase = tf!(
        "El {} trajiste lo de {}.",
        formato::fecha(*cuando),
        apps.join(", ")
    );
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(dicho(l, frase).grow(1.0).min_w(0.0).flex_basis(200.0))
        .child(quitar_lo_traido(l))
}

fn quitar_lo_traido(l: &Lienzo) -> El {
    Button::new(t!("Quitar lo traído"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(crate::de_otras::quitar)
        .build(&l.k)
        .key("quitar-lo-traido")
}

fn de_torrents(l: &Lienzo, e: &Examen, elegido: Option<bool>) -> El {
    let nombre = e.programa.nombre();
    let mut bloque = col().w_full().gap(4.0).child(encabezado(
        l,
        tf!(
            "{nombre}: {} con sus datos",
            torrents_de(e.candidatos.len())
        ),
        elegido.filter(|_| !e.candidatos.is_empty()),
        format!("de-{nombre}"),
        move |s: &mut State| crate::de_otras::alternar_programa(s, nombre),
    ));
    let a_medias = e.candidatos.iter().filter(|c| !c.completo).count();
    if a_medias > 0 {
        let entran = if a_medias == 1 {
            t!("1 descarga a medias: entra en pausa y se completa en su carpeta.").to_owned()
        } else {
            tf!("{a_medias} a medias: entran en pausa y se completan en su carpeta")
        };
        bloque = bloque.child(dicho(l, entran));
    }
    if e.abierto {
        bloque = bloque.child(estado(
            l,
            &icons::ALERTA,
            tf!(
                "{} está abierto: todo entra en pausa. Ciérralo y vuelve a intentarlo",
                e.programa.nombre()
            ),
            l.tk.warn,
        ));
    }
    if !e.descartados.is_empty() {
        bloque = bloque
            .child(grupo(l, t!("No se pueden traer")).pt(6.0))
            .children(fuera(l, &e.descartados));
    }
    bloque
}

/// Lo que se va a traer de un aMule: también lo que pasa a publicarse desde aquí y con qué identidad.
fn de_emule(l: &Lienzo, p: &Perfil, elegido: Option<bool>) -> El {
    let suyo = p.cual.nombre();
    let mut bloque = col().w_full().gap(4.0).child(encabezado(
        l,
        match p.descargas.len() {
            0 => tf!("{suyo}: nada a medias"),
            1 => tf!("{suyo}: 1 descarga a medias"),
            n => tf!("{suyo}: {} descargas a medias", formato::cantidad(n as u64)),
        },
        elegido.filter(|_| !p.abierto && p.trae_algo()),
        format!("de-{suyo}"),
        move |s: &mut State| crate::de_otras::alternar_programa(s, suyo),
    ));
    if p.abierto {
        bloque = bloque.child(
            row()
                .key("espera-a-que-cierre")
                .role("status")
                .w_full()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(
                    text(tf!("{suyo} está abierto. Ciérralo y esto sigue solo"))
                        .font(l.k.ty.ui)
                        .color(l.tk.warn)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    if !p.descargas.is_empty() {
        bloque = bloque.child(dicho(
            l,
            tf!(
                "Se copian {} y se comprueba cada trozo. Lo que esté mal se vuelve a descargar.",
                formato::tamano(p.en_disco())
            ),
        ));
    }
    bloque = bloque.child(dicho(
        l,
        if p.identidad {
            tf!(
                "Con tu identidad y {}: en las colas te atienden como hasta ahora. Desde \
                 entonces, abre solo uno de los dos: en la red eres la misma persona.",
                match p.personas {
                    0 => t!("tus créditos").to_owned(),
                    1 => t!("tus créditos con 1 persona").to_owned(),
                    n => tf!("tus créditos con {} personas", formato::cantidad(n as u64)),
                }
            )
        } else {
            t!("Sin tu identidad: su clave falta o está dañada. En la red entras como alguien nuevo.")
                .to_owned()
        },
    ));
    if !p.carpetas.is_empty() {
        // Todas y con su sitio: aceptar es publicarlas.
        let todas = p.carpetas.iter().map(|c| {
            dato(l, formato::ruta_visible(c))
                .wrap_anywhere()
                .color(l.tk.tinta[0])
        });
        bloque = bloque
            .child(grupo(l, t!("Cualquiera en eD2k podrá descargar lo que haya en")).pt(6.0))
            .children(todas);
    }
    if p.carpetas_que_faltan > 0 {
        bloque = bloque.child(dicho(
            l,
            match p.carpetas_que_faltan {
                1 => t!("Otra carpeta que compartía no está en este Mac.").to_owned(),
                n => tf!("Otras {n} carpetas que compartía no están en este Mac."),
            },
        ));
    }
    if !p.descartadas.is_empty() {
        bloque = bloque
            .child(grupo(l, t!("No se pueden traer")).pt(6.0))
            .children(fuera(l, &p.descartadas));
    }
    bloque
}

/// Cómo ha quedado cada programa.
fn traido(l: &Lienzo, hecho: &DeOtros) -> El {
    let mut cuerpo = col()
        .key("traido")
        .w_full()
        .max_h(360.0)
        .gap(8.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(FUNDIDO)
        .scroll_edge_fade(FUNDIDO);
    let ya = |frase: &mut String, cuantos: usize| match cuantos {
        0 => {}
        1 => frase.push_str(t!(", 1 ya estaba")),
        n => frase.push_str(&tf!(", {n} ya estaban")),
    };
    for (app, renglones) in &hecho.tuyo {
        let todo: Vec<&str> = renglones.iter().map(|r| r.dicho.as_str()).collect();
        let frase = format!("{}: {}", app.nombre(), todo.join(" · "));
        cuerpo = cuerpo.child(estado(l, &icons::HECHO, frase, l.tk.ok).items_start());
    }
    if let Some(motivo) = &hecho.tuyo_fallo {
        let frase = tf!("Lo de tus otras apps no se ha traído: {motivo}");
        cuerpo = cuerpo.child(estado(l, &icons::ALERTA, frase, l.tk.bad).items_start());
    }
    for (programa, h) in &hecho.torrents {
        let traidos = if h.anadidos == 1 {
            t!("traído")
        } else {
            t!("traídos")
        };
        let mut frase = format!(
            "{}: {} {traidos}",
            programa.nombre(),
            torrents_de(h.anadidos)
        );
        ya(&mut frase, h.ya_estaban);
        cuerpo = cuerpo
            .child(estado(l, &icons::HECHO, frase, l.tk.ok))
            .children(fuera(l, &h.fallidos));
    }
    if let Some(motivo) = &hecho.fallo {
        cuerpo = cuerpo.child(estado(l, &icons::ALERTA, al_principio(motivo), l.tk.bad));
    }
    let h = match &hecho.emule {
        None => return cuerpo,
        Some((_, Err(motivo))) => {
            return cuerpo
                .child(estado(l, &icons::ALERTA, al_principio(motivo), l.tk.bad).items_start());
        }
        Some((suyo, Ok(h))) => {
            let mut frase = match h.anadidas {
                0 => tf!("{suyo}: ninguna descarga nueva"),
                1 => tf!("{suyo}: 1 descarga traída"),
                n => tf!("{suyo}: {n} descargas traídas"),
            };
            ya(&mut frase, h.ya_estaban);
            cuerpo = cuerpo.child(estado(l, &icons::HECHO, frase, l.tk.ok));
            h
        }
    };
    let mut frases = Vec::new();
    match h.danados {
        0 => {}
        1 => frases.push(t!("1 trozo no estaba bien: se vuelve a descargar.").to_owned()),
        n => frases.push(tf!("{n} trozos no estaban bien: se vuelven a descargar.")),
    }
    match h.sin_confirmar {
        0 => {}
        1 => frases.push(t!("1 está puesta, pero aMule aún no ha dicho si la admite.").to_owned()),
        n => frases.push(tf!(
            "{n} están puestas, pero aMule aún no ha dicho si las admite."
        )),
    }
    if h.identidad {
        frases.push(t!("En la red sigues siendo quien eras, con tus créditos.").to_owned());
    }
    match h.carpetas {
        0 => {}
        1 => frases.push(t!("Sigues compartiendo 1 carpeta.").to_owned()),
        n => frases.push(tf!("Sigues compartiendo {n} carpetas.")),
    }
    if let Some(motivo) = &h.sin_arrancar {
        frases.push(tf!(
            "Está todo en su sitio, pero eD2k no ha arrancado: {motivo}. Se cargará cuando arranque."
        ));
    }
    cuerpo = cuerpo.children(frases.into_iter().map(|f| dicho(l, f)));
    if !h.fallidas.is_empty() {
        cuerpo = cuerpo
            .child(grupo(l, t!("No se han traído")).pt(6.0))
            .children(fuera(l, &h.fallidas));
    }
    if !h.sin_compartir.is_empty() {
        cuerpo = cuerpo
            .child(grupo(l, t!("No se comparten")).pt(6.0))
            .children(fuera(l, &h.sin_compartir));
    }
    cuerpo
}

/// Con mayúscula: un motivo que se dice solo.
fn al_principio(motivo: &str) -> String {
    let mut letras = motivo.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// Servidores que se enseñan: la lista oficial ronda los veinte.
const MAX_SERVIDORES: usize = 60;

/// La red eD2k: si se está conectado, con qué ID, y qué servidores hay.
fn ed2k(
    l: &Lienzo,
    direccion: &rune::TextEdit,
    red: Option<&Result<RedEd2k, String>>,
    ocupado: bool,
) -> Partes {
    let cuerpo = match red {
        None => row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Preguntando a aMule"))),
        Some(Err(motivo)) => estado(l, &icons::ALERTA, motivo.clone(), l.tk.warn).items_start(),
        Some(Ok(red)) => {
            let c = &red.conexion;
            let (icono, color, texto) = match (&c.ed2k, &c.servidor) {
                (Some(Id::Alta), Some(n)) => {
                    (&icons::HECHO, l.tk.ok, tf!("Conectado a {n} con ID alta"))
                }
                (Some(Id::Alta), None) => (
                    &icons::HECHO,
                    l.tk.ok,
                    t!("Conectado con ID alta").to_owned(),
                ),
                (Some(Id::Baja), n) => (
                    &icons::ALERTA,
                    l.tk.warn,
                    n.as_ref().map_or_else(
                        || t!("Conectado, pero otros no pueden llegar a ti").to_owned(),
                        |n| tf!("Conectado a {n}, pero otros no pueden llegar a ti"),
                    ),
                ),
                (None, _) => (
                    &icons::ALERTA,
                    l.tk.warn,
                    t!("Buscando un servidor").to_owned(),
                ),
            };
            let (icono_kad, color_kad, kad) = match c.kad {
                Some(Kad::Abierto) => (
                    &icons::HECHO,
                    l.tk.ok,
                    t!("La red Kad está conectada y se ve desde fuera"),
                ),
                Some(Kad::Cortafuegos) => (
                    &icons::ALERTA,
                    l.tk.warn,
                    t!("Kad conectado, pero no se llega desde fuera"),
                ),
                Some(Kad::Conectando) => (
                    &icons::ALERTA,
                    l.tk.warn,
                    t!("La red Kad se está conectando"),
                ),
                Some(Kad::Desconectado) | None => (
                    &icons::ALERTA,
                    l.tk.warn,
                    t!("La red Kad no está conectada"),
                ),
            };
            col()
                .w_full()
                .gap(8.0)
                .child(estado(l, icono, texto, color).items_start())
                .child(estado(l, icono_kad, kad, color_kad).items_start())
                .child(
                    con_tope(
                        l,
                        col().key("servidores").scroll_edge_fade(FUNDIDO),
                        l.k.text_size(260.0),
                    )
                    .role("list")
                    .label(t!("Servidores"))
                    .w_full()
                    .mt(8.0)
                    .children(
                        red.servidores
                            .iter()
                            .take(MAX_SERVIDORES)
                            .map(|s| servidor(l, s, c.servidor.as_deref(), ocupado)),
                    ),
                )
                .child(hueco(
                    l,
                    TextInput::new(direccion)
                        .plain()
                        .label(t!("Añadir un servidor"))
                        .placeholder(super::piezas::ayuda(t!("Añadir otro: 203.0.113.5:4242")))
                        .width(None)
                        .on_edit(|s: &mut State| match &mut s.dialogo {
                            Some(Dialogo::Ed2k { direccion, .. }) => direccion,
                            _ => &mut s.consulta,
                        })
                        .on_submit(|s: &mut State, _: &mut Tx| {
                            if let Some(Dialogo::Ed2k { direccion, .. }) = &s.dialogo {
                                let texto = direccion.text.clone();
                                runtime::ordenar_ed2k(s, OrdenEd2k::Anadir(texto));
                            }
                        })
                        .build(&l.k)
                        .key("servidor-nuevo"),
                ))
        }
    };
    let renovar = if ocupado {
        olita(l)
    } else {
        Button::new(t!("Renovar y conectar"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| runtime::ordenar_ed2k(s, OrdenEd2k::Renovar))
            .build(&l.k)
            .key("renovar-servidores")
    };
    (
        t!("La red eD2k"),
        t!(
            "Undaload busca en todos a la vez y se conecta al que más conviene, el primero. Aquí puedes cambiarlo."
        ),
        cuerpo,
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .items_center()
            .child(
                Button::new(t!("Cerrar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cerrar"),
            )
            .child(renovar),
    )
}

fn servidor(l: &Lienzo, s: &Servidor, actual: Option<&str>, ocupado: bool) -> El {
    let id = s.id;
    let este = actual == Some(s.nombre.as_str());
    row()
        .key(format!("servidor-{id}"))
        .role("listitem")
        .w_full()
        .py(6.0)
        .gap(8.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(s.nombre.clone())
                        .font(l.k.ty.ui)
                        .color(if este { l.tk.ok } else { l.tk.tinta[0] })
                        .truncate(),
                )
                // Junto a «Conectar», en estrecho no cabe en una línea y la cifra es lo que importa.
                .child(
                    text(tf!(
                        "{} personas · {} archivos",
                        formato::cantidad(s.usuarios),
                        formato::cantidad(s.archivos)
                    ))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .wrap(),
                ),
        )
        .children((!este).then(|| {
            Button::new(t!("Conectar"))
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .disabled(ocupado)
                .on_press(move |s: &mut State| {
                    runtime::ordenar_ed2k(s, OrdenEd2k::Conectar(id));
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Conectar con {}", s.nombre)))
                .key(format!("conectar-{id}"))
        }))
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice_corto(t!("Quitar"), tf!("Quitar el servidor {}", s.nombre))
                .on_press(move |s: &mut State| runtime::ordenar_ed2k(s, OrdenEd2k::Quitar(id)))
                .build(&l.k)
                .key(format!("quitar-{id}")),
        )
}

/// Abrir los puertos a mano: qué poner en el router y si ha funcionado.
fn puertos(s: &State, l: &Lienzo, comprobado: bool) -> Partes {
    let cerrar = || {
        row().w_full().justify_end().child(
            Button::new(t!("Cerrar"))
                .on_press(|s: &mut State| s.dialogo = None)
                .build(&l.k)
                .key("cerrar"),
        )
    };
    let comprobando = || {
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(
                l,
                t!("Comprobando si llegan desde fuera; tarda hasta un minuto"),
            ))
    };
    // Lo está haciendo ella: no hay nada que hacer a mano.
    if crate::router::solo::en_marcha(s) && crate::router::solo::dentro(s) {
        let dice = estado(
            l,
            &icons::RED,
            t!(
                "No tienes que hacer nada: entra con tu clave, pone las reglas y sale. Te lo dice al acabar."
            ),
            l.tk.accent,
        );
        return (
            t!("Undaload está en tu router"),
            t!("Abre los puertos en su página, sin ponértela delante."),
            dice.items_start(),
            pie(
                l,
                vec![super::ajustes::ver_como_va(l)],
                Button::new(t!("Cerrar"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State| s.dialogo = None)
                    .build(&l.k)
                    .key("cerrar"),
            ),
        );
    }
    let texto = s.puertos.as_ref().map(|p| p.texto.clone());
    // Lo que corta macOS se cambia en su sitio, con un botón que lleva allí.
    let rincon = s
        .puertos
        .as_ref()
        .filter(|p| !p.bien && !s.comprobando_puertos)
        .and_then(|p| crate::sistema::Rincon::del_que_habla(&p.texto));
    let del_mac = |rincon: crate::sistema::Rincon| {
        Button::new(t!("Abrir Ajustes del Sistema")).on_press(move |s: &mut State| rincon.abrir(s))
    };
    let mudanza = s
        .puertos
        .as_ref()
        .filter(|p| !p.bien)
        .and_then(|p| p.mudanza.as_ref());
    let ocupado = s
        .puertos
        .as_ref()
        .is_some_and(|p| !p.bien && p.partes.ocupado.is_some());
    // Con el puerto cogido por otro, los pasos para abrirlo a mano no sirven.
    let guia = s.puertos.as_ref().and_then(|p| p.guia.clone());
    let Some(guia) = guia.filter(|_| !ocupado) else {
        let bien = s.puertos.as_ref().is_some_and(|p| p.bien);
        let por_wifi = mudanza.is_some_and(|m| matches!(m.causa, Causa::OtraRed { .. }));
        let (icono, color) = if bien {
            (&icons::HECHO, l.tk.ok)
        } else {
            (&icons::ALERTA, l.tk.warn)
        };
        return (
            if bien {
                t!("Conexión completa")
            } else if let Some(m) = mudanza {
                crate::puertos::titular(&m.causa)
            } else if s.puertos.as_ref().is_some_and(|p| p.filtrada) {
                t!("Tu red no deja pasar el P2P")
            } else if ocupado {
                t!("Ese puerto ya está cogido")
            } else {
                t!("Esto no se arregla en el router")
            },
            if mudanza.is_some() || ocupado {
                t!("Por eso no te encuentran desde fuera.")
            } else {
                t!("Así están ahora las conexiones entrantes.")
            },
            match mudanza {
                _ if s.comprobando_puertos => comprobando(),
                Some(m) => {
                    let que = crate::puertos::contar_mudanza(m);
                    col()
                        .w_full()
                        .gap(12.0)
                        .child(estado(l, icono, que, color).items_start())
                        .child(
                            text(crate::puertos::que_hacer(&m.causa))
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .wrap(),
                        )
                }
                None => estado(l, icono, texto.unwrap_or_default(), color).items_start(),
            },
            if por_wifi {
                pie(
                    l,
                    vec![
                        Button::new(t!("Comprobar"))
                            .variant(ButtonVariant::Ghost)
                            .disabled(s.comprobando_puertos)
                            .on_press(|s: &mut State| runtime::abrir_puertos(s))
                            .build(&l.k)
                            .key("comprobar-puertos"),
                    ],
                    Button::new(t!("Abrir Ajustes › Wi-Fi"))
                        .skin(principal(&l.k, &l.tk))
                        .on_press(|s: &mut State| {
                            if !crate::sistema::abrir_panel(Panel::Wifi) {
                                s.avisar(
                                    Tono::Mal(Sujeto::LaApp),
                                    t!("No se pudieron abrir los ajustes de macOS"),
                                );
                            }
                        })
                        .build(&l.k)
                        .key("ajustes-wifi"),
                )
            } else if ocupado && mudanza.is_none() {
                pie(
                    l,
                    vec![
                        Button::new(t!("Comprobar"))
                            .variant(ButtonVariant::Ghost)
                            .disabled(s.comprobando_puertos)
                            .on_press(|s: &mut State| runtime::abrir_puertos(s))
                            .build(&l.k)
                            .key("comprobar-puertos"),
                    ],
                    Button::new(t!("Usar otro puerto"))
                        .skin(principal(&l.k, &l.tk))
                        .disabled(s.comprobando_puertos)
                        .on_press(|s: &mut State| runtime::usar_otro_puerto(s))
                        .build(&l.k)
                        .key("usar-otro-puerto"),
                )
            } else if let Some(rincon) = rincon {
                pie(
                    l,
                    vec![
                        Button::new(t!("Comprobar"))
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| runtime::abrir_puertos(s))
                            .build(&l.k)
                            .key("comprobar-puertos"),
                    ],
                    del_mac(rincon)
                        .skin(principal(&l.k, &l.tk))
                        .build(&l.k)
                        .key("ajustes-del-mac"),
                )
            } else {
                cerrar()
            },
        );
    };
    let paso = |n: u8, que: String| {
        row()
            .w_full()
            .gap(10.0)
            .items_start()
            .child(
                text(n.to_string())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.accent)
                    .w(12.0),
            )
            .child(
                text(que)
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap()
                    .grow(1.0)
                    .flex_basis(0.0)
                    .min_w(0.0),
            )
    };
    let mac = guia.mac.map_or_else(
        || t!("la dirección de este Mac").to_owned(),
        |ip| ip.to_string(),
    );
    let tabla = col()
        .w_full()
        .role("list")
        .label(t!("Puertos que hay que abrir"))
        .px(14.0)
        .py(4.0)
        .radius(12.0)
        .fill(l.tk.fill[1])
        .children(guia.reglas.iter().map(|r| {
            row()
                .role("listitem")
                .w_full()
                .h(l.k.text_size(28.0))
                .gap(12.0)
                .items_center()
                .child(
                    text(r.puerto.to_string())
                        .font(l.k.ty.ui_medium)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0])
                        .selectable(true)
                        .w(52.0),
                )
                .child(dato(l, r.protocolo.nombre()).w(40.0))
                .child(dato(l, r.para))
        }));
    // Si la culpa es de otro aparato, es en ese donde hay que entrar.
    let intruso = mudanza.and_then(|m| match m.causa {
        Causa::OtraDireccion { intruso } => intruso,
        _ => None,
    });
    let router = intruso.map(Into::into).or(guia.router);
    let resumen = guia.resumen();
    let con_ayuda = crate::navegador::puente::encargo_del_router(s).is_some();
    let abrir_router = router.map(|ip| {
        let acompanar = con_ayuda.then(|| {
            Button::new(t!("Que lo haga Undaload"))
                .on_press(|s: &mut State| {
                    s.dialogo = None;
                    crate::router::solo::pedir(s);
                })
                .build(&l.k)
                .key("router-con-ayuda")
        });
        let mirando = con_ayuda.then(|| {
            Button::new(t!("Hacerlo tú, con ayuda"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| crate::navegador::puente::abrir_router(s))
                .build(&l.k)
                .key("router-paso-a-paso")
        });
        // Con la letra grande no caben los dos en un renglón.
        row()
            .w_full()
            .pl(22.0)
            .gap(8.0)
            .flex_wrap()
            .children(acompanar)
            .children(mirando)
            .child(
                Button::new(crate::idioma::dicho(tf!("Abrir {ip}")))
                    .variant(if con_ayuda {
                        ButtonVariant::Ghost
                    } else {
                        ButtonVariant::Neutral
                    })
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        let aqui = s.preferencias.paginas_aqui
                            && crate::navegador::puente::abrir_router_a_solas(s, ip);
                        if !aqui && tx.open_url(&format!("http://{ip}")).ha_fallado("macOS") {
                            s.avisar(
                                Tono::Mal(Sujeto::LaApp),
                                t!("No se pudo abrir el navegador"),
                            );
                        }
                    })
                    .build(&l.k)
                    .key("abrir-router"),
            )
    });
    let mut cuerpo = col().w_full().gap(14.0).children(mudanza.map(|m| {
        let que = crate::puertos::contar_mudanza(m);
        estado(l, &icons::ALERTA, que, l.tk.warn).items_start()
    }));
    // Las reglas del router ya están bien: lo que falta es que el Mac tenga su dirección.
    let por_recuperar = guia.por_recuperar();
    let mudado = por_recuperar.is_some();
    cuerpo = match (por_recuperar, mudanza) {
        (Some(r), Some(m)) => cuerpo
            .child(paso(1, crate::puertos::que_hacer(&m.causa)))
            .children(abrir_router)
            .children(intruso.is_none().then(|| {
                datos(
                    l,
                    [
                        (t!("Este Mac"), r.tarjeta.clone()),
                        (t!("Su dirección"), r.ip.to_string()),
                    ],
                )
            }))
            .child(paso(
                2,
                t!("Cuando lo guardes, apaga y enciende el Wi-Fi para que este Mac recupere su \
                 dirección, y comprueba aquí.")
                    .into(),
            )),
        _ => cuerpo
            .child(paso(
                1,
                t!("Entra en tu router. El usuario y la clave suelen venir en una pegatina, debajo.").into(),
            ))
            .children(abrir_router)
            .child(paso(
                2,
                tf!(
                    "Busca «Redirección de puertos», «NAT» o «Servidores virtuales» y añade una regla \
                     por puerto, con el mismo número fuera y dentro, hacia {mac}."
                ),
            ))
            .child(tabla)
            .child(paso(
                3,
                tf!(
                    "Reserva también la dirección {mac} para este Mac, casi siempre en «DHCP» o «Red local»: si le \
                     toca otra, las reglas dejan de valer."
                ),
            ))
            .children(guia.reserva.as_ref().map(|r| {
                // La dirección ya está dicha dos veces: falta con qué nombre conoce el router a este Mac.
                datos(l, [(t!("Este Mac"), r.tarjeta.clone())])
            }))
            .child(paso(
                4,
                t!("Guarda, vuelve aquí y comprueba.")
                    .into(),
            )),
    };
    if s.comprobando_puertos {
        cuerpo = cuerpo.child(comprobando());
    } else if s.puertos.as_ref().is_some_and(|p| p.bien) {
        cuerpo = cuerpo
            .child(estado(l, &icons::HECHO, texto.unwrap_or_default(), l.tk.ok).items_start());
    } else if comprobado && mudanza.is_none() {
        cuerpo = cuerpo.child(
            estado(
                l,
                &icons::ALERTA,
                s.puertos
                    .as_ref()
                    .map(|p| crate::puertos::como_han_quedado(p).1)
                    .unwrap_or_default(),
                l.tk.warn,
            )
            .items_start(),
        );
        cuerpo = cuerpo.children(rincon.map(|r| {
            let boton = del_mac(r).build(&l.k).key("ajustes-del-mac");
            row().w_full().child(boton)
        }));
    }
    (
        if mudado {
            t!("Tu Mac ha cambiado de dirección")
        } else {
            t!("Abre los puertos a mano")
        },
        if mudado {
            t!("Por eso no te encuentran desde fuera.")
        } else {
            t!("Tu router no se deja configurar solo. Hay que hacerlo una vez.")
        },
        cuerpo,
        pie(
            l,
            vec![
                Button::new(t!("Copiar los datos"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        tx.copy(resumen.clone());
                        s.avisar(Tono::Bien, t!("Datos copiados"));
                    })
                    .build(&l.k)
                    .key("copiar-datos"),
            ],
            Button::new(t!("Comprobar"))
                .skin(principal(&l.k, &l.tk))
                .disabled(s.comprobando_puertos)
                .on_press(|s: &mut State| runtime::abrir_puertos(s))
                .build(&l.k)
                .key("comprobar-puertos"),
        ),
    )
}

/// Datos para escribir en el router, cada uno con su botón de copiar.
fn datos<const N: usize>(l: &Lienzo, datos: [(&'static str, String); N]) -> El {
    col()
        .w_full()
        .px(14.0)
        .py(2.0)
        .radius(12.0)
        .fill(l.tk.fill[1])
        .children(datos.map(|(que, valor)| {
            let copia = valor.clone();
            let valor = text(valor)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .selectable(true)
                .wrap_anywhere();
            // Hay que teclearlo en el router: con la letra grande, debajo de su nombre, que al lado se partiría.
            let dicho = if letra_grande(l) {
                col().py(6.0).gap(2.0).child(dato(l, que)).child(valor)
            } else {
                row()
                    .gap(12.0)
                    .items_center()
                    .child(dato(l, que).w(96.0))
                    .child(valor.min_w(0.0).grow(1.0))
            }
            .min_w(0.0)
            .grow(1.0);
            row()
                .w_full()
                .min_h(l.k.text_size(34.0))
                .gap(12.0)
                .items_center()
                .child(dicho)
                .child(
                    IconButton::new(&icons::COPIAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .dice(tf!("Copiar: {que}"))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            tx.copy(copia.clone());
                            s.avisar(Tono::Bien, t!("Copiado"));
                        })
                        .build(&l.k)
                        .key(format!("copiar-{que}")),
                )
        }))
}

/// La carpeta en la que está de verdad una descarga.
fn carpeta_de(s: &State, id: &str) -> Option<String> {
    let ruta = s.fila_por_id(id)?.ruta?;
    std::path::Path::new(&ruta)
        .parent()
        .map(formato::ruta_visible)
}

/// Instalar un programa: quién lo firma, dónde va y qué pasará al abrirlo.
fn instalar(s: &State, l: &Lienzo, id: &str, nombre: &str, paso: &Instalacion) -> Partes {
    let titulo = |texto: String| {
        text(texto)
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .wrap_anywhere()
            .max_lines(2)
    };
    match paso {
        Instalacion::Mirando => (
            t!("Preparando la instalación"),
            t!("Se abre el paquete y se comprueba quién firma el programa."),
            col()
                .w_full()
                .gap(12.0)
                .child(titulo(nombre.to_owned()))
                .child(esperando(l, t!("Comprobando la firma"))),
            botones(l, None),
        ),
        Instalacion::Paquete(_) | Instalacion::Copiando => (
            t!("Instalando"),
            t!("Se está copiando a Aplicaciones."),
            esperando(l, t!("Ya casi está")),
            el(),
        ),
        Instalacion::Lista(p) => {
            let (notarizado, firma) = crate::programas::dicho_de_firma(&p.firma);
            let duda = crate::programas::duda(s, id, p);
            // Firmado o no, si no es el que se publicó no es lo que se pulsa sin mirar.
            let otro = duda == Some(crate::programas::Duda::OtraHuella);
            let revisado = notarizado && !otro;
            let (icono, color) = if notarizado {
                (&icons::HECHO, l.tk.ok)
            } else {
                (&icons::ALERTA, l.tk.warn)
            };
            let version = p.version.as_deref().unwrap_or_default();
            let mut cuerpo = col()
                .w_full()
                .gap(12.0)
                .child(titulo(format!("{} {version}", p.nombre)))
                .child(estado(l, icono, firma, color).items_start());
            cuerpo = cuerpo.children(duda.and_then(crate::programas::Duda::dicho).map(|dicho| {
                let color = if otro { l.tk.warn } else { l.tk.tinta[1] };
                let icono = if otro { &icons::ALERTA } else { &icons::INFO };
                estado(l, icono, dicho, color)
                    .items_start()
                    .key("por-que-se-pregunta")
            }));
            // Lo que falta y de dónde ha salido, antes que nada: es con lo que se decide.
            if !notarizado {
                let falta = if p.firma == Firma::Anonima {
                    t!(
                        "Sin firma no se puede saber quién lo hizo ni si alguien lo ha cambiado por el camino. Pasa en \
                     proyectos pequeños."
                    )
                } else {
                    t!("Se sabe quién lo hizo, pero Apple no ha buscado nada malo en él.")
                };
                cuerpo = cuerpo.child(dato(l, falta).max_lines(0));
            }
            cuerpo = cuerpo.children(
                crate::programas::de_donde(s, id)
                    .map(|dicho| estado(l, &icons::INFO, dicho, l.tk.tinta[1])),
            );
            if !notarizado {
                cuerpo = cuerpo.child(
                    dato(
                        l,
                        t!("La primera vez macOS no lo abrirá: ve a Ajustes del Sistema, Privacidad y \
                         seguridad, y pulsa «Abrir igualmente»."),
                    )
                    .max_lines(0),
                );
            }
            cuerpo = cuerpo.children(
                p.encaje
                    .dicho()
                    .map(|dicho| estado(l, &icons::PORTATIL, dicho, l.tk.tinta[1])),
            );
            if let Some(anterior) = &p.anterior {
                cuerpo = cuerpo.child(
                    dato(
                        l,
                        if p.mismo_autor {
                            tf!("Sustituye a la versión {anterior}, que irá a la Papelera.")
                        } else {
                            tf!(
                                "Sustituye a la versión {anterior}, que irá a la Papelera. La tuya no \
                                 tiene una firma de desarrollador, así que no se puede comprobar que \
                                 sean del mismo autor."
                            )
                        },
                    )
                    .max_lines(0),
                );
            }
            (
                match (revisado, p.anterior.is_some()) {
                    (false, _) => t!("¿Te fías de este programa?"),
                    (true, true) => t!("¿Actualizar este programa?"),
                    (true, false) => t!("¿Instalar este programa?"),
                },
                t!("Se copiará a Aplicaciones."),
                cuerpo,
                botones(l, {
                    // Sin quien responda de él no es lo que se pulsa sin mirar: ni va lleno ni dice lo mismo.
                    let boton = match (revisado, p.anterior.is_some()) {
                        (true, si) => Button::new(crate::idioma::dicho(if si {
                            t!("Actualizar")
                        } else {
                            t!("Instalar")
                        }))
                        .skin(principal(&l.k, &l.tk)),
                        (false, true) => Button::new(t!("Actualizar igualmente")),
                        (false, false) => Button::new(t!("Instalar igualmente")),
                    };
                    boton
                        .on_press(|s: &mut State| crate::programas::instalar_ya(s))
                        .build(&l.k)
                        .key("instalar-ya")
                }),
            )
        }
        Instalacion::Hecha(ruta) => {
            let ruta = ruta.clone();
            let revisada = crate::programas::visto::revisada(s, id);
            let firma = crate::programas::visto::quien_la_firma(s, id)
                .map(|dicho| dato(l, dicho.to_owned()).max_lines(0).key("quien-la-firma"));
            let puesta = row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(super::llegar::apps::icono(s, l, Some(&ruta), 40.0).key("instalado"))
                .child(
                    titulo(
                        ruta.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                );
            (
                t!("Instalado"),
                t!("Ya está en Aplicaciones."),
                col().w_full().gap(12.0).child(puesta).children(firma),
                con_salida(
                    l,
                    t!("Cerrar"),
                    Button::new(t!("Abrir"))
                        .skin(principal(&l.k, &l.tk))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.dialogo = None;
                            if tx.open_path(&ruta).ha_fallado("macOS") {
                                s.avisar(Tono::Mal(Sujeto::archivo(&ruta)), t!("No se pudo abrir"));
                            } else if !revisada {
                                crate::programas::por_si_no_abre(s, &ruta);
                            }
                        })
                        .build(&l.k)
                        .key("abrir-instalada"),
                ),
            )
        }
        Instalacion::Fallo(motivo) => (
            t!("No se ha instalado"),
            t!("Lo descargado sigue donde estaba."),
            col()
                .w_full()
                .gap(12.0)
                .child(titulo(nombre.to_owned()))
                .child(estado(l, &icons::ALERTA, motivo.dicho.clone(), l.tk.bad))
                .children(carpeta_de(s, id).map(|c| dato(l, tf!("Está en {c}")).max_lines(0))),
            cerrar_y_ya(l),
        ),
    }
}

/// Por qué no se da por bueno algo que se quiere abrir.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Caso {
    /// El análisis falló o se quedó a medias.
    SinMirar,
    /// No cabe en el antivirus.
    Grande,
    /// Se apartó por malware y la persona lo devolvió a su sitio.
    Recuperado,
    /// Se miró entero y tiene algo que hay que saber.
    Visto,
}

/// Lo que no se pudo dar por bueno no se enseña sin más: primero, repetir el análisis.
fn sin_garantias(l: &Lienzo, nombre: El, caso: Caso, luego: &Luego) -> Partes {
    let (que_pasa, que_hacer) = match caso {
        Caso::Visto => (
            t!("Míralo bien antes de abrirlo"),
            t!(
                "No lleva malware conocido, pero el análisis ha visto algo raro. Si no lo esperabas, no lo \
             abras y busca otra copia."
            ),
        ),
        Caso::Recuperado => (
            t!("El análisis lo dio por peligroso"),
            t!(
                "Repetirlo no lo cambia. Está en su sitio porque lo sacaste tú de la cuarentena: ábrelo solo \
             si sabes de dónde viene."
            ),
        ),
        Caso::Grande => (
            t!("Demasiado grande para analizarlo"),
            t!(
                "El antivirus no mira archivos de más de 2 GB ni comprimidos que abiertos pasen de 4 GB, y \
             repetir el análisis no lo cambia. Ábrelo solo si viene de la página oficial de quien \
             lo hace."
            ),
        ),
        Caso::SinMirar => (
            t!("No he podido comprobarlo"),
            t!(
                "El análisis falló o no pudo mirarlo todo. Repítelo antes de abrir nada; si vuelve a \
             pasar, ábrelo solo si te fías de quien lo comparte."
            ),
        ),
    };
    let prudente = if caso != Caso::SinMirar {
        Button::new(t!("Dejarlo donde está"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| s.dialogo = None)
            .build(&l.k)
            .key("dejarlo")
    } else {
        Button::new(t!("Analizar otra vez"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| {
                if let Some(Dialogo::SinGarantias { id, .. }) = s.dialogo.take() {
                    runtime::analizar_otra_vez(s, &id);
                }
            })
            .build(&l.k)
            .key("analizar-otra-vez")
    };
    // La salida arriesgada va sin peso y lejos de la prudente; lo que se arriesga se lee antes que los botones.
    let arriesgada = Button::new(crate::idioma::dicho(match luego {
        Luego::Finder => t!("Mostrar de todos modos"),
        Luego::Ver { ruta, .. } => match Clase::de(ruta) {
            Some(Clase::Audio) => t!("Escuchar de todos modos"),
            _ => t!("Ver de todos modos"),
        },
    }))
    .variant(ButtonVariant::Ghost)
    .on_press(|s: &mut State, tx: &mut Tx| {
        let Some(Dialogo::SinGarantias { id, luego, .. }) = s.dialogo.take() else {
            return;
        };
        match luego {
            Luego::Finder => crate::entregar::mostrar_a_sabiendas(s, &id, tx),
            Luego::Ver { .. } => crate::reproduccion::ver_a_sabiendas(s, id, luego),
        }
    })
    .build(&l.k)
    .key("mostrar-de-todos-modos");
    let riesgo = match caso {
        Caso::Visto => {
            t!("Un virus nuevo puede no estar en las listas: al abrirlo podría dañar tu Mac.")
        }
        Caso::Recuperado => t!("Si el análisis acertó, al abrirlo dañará tu Mac."),
        Caso::Grande | Caso::SinMirar => {
            t!("Nadie lo ha comprobado: si lleva un virus, al abrirlo puede dañar tu Mac.")
        }
    };
    let cuerpo = col().w_full().gap(8.0).child(nombre).child(
        text(riesgo)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap(),
    );
    // «Dejarlo donde está» ya es salir sin hacer nada: solo se cancela lo que haría otra cosa.
    let salir = (caso == Caso::SinMirar).then(|| cancelar(l));
    let salidas = if l.compacto || letra_grande(l) {
        pie_de_varios(l, salir.into_iter().chain([arriesgada]).collect(), prudente)
    } else {
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            // Su texto, a plomo con el de arriba.
            .child(arriesgada.ml(-12.0))
            .child(el().grow(1.0))
            .children(salir)
            .child(prudente)
    };
    (que_pasa, que_hacer, cuerpo, salidas)
}

/// Abre la ventana de licencias.
pub(crate) fn abrir_licencias(s: &mut State) {
    match crate::licencias::todo() {
        Ok(fichas) => s.abrir(Dialogo::Licencias {
            fichas: std::rc::Rc::new(fichas),
            filtro: TextEdit::default(),
            abierta: None,
        }),
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Licencias"))), motivo),
    }
}

/// Lo ajeno que usa la app: lo que se descarga aparte y lo que va dentro, con el texto de cada una.
fn licencias(
    s: &State,
    l: &Lienzo,
    fichas: &std::rc::Rc<Vec<Ficha>>,
    filtro: &TextEdit,
    abierta: Option<usize>,
) -> Partes {
    // Su ficha lleva además el nombre de la pieza y su filtro encima.
    let alto =
        l.k.text_size(360.0)
            .min(alto_del_cuerpo(l) - l.k.text_size(80.0));
    let caja = |clave: &'static str| {
        col()
            .key(clave)
            .w_full()
            .h(alto)
            .scroll(ScrollSpec::default())
            .scroll_margin(24.0)
            .scroll_edge_fade(24.0)
    };
    if let Some(f) = abierta.and_then(|i| fichas.get(i)) {
        let mut quien = vec![nombre_y_version(f)];
        if !f.pieza.autores.is_empty() {
            quien.push(f.pieza.autores.join(", "));
        }
        let web = f.pieza.web.clone();
        let volver = Button::new(t!("Volver a la lista"))
            .on_press(|s: &mut State| {
                if let Some(Dialogo::Licencias { abierta, .. }) = &mut s.dialogo {
                    *abierta = None;
                }
            })
            .build(&l.k)
            .key("volver-licencias");
        return (
            t!("Licencia"),
            t!("Lo que piden quienes han hecho esta pieza."),
            col()
                .w_full()
                .gap(12.0)
                .child(
                    text(quien.join(" · "))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere()
                        .max_lines(3),
                )
                .child(dato(l, f.licencia.to_string()).max_lines(0).mt(-8.0))
                .child(
                    caja("texto-licencia").child(
                        text(crate::licencias::en_parrafos(&f.texto))
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[1])
                            .wrap_anywhere(),
                    ),
                ),
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .flex_wrap()
                .children((!web.is_empty()).then(|| ver_origen(l, f, web)))
                .child(volver),
        );
    }
    let buscado = formato::llano(filtro.text.trim());
    let (aparte, dentro): (Vec<usize>, Vec<usize>) = fichas
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            formato::llano(&f.pieza.nombre).contains(&buscado)
                || formato::llano(&f.licencia).contains(&buscado)
        })
        .map(|(i, _)| i)
        .partition(|i| fichas[*i].aparte.is_some());
    let visibles = std::rc::Rc::new(dentro);
    let mut lista = caja("lista-licencias").role("list").label(t!("Licencias"));
    if !aparte.is_empty() {
        lista = lista
            .child(grupo(l, t!("Se descargan de su sitio oficial")).pb(4.0))
            .children(aparte.into_iter().map(|i| fila_licencia(l, &fichas[i], i)));
    }
    if visibles.is_empty() {
        lista = lista.child(dato(l, t!("Nada de lo que va dentro se llama así")).py(8.0));
    } else {
        let (lienzo, todas, orden) = (l.clone(), fichas.clone(), visibles.clone());
        lista = lista
            .child(grupo(l, t!("Van dentro de Undaload")).pt(12.0).pb(4.0))
            .child(
                col()
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtual_rows(
                        visibles.len(),
                        l.k.text_size(ALTO_LICENCIA),
                        move |_: &State, i| {
                            std::borrow::Cow::Owned(format!("licencia-{}", orden[i]))
                        },
                        move |_: &State, i| {
                            fila_licencia(&lienzo, &todas[visibles[i]], visibles[i])
                        },
                    ),
            );
    }
    (
        t!("Licencias"),
        t!(
            "Undaload se apoya en el trabajo de mucha gente. Pulsa en una pieza para leer su licencia."
        ),
        col()
            .w_full()
            .gap(12.0)
            .child(hueco(
                l,
                crate::vista::campo::de_aqui(
                    s,
                    TextInput::new(filtro)
                        .plain()
                        .label(t!("Filtrar por nombre o licencia"))
                        .placeholder(super::piezas::ayuda(t!("Filtrar: tokio, MPL…")))
                        .width(None)
                        .on_edit(|s: &mut State| match &mut s.dialogo {
                            Some(Dialogo::Licencias { filtro, .. }) => filtro,
                            _ => &mut s.consulta,
                        })
                        .build(&l.k),
                    "filtro-licencias",
                    filtro,
                    None,
                ),
            ))
            .child(lista),
        el(),
    )
}

fn nombre_y_version(f: &Ficha) -> String {
    format!("{} {}", f.pieza.nombre, f.pieza.version)
        .trim_end()
        .to_owned()
}

fn ver_origen(l: &Lienzo, f: &Ficha, web: String) -> El {
    let nombre = &f.pieza.nombre;
    let (dice, dicho) = match f.aparte {
        Some((_, EnlaceDeLicencia::Pagina)) => {
            (t!("Ver su página"), tf!("Ver la página de {nombre}"))
        }
        _ => (t!("Ver su código"), tf!("Ver el código de {nombre}")),
    };
    Button::new(dice)
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            crate::navegador::puente::abrir_web(s, &web, tx);
        })
        .build(&l.k)
        .label(crate::idioma::dicho(dicho))
        .key("ver-codigo")
}

/// Lo que mide la fila de una pieza de dentro. Las que se descargan aparte dicen además para qué son.
const ALTO_LICENCIA: f32 = 34.0;

fn fila_licencia(l: &Lienzo, f: &Ficha, i: usize) -> El {
    let cabeza = text(nombre_y_version(f))
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0]);
    let mut nombre = nombre_y_version(f);
    if let Some((para, _)) = f.aparte {
        nombre = format!("{nombre}, {para}");
    }
    let fila = super::piezas::anillo_por_dentro(l, row())
        .key(format!("licencia-{i}"))
        .role("button")
        .label(crate::idioma::dicho(tf!(
            "{}, licencia {}",
            nombre,
            f.licencia
        )))
        .w_full()
        .px(8.0)
        .gap(12.0)
        .items_center()
        .radius(6.0)
        .hover_fill(l.tk.fill[1])
        .press_fill(l.tk.fill[2])
        .on_press(move |s: &mut State| {
            if let Some(Dialogo::Licencias { abierta, .. }) = &mut s.dialogo {
                *abierta = Some(i);
            }
        });
    let pequeno = |dicho: String| text(dicho).font(l.k.ty.text_small).color(l.tk.tinta[2]);
    let fila = match f.aparte {
        Some((para, _)) => fila.py(6.0).child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(cabeza.wrap())
                .child(pequeno(format!("{para} · {}", f.licencia)).wrap()),
        ),
        None => fila
            .h(l.k.text_size(ALTO_LICENCIA))
            .child(cabeza.grow(1.0).min_w(0.0).truncate())
            .child(pequeno(f.licencia.to_string())),
    };
    fila.child(icon(&icons::DESPLEGAR, 10.0).color(l.tk.tinta[2]))
}

/// Qué pasa al soltar algo en cada sección.
pub(super) fn al_soltar(donde: Pantalla) -> &'static str {
    match donde {
        Pantalla::Biblioteca => t!("Un .torrent se descarga; lo demás va a tu Biblioteca"),
        Pantalla::Compartir => t!("Un .torrent se descarga; lo demás se comparte"),
        _ => t!("Un .torrent se descarga; lo demás lo abres, lo guardas o lo compartes"),
    }
}

/// Velo mientras se arrastra algo sobre la ventana: dice qué va a pasar al soltarlo.
pub fn velo(s: &State, l: &Lienzo) -> El {
    el().key("velo")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        // Se escribe encima de toda la app: tapa bastante más que la ventana.
        .fill(Color {
            a: if l.tk.translucido() { 0.80 } else { 1.0 },
            ..l.tk.cara()
        })
        .backdrop_blur(14.0)
        // Está o no está: a medio fundir se leería a la vez que lo de debajo.
        .transition(Transition::none())
        .center()
        .child(
            col()
                .items_center()
                .max_w_full()
                .px(24.0)
                .gap(10.0)
                .child(tramado(
                    s,
                    l,
                    &icons::grande::DESCARGA,
                    48.0,
                    l.tk.tinta[0],
                    (0.5, Agua::Marea),
                    "soltar",
                ))
                .child(
                    text(t!("Suéltalo aquí"))
                        .font(l.k.text(TextStyle::new(22.0, 600.0)))
                        .color(l.tk.tinta[0]),
                )
                .child(
                    dato(
                        l,
                        if crate::reproduccion::en_la_ventana(s)
                            .is_some_and(crate::reproduccion::ajenos::se_puede)
                        {
                            t!("Unos subtítulos o un sonido se ponen en este vídeo")
                        } else {
                            al_soltar(s.pantalla)
                        },
                    )
                    .max_lines(0)
                    .align(rune::Align::Center),
                ),
        )
}
