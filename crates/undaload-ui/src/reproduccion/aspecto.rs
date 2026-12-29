//! Cómo se leen los subtítulos: su aspecto, que vale para todo lo que se vea, y unos segundos a la vez.

use std::sync::OnceLock;

use rune::{PopupAnchor, Tx};
use undaload_reproductor::{Aspecto, Borde, Orden, Pista, Tipo};

use super::cine::Panel;
use super::como::{Subtitulado, senas};
use super::{Mios, Viendo, nombradas, recordar, tamano};
use crate::menus::{self, Hoja, Linea};
use crate::runtime::preferir;
use crate::state::State;

/// Lo que puede tapar lo que llevan detrás: con menos no ayuda a leer.
pub const OPACIDADES: std::ops::RangeInclusive<f32> = 20.0..=100.0;
/// Lo que cambia cada pulsación.
pub const PASO_OPACIDAD: f32 = 5.0;
/// Alturas a las que se pueden poner: 100 es abajo del todo.
pub const ALTURAS: std::ops::RangeInclusive<f32> = 10.0..=100.0;
/// Lo que mueve la altura cada pulsación.
pub const PASO_ALTURA: f32 = 5.0;

textos! { /// Los colores que se ofrecen.
pub const COLORES: [(&str, [u8; 3]); 6] = [
    (t!("Blanco"), [255, 255, 255]),
    (t!("Crema"), [255, 241, 208]),
    (t!("Amarillo"), [255, 221, 64]),
    (t!("Verde"), [150, 255, 170]),
    (t!("Celeste"), [150, 230, 255]),
    (t!("Gris"), [190, 194, 198]),
]; }

textos! { /// Los de la franja y la caja.
pub const FONDOS: [(&str, [u8; 3]); 4] = [
    (t!("Negro"), [0, 0, 0]),
    (t!("Gris oscuro"), [56, 60, 64]),
    (t!("Azul noche"), [12, 24, 72]),
    (t!("Blanco"), [255, 255, 255]),
]; }

textos! { /// Lo que se pone detrás, con su nombre.
pub const BORDES: [(Borde, &str); 4] = [
    (Borde::Contorno, t!("Contorno")),
    (Borde::Sombra, t!("Sombra")),
    (Borde::Franja, t!("Franja")),
    (Borde::Caja, t!("Caja")),
]; }

/// Un aspecto ya hecho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estilo {
    pub nombre: &'static str,
    pub color: [u8; 3],
    pub borde: Borde,
    pub negrita: bool,
}

textos! { /// Los que se ofrecen, de más discreto a más fácil de leer.
pub const ESTILOS: [Estilo; 4] = [
    Estilo {
        nombre: t!("Normal"),
        color: COLORES[0].1,
        borde: Borde::Contorno,
        negrita: false,
    },
    Estilo {
        nombre: t!("Cine"),
        color: COLORES[2].1,
        borde: Borde::Sombra,
        negrita: false,
    },
    Estilo {
        nombre: t!("Franja"),
        color: COLORES[0].1,
        borde: Borde::Franja,
        negrita: false,
    },
    Estilo {
        nombre: t!("Contraste"),
        color: COLORES[2].1,
        borde: Borde::Caja,
        negrita: true,
    },
]; }

impl Estilo {
    /// ¿Es el que hay puesto?
    pub fn puesto(&self, a: &Aspecto) -> bool {
        (a.color, a.borde, a.negrita) == (self.color, self.borde, self.negrita)
            && a.fondo == [0; 3]
            && a.opacidad.is_none()
    }
}

/// Lo pedido en Accesibilidad de macOS, dicho como se entiende aquí.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DelMac {
    /// Nada si la persona no los ha cambiado allí.
    pub(super) aspecto: Option<Aspecto>,
    /// En tanto por ciento.
    pub(super) tamano: f32,
    /// Los quiere siempre.
    pub(super) siempre: bool,
    /// Prefiere el sonido que cuenta lo que se ve.
    pub(super) descrito: bool,
}

impl DelMac {
    pub(super) fn de(pedido: undaload_sistema::accesibilidad::Pedido) -> Self {
        let tamano = pedido.subtitulos.as_ref().map_or(1.0, |x| x.tamano);
        Self {
            aspecto: pedido.subtitulos.map(|x| Aspecto {
                letra: x.letra,
                color: x.color,
                borde: if x.opacidad * 100.0 >= *OPACIDADES.start() {
                    Borde::Franja
                } else if x.sombra {
                    Borde::Sombra
                } else {
                    Borde::Contorno
                },
                fondo: x.fondo,
                opacidad: Some((x.opacidad * 100.0).round()).filter(|o| *o >= *OPACIDADES.start()),
                ..Aspecto::default()
            }),
            tamano: (tamano * 100.0).clamp(*super::TAMANOS.start(), *super::TAMANOS.end()),
            siempre: pedido.siempre_subtitulos,
            descrito: pedido.descrito,
        }
    }
}

/// Cómo se leen ahora: como se haya elegido aquí o, si no se ha tocado, como los tenga puestos en el Mac.
pub fn actual(s: &State) -> &Aspecto {
    let g = &s.preferencias.cine;
    match &s.cine.del_mac.aspecto {
        Some(suyo) if !g.aspecto_propio && g.aspecto == Aspecto::default() => suyo,
        _ => &g.aspecto,
    }
}

/// El que tiene puesto en el Mac, si allí los ha cambiado, y si es el que vale.
pub fn el_del_mac(s: &State) -> Option<(&Aspecto, bool)> {
    let suyo = s.cine.del_mac.aspecto.as_ref()?;
    Some((suyo, std::ptr::eq(suyo, actual(s))))
}

/// El tamaño de serie, en tanto por ciento.
pub(super) fn tamano_de_serie(s: &State) -> f32 {
    match el_del_mac(s) {
        Some((_, true)) => s.cine.del_mac.tamano,
        _ => s.preferencias.tamano_subtitulos,
    }
}

/// Como si estuvieran así en este Mac, para las escenas.
pub(crate) fn pedir_de_muestra(s: &mut State, pedido: undaload_sistema::accesibilidad::Pedido) {
    s.cine.del_mac = DelMac::de(pedido);
}

/// Vuelve a los del Mac.
pub fn como_en_el_mac(s: &mut State) {
    s.preferencias.cine.aspecto = Aspecto::default();
    s.preferencias.cine.aspecto_propio = false;
    preferir(s, |_| {});
    super::recordar(s, |c| c.tamano = None);
    for orden in al_empezar(s) {
        if let Some(v) = &s.viendo {
            v.ordenar(orden);
        }
    }
}

/// Se va a cambiar algo aquí: desde ahora son los suyos, empezando por como estaban.
pub(super) fn hacerlos_suyos(s: &mut State) {
    if s.preferencias.cine.aspecto_propio {
        return;
    }
    let (aspecto, tamano) = (actual(s).clone(), tamano_de_serie(s));
    s.preferencias.tamano_subtitulos = tamano;
    s.preferencias.cine.aspecto = aspecto;
    s.preferencias.cine.aspecto_propio = true;
}

textos! { /// Las letras que se ofrecen primero. macOS las trae siempre.
const LETRAS: [&str; 8] = [
    t!("Avenir Next"),
    t!("Helvetica Neue"),
    t!("Verdana"),
    t!("Trebuchet MS"),
    t!("Arial Rounded MT Bold"),
    t!("Gill Sans"),
    t!("Georgia"),
    t!("Menlo"),
]; }

/// Cambia el aspecto y lo aplica ya. Con `fijo` lo guarda.
pub fn cambiar(s: &mut State, fijo: bool, cambio: impl FnOnce(&mut Aspecto)) {
    hacerlos_suyos(s);
    let antes = s.preferencias.cine.aspecto.clone();
    cambio(&mut s.preferencias.cine.aspecto);
    s.preferencias.cine.arreglar();
    let ahora = &s.preferencias.cine.aspecto;
    if *ahora != antes
        && let Some(v) = &s.viendo
    {
        v.ordenar(Orden::AspectoSubtitulos(ahora.clone()));
    }
    if fijo {
        preferir(s, |_| {});
    }
}

/// Pone un aspecto ya hecho. La letra y la altura se quedan como estaban.
pub fn poner_estilo(s: &mut State, e: Estilo) {
    cambiar(s, true, |a| {
        (a.color, a.borde, a.negrita) = (e.color, e.borde, e.negrita);
        (a.fondo, a.opacidad) = ([0; 3], None);
    });
}

/// Pone lo que llevan detrás, con lo que tapa de serie.
pub fn poner_borde(s: &mut State, borde: Borde) {
    cambiar(s, true, |a| {
        if a.borde != borde {
            (a.borde, a.opacidad) = (borde, None);
        }
    });
}

/// Abre el panel. Mientras, se enseña una frase con ese aspecto donde irán los subtítulos.
pub fn abrir(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    v.lista = None;
    v.ordenar(Orden::ProbarSubtitulos(true));
    s.cine.panel = Some(Panel::Subtitulos);
}

/// Lo cierra y vuelven los subtítulos.
pub fn cerrar(s: &mut State) {
    if s.cine.panel.take() == Some(Panel::Subtitulos)
        && let Some(v) = &s.viendo
    {
        v.ordenar(Orden::ProbarSubtitulos(false));
    }
}

/// Las familias de letra de este Mac.
pub(crate) fn familias() -> &'static [String] {
    static FAMILIAS: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIAS.get_or_init(|| {
        use rune_objc::foundation::NSString;
        use rune_objc::{AnyObject, class, msg_send};
        // SAFETY: son métodos de NSFontManager sin más condición que el hilo principal, que es el de los
        // menús; la lista es de textos y se retiene mientras se copia.
        let mut lista: Vec<String> = unsafe {
            let gestor: *mut AnyObject = msg_send![class!(NSFontManager), sharedFontManager];
            let suyas: *mut AnyObject = msg_send![gestor, availableFontFamilies];
            let cuantas: usize = if suyas.is_null() {
                0
            } else {
                msg_send![suyas, count]
            };
            (0..cuantas)
                .filter_map(|i| {
                    let una: *mut AnyObject = msg_send![suyas, objectAtIndex: i];
                    NSString::retain_ptr(una.cast()).map(|t| t.to_string())
                })
                .collect()
        };
        // Las que empiezan por un punto son de macOS por dentro.
        lista.retain(|f| !f.starts_with('.'));
        lista.sort_by_key(|f| f.to_lowercase());
        lista
    })
}

/// El menú con las letras: primero las que mejor se leen, y luego todas las del Mac.
pub fn elegir_letra(s: &mut State, donde: impl Into<PopupAnchor>, tx: &mut Tx) {
    const LETRA: &str = "letra:";
    let puesta = actual(s).letra.clone();
    let una =
        |nombre: &str| Linea::nueva(format!("{LETRA}{nombre}"), nombre).marcada(puesta == nombre);
    let todas = familias().iter().filter(|f| !LETRAS.contains(&f.as_str()));
    let mut resto = Linea::nueva("todas-las-letras", t!("Todas las de este Mac"));
    resto.dentro = Some(Hoja::de(todas.map(|f| una(f)).collect()));
    let hoja = Hoja::con_grupos(vec![
        vec![Linea::nueva(LETRA, t!("La de siempre")).marcada(puesta.is_empty())],
        LETRAS.iter().map(|f| una(f)).collect(),
        vec![resto],
    ]);
    menus::abrir_hoja(s, hoja, donde, tx, |s: &mut State, elegida, _| {
        if let Some(letra) = elegida.strip_prefix(LETRA) {
            let letra = letra.to_owned();
            cambiar(s, true, |a| a.letra = letra);
        }
    });
}

/// Los que se ven ahora son imágenes, como los de un disco: no tienen letra que cambiar.
pub fn son_imagenes(v: &Viendo) -> bool {
    v.de(Tipo::Subtitulos).any(|p| {
        p.puesta
            && matches!(
                p.codec.as_deref(),
                Some("hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub")
            )
    })
}

/// Los subtítulos que pueden ir de segundos, con su nombre: todos menos los que ya están puestos.
pub fn para_segundos<'a>(v: &'a Viendo, mios: &Mios) -> Vec<(&'a Pista, String)> {
    let mut todos = nombradas(v, Tipo::Subtitulos, mios);
    todos.retain(|(p, _)| !p.puesta);
    todos
}

/// Pone unos segundos subtítulos, arriba; sin nada, los quita. Se recuerda con la obra.
pub fn elegir_segundo(s: &mut State, id: Option<i64>) {
    let Some(v) = &mut s.viendo else { return };
    let suya = id.and_then(|id| senas(&v.pistas, Tipo::Subtitulos, id));
    if id.is_some() && suya.is_none() {
        return;
    }
    v.lista = None;
    v.segundos_decididos = true;
    v.ordenar(Orden::SegundosSubtitulos(id));
    let dicho = nombradas(v, Tipo::Subtitulos, &s.cine.idiomas)
        .into_iter()
        .find(|(p, _)| Some(p.id) == id)
        .map_or_else(
            || t!("Solo unos subtítulos").to_owned(),
            |(_, nombre)| tf!("También, arriba: {nombre}"),
        );
    v.decir(dicho);
    recordar(s, |c| c.segundos = suya.map(Subtitulado::Con));
}

/// Pasa a los segundos siguientes; tras los últimos, ningunos.
pub fn siguiente_segundo(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let ids: Vec<i64> = para_segundos(v, &s.cine.idiomas)
        .iter()
        .map(|(p, _)| p.id)
        .collect();
    if ids.is_empty() {
        v.decir(t!("No hay otros subtítulos"));
        return;
    }
    let actual = v.pistas.iter().find(|p| p.segunda).map(|p| p.id);
    let siguiente = match actual.and_then(|a| ids.iter().position(|id| *id == a)) {
        None => ids.first(),
        Some(i) => ids.get(i + 1),
    };
    let siguiente = siguiente.copied();
    elegir_segundo(s, siguiente);
}

/// Lo que hay que decirle a un reproductor recién arrancado.
pub(super) fn al_empezar(s: &State) -> [Orden; 2] {
    [
        Orden::AspectoSubtitulos(actual(s).clone()),
        Orden::EscalaSubtitulos(f64::from(tamano(s)) / 100.0),
    ]
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::escenas::pista;

    fn con_tres() -> (State, std::rc::Rc<std::cell::RefCell<Vec<Orden>>>) {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(20.0, 90.0, 0.5);
        v.pistas = vec![
            pista(1, Tipo::Subtitulos, "spa", "", true),
            pista(2, Tipo::Subtitulos, "eng", "", false),
            pista(3, Tipo::Subtitulos, "fra", "", false),
        ];
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        (s, ordenes)
    }

    #[test]
    fn el_aspecto_se_aplica_al_momento_y_se_queda() {
        let (mut s, ordenes) = con_tres();
        poner_estilo(&mut s, ESTILOS[3]);
        let Some(Orden::AspectoSubtitulos(a)) = ordenes.borrow().last().cloned() else {
            panic!("no se ha aplicado");
        };
        assert!(ESTILOS[3].puesto(&a) && !ESTILOS[0].puesto(&a));
        let cuantas = ordenes.borrow().len();
        poner_estilo(&mut s, ESTILOS[3]);
        assert_eq!(ordenes.borrow().len(), cuantas, "lo mismo no se repite");
        cambiar(&mut s, true, |a| a.altura = 300.0);
        assert_eq!(s.preferencias.cine.aspecto.altura, 100.0);
        assert!(al_empezar(&s).contains(&Orden::AspectoSubtitulos(a)));
    }

    /// Quien ya ha dicho en macOS cómo los quiere no tiene que repetirlo; y puede cambiarlos aquí y volver.
    #[test]
    fn sin_tocar_nada_salen_como_en_el_mac() {
        use undaload_sistema::accesibilidad::{Pedido, Subtitulos};
        let (mut s, ordenes) = con_tres();
        assert!(
            el_del_mac(&s).is_none(),
            "sin cambiarlos allí no se ofrecen"
        );
        pedir_de_muestra(
            &mut s,
            Pedido {
                subtitulos: Some(Subtitulos {
                    letra: "Georgia".to_owned(),
                    color: [255, 255, 0],
                    fondo: [0, 0, 128],
                    opacidad: 0.7,
                    sombra: false,
                    tamano: 1.5,
                }),
                ..Pedido::default()
            },
        );
        let suyo = actual(&s).clone();
        assert_eq!(
            (suyo.letra.as_str(), suyo.borde),
            ("Georgia", Borde::Franja)
        );
        assert_eq!((suyo.opacidad, tamano(&s)), (Some(70.0), 150.0));
        // Al cambiar una cosa, lo demás sigue como estaba, también el tamaño.
        cambiar(&mut s, true, |a| a.negrita = true);
        let mio = Aspecto {
            negrita: true,
            ..suyo.clone()
        };
        assert_eq!((actual(&s), tamano(&s)), (&mio, 150.0));
        como_en_el_mac(&mut s);
        assert_eq!(actual(&s), &suyo);
        assert!(ordenes.borrow().contains(&Orden::AspectoSubtitulos(suyo)));
        // Y si se quieren los normales, se puede.
        poner_estilo(&mut s, ESTILOS[0]);
        assert_eq!(actual(&s).borde, Borde::Contorno);
        assert!(el_del_mac(&s).is_some_and(|(_, puesto)| !puesto));
    }

    #[test]
    fn el_fondo_tapa_lo_que_se_diga_y_cambiar_de_borde_lo_deja_de_serie() {
        let (mut s, _) = con_tres();
        poner_borde(&mut s, Borde::Caja);
        cambiar(&mut s, true, |a| a.opacidad = Some(5.0));
        assert_eq!(actual(&s).opacidad, Some(*OPACIDADES.start()));
        poner_borde(&mut s, Borde::Franja);
        assert_eq!(actual(&s).opacidad, None);
        // Pulsar la que ya está no quita lo elegido.
        cambiar(&mut s, true, |a| a.opacidad = Some(90.0));
        poner_borde(&mut s, Borde::Franja);
        assert_eq!(actual(&s).opacidad, Some(90.0));
    }

    #[test]
    fn mientras_se_elige_se_ve_una_muestra_y_despues_vuelven_los_suyos() {
        let (mut s, ordenes) = con_tres();
        abrir(&mut s);
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::ProbarSubtitulos(true))
        );
        cerrar(&mut s);
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::ProbarSubtitulos(false))
        );
        let cuantas = ordenes.borrow().len();
        cerrar(&mut s);
        assert_eq!(ordenes.borrow().len(), cuantas);
    }

    #[test]
    fn los_segundos_nunca_son_los_mismos_y_se_acaban() {
        let (mut s, ordenes) = con_tres();
        let mut elegidos = Vec::new();
        for _ in 0..3 {
            siguiente_segundo(&mut s);
            let Some(Orden::SegundosSubtitulos(id)) = ordenes.borrow().last().cloned() else {
                panic!("no se han pedido");
            };
            elegidos.push(id);
            for p in &mut s.viendo.as_mut().expect("abierto").pistas {
                p.segunda = Some(p.id) == id;
            }
        }
        assert_eq!(elegidos, [Some(2), Some(3), None]);
    }

    #[test]
    fn este_mac_tiene_las_letras_que_se_ofrecen() {
        let hay = familias();
        for letra in *LETRAS {
            assert!(hay.iter().any(|f| f == letra), "{letra}");
        }
    }
}
