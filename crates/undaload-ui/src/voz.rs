//! Lo que se cuenta de las descargas a quien no ve la pantalla. Dos cosas a la vez: que cada fila se entienda de una
//! vez, y que lo que cambia se diga sin que la voz no calle. Por eso el nombre de una fila solo cambia cuando cambia
//! algo de verdad, y los avances se dicen de una sola descarga y de cuarto en cuarto. Quien quiera saberlo todo lo
//! pide: «Decir cómo van las descargas».

use rune::{El, Tx};
use undaload_engines::{EstadoDescarga, Transferencia};

use crate::descarga::{self, Hueco, Opcion, Que, Situacion};
use crate::entregar;
use crate::formato;
use crate::runtime::Orden;
use crate::state::{Fila, Pantalla, State};

/// Lo que le queda, como poco, a una descarga de la que se cuentan los avances: de una corta basta con el final.
const MERECE: u64 = 90;

/// Lo que se puede hacer con una fila sin entrar en ella, en el orden en que se ofrece. El resto está en su menú.
const SE_OFRECEN: [Que; 10] = [
    Que::Ver,
    Que::Jugar,
    Que::Instalar,
    Que::AbrirApp,
    Que::Arreglar,
    Que::Marcha,
    Que::Primera,
    Que::Abrir,
    Que::Finder,
    Que::Quitar,
];

#[derive(Debug, Default)]
pub struct Voz {
    /// Hay un lector de pantalla en marcha.
    se_oye: bool,
    /// Se ha quitado una descarga: el renglón al que pasa el teclado, para no volver al principio.
    sigue: Option<String>,
}

/// Cómo se llama una fila: de qué es y cómo está. Lo que cambia a cada momento va aparte, en [`detalle`]: la voz repite
/// un nombre cada vez que cambia.
pub(crate) fn nombre(s: &State, f: &Fila) -> String {
    format!("{}: {}", f.titulo(), como_esta(s, f))
}

fn como_esta(s: &State, f: &Fila) -> String {
    let con_parte = |que: &str| match decena(f.progreso) {
        0 => que.to_owned(),
        d => tf!("{que}, más del {d} %"),
    };
    match descarga::situacion(s, f) {
        Situacion::Bajando => con_parte(t!("descargando")),
        Situacion::EnPausa => con_parte(t!("en pausa")),
        Situacion::EnCola(_) => t!("en cola").to_owned(),
        Situacion::Comprobando => t!("comprobando lo que hay").to_owned(),
        Situacion::Terminada => t!("terminada").to_owned(),
        // Lo que le pasa, con las palabras que se leen en la fila.
        _ => descarga::frases(s, f, Hueco::Breve)
            .first()
            .map_or_else(String::new, |x| formato::minuscula(&x.texto)),
    }
}

/// Las decenas que lleva hechas.
fn decena(progreso: f64) -> u32 {
    (progreso.clamp(0.0, 99.9) / 10.0) as u32 * 10
}

/// Lo que se lee detrás del nombre si se espera un poco: la línea de la fila, entera, y el archivo que es.
pub(crate) fn detalle(s: &State, f: &Fila) -> String {
    let mut dicho: Vec<String> = descarga::frases(s, f, Hueco::Renglon)
        .into_iter()
        .map(|x| x.entera.unwrap_or(x.texto))
        .collect();
    dicho.push(f.nombre.clone());
    // Los puntos medios son para la vista: la voz los lee o los salta, según la lengua.
    dicho.join(". ").replace(" · ", ", ")
}

/// Le pone a una pieza de la fila lo que se puede hacer con ella, para el rotor de acciones de VoiceOver.
pub(crate) fn con_acciones(pieza: El, id: &str, opciones: &[Opcion]) -> El {
    SE_OFRECEN
        .into_iter()
        .filter_map(|que| descarga::ofrece(opciones, que))
        .fold(pieza, |pieza, o| {
            let (que, suya) = (o.que, id.to_owned());
            pieza.a11y_action(
                que.clave(),
                crate::idioma::dicho(o.nombre.trim_end_matches('…').to_owned()),
                move |s: &mut State, tx: &mut Tx| entregar::hacer(s, &suya, que, tx),
            )
        })
}

/// Se ha parado o seguido una desde su botón, que se queda con el teclado y cambia de nombre sin que se oiga.
pub(crate) fn al_ordenar(s: &mut State, orden: Orden, f: &Fila) {
    let titulo = f.titulo();
    let dicho = match orden {
        Orden::Pausar => tf!("En pausa: {titulo}"),
        Orden::Seguir => tf!("Sigue: {titulo}"),
        Orden::Primera => tf!("Será la siguiente: {titulo}"),
        Orden::Quitar | Orden::Papelera => return,
    };
    s.anuncios.push(dicho);
}

/// Se van esas: el teclado pasará a la que quede en su sitio.
pub(crate) fn al_quitar(s: &mut State, ids: &[String]) {
    if s.pantalla == Pantalla::Descargas
        && let Some(id) = ids.first()
    {
        s.voz.sigue = crate::elegidas::la_que_queda(s, id, ids);
    }
}

/// Lo que hay que anunciar. Un aviso ya se lee solo al salir: lo mismo, además como anuncio, se oiría dos veces.
pub(crate) fn por_decir(s: &mut State) -> Vec<String> {
    let mut dichos = std::mem::take(&mut s.anuncios);
    dichos.retain(|dicho| {
        let lo_dice = |a: &crate::errores::Aviso| {
            let resto = dicho.strip_prefix(a.texto.as_str());
            resto.is_some_and(|r| {
                r.is_empty()
                    || r.strip_prefix(": ")
                        .is_some_and(|r| formato::titulo(r) == a.detalle)
            })
        };
        !s.aviso.iter().chain(&s.avisos_detras).any(lo_dice)
    });
    dichos
}

impl Voz {
    /// ¿Hay un lector de pantalla en marcha?
    pub(crate) fn se_oye(&self) -> bool {
        self.se_oye
    }
}

/// En cada vuelta del reloj.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) {
    s.voz.se_oye = tx.system_screen_reader();
    if s.dialogo.is_none()
        && let Some(clave) = s.voz.sigue.take()
        // Con el ratón no hace falta: un aro que nadie ha pedido distrae.
        && (tx.focus_visible() || s.voz.se_oye)
    {
        tx.focus_when_shown_in(clave, "abrir-ficha", true);
    }
}

/// Dice por dónde va la descarga que se está mirando o, sin ninguna abierta, la única que baja. Al pasar cada cuarto, y
/// solo si le queda un rato: ni de varias a la vez, ni desde otra pantalla.
pub(crate) fn avances(s: &mut State, antes: &[Transferencia]) {
    if !s.voz.se_oye || s.pantalla != Pantalla::Descargas {
        return;
    }
    let mut bajan = s
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Descargando && !t.comprobando);
    let una = match &s.descarga_abierta {
        Some(abierta) => bajan.find(|t| t.infohash == *abierta),
        None => bajan.next().filter(|_| bajan.next().is_none()),
    };
    // Con el candado echado su fila no se ve: tampoco se nombra.
    let Some(t) = una.filter(|t| {
        s.fila_por_id(&t.infohash)
            .is_none_or(|f| crate::candado::deja_ver_la_fila(s, &f))
    }) else {
        return;
    };
    let llevaba = antes
        .iter()
        .find(|a| a.infohash == t.infohash)
        .map_or(t.progreso, |a| a.progreso);
    let queda = t.restante.unwrap_or_default();
    if cuarto(t.progreso) <= cuarto(llevaba) || queda < MERECE {
        return;
    }
    let dicho = tf!(
        "{}: {} %, quedan {}",
        s.titulo_de(&t.infohash, &t.nombre),
        cuarto(t.progreso) * 25,
        formato::duracion(queda)
    );
    s.anuncios.push(dicho);
}

fn cuarto(progreso: f64) -> u32 {
    (progreso.clamp(0.0, 99.9) / 25.0) as u32
}

/// Cómo van todas, en una frase. Se pide desde el menú Descargas y se ve además de oírse.
pub(crate) fn como_van(s: &State) -> String {
    let filas = s.filas_hechas();
    let vivas: Vec<&Fila> = filas.iter().filter(|f| !f.terminada()).collect();
    let de = |estado: EstadoDescarga| vivas.iter().filter(move |f| f.estado == estado);
    let cuantas = |estado: EstadoDescarga| formato::cantidad(de(estado).count() as u64);
    let bajando: Vec<&&Fila> = de(EstadoDescarga::Descargando).collect();
    let mut partes = Vec::new();
    if let [una] = bajando[..]
        && crate::candado::deja_ver_la_fila(s, una)
    {
        partes.push(tf!("{}, al {:.0} %", una.titulo(), una.progreso.floor()));
    } else if !bajando.is_empty() {
        partes.push(tf!(
            "{} descargando",
            formato::cantidad(bajando.len() as u64)
        ));
    }
    let a_la_vez: u64 = bajando.iter().filter_map(|f| f.velocidad).sum();
    if a_la_vez > 0 {
        partes.push(tf!("a {}", formato::velocidad(a_la_vez)));
    }
    if let Some(queda) = bajando.iter().filter_map(|f| f.restante).max() {
        partes.push(tf!("quedan {}", formato::duracion(queda)));
    }
    for (estado, dicho) in [
        (EstadoDescarga::EnCola, t!("en cola")),
        (EstadoDescarga::Pausada, t!("en pausa")),
        (EstadoDescarga::Error, t!("con error")),
    ] {
        if de(estado).next().is_some() {
            partes.push(format!("{} {dicho}", cuantas(estado)));
        }
    }
    if partes.is_empty() {
        t!("No hay ninguna descarga a medias").to_owned()
    } else {
        formato::mayuscula(&partes.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una(id: &str, progreso: f64, restante: Option<u64>) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: format!("Archivo {id}"),
            progreso,
            estado: EstadoDescarga::Descargando,
            tamano: Some(1 << 30),
            motor: undaload_engines::EngineKind::Rqbit,
            velocidad: None,
            restante,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn con(filas: Vec<Transferencia>) -> State {
        let mut s = State {
            pantalla: Pantalla::Descargas,
            transferencias: filas,
            ..State::default()
        };
        s.voz.se_oye = true;
        s
    }

    /// El asistente, un encargo y lo que termina sin permiso de avisos salían en el aviso y además se anunciaban.
    #[test]
    fn lo_que_ya_dice_el_aviso_no_se_anuncia_otra_vez() {
        use crate::state::Tono;
        let mut s = con(Vec::new());
        s.avisar(Tono::Bien, "Undine ha terminado");
        s.anuncios = vec!["Undine ha terminado".into(), "Sigue: Obra".into()];
        assert_eq!(por_decir(&mut s), ["Sigue: Obra"]);
        assert!(s.anuncios.is_empty());
        // Con su nombre debajo, y también si espera detrás de otro.
        s.avisar(
            Tono::Mal(crate::errores::Sujeto::LaApp),
            "Se ha llenado el disco",
        );
        s.avisar_de(Tono::Bien, "Descarga terminada", "Obra");
        s.anuncios = vec![
            "Descarga terminada: Obra".into(),
            "Descarga terminada: Otra".into(),
        ];
        assert_eq!(por_decir(&mut s), ["Descarga terminada: Otra"]);
    }

    #[test]
    fn el_nombre_de_una_fila_no_cambia_con_cada_punto() {
        assert_eq!(
            [0.0, 9.9, 10.0, 64.2, 69.9, 100.0].map(decena),
            [0, 0, 10, 60, 60, 90]
        );
    }

    /// Cada cuarto y una sola vez, de una sola descarga, y nada si acaba enseguida o no lo oye nadie.
    #[test]
    fn los_avances_se_dicen_de_cuarto_en_cuarto() {
        let antes = [una("a", 49.0, Some(600))];
        let mut s = con(vec![una("a", 50.5, Some(590))]);
        avances(&mut s, &antes);
        assert_eq!(s.anuncios.len(), 1);
        assert!(s.anuncios[0].contains("50 %"), "{:?}", s.anuncios);

        let casi = [una("a", 50.5, Some(590))];
        let mut s = con(vec![una("a", 60.0, Some(400))]);
        avances(&mut s, &casi);
        assert!(s.anuncios.is_empty(), "sigue en el mismo cuarto");

        let mut s = con(vec![una("a", 50.5, Some(20))]);
        avances(&mut s, &antes);
        assert!(s.anuncios.is_empty(), "acaba enseguida");

        let mut s = con(vec![una("a", 50.5, Some(590)), una("b", 3.0, Some(590))]);
        avances(&mut s, &antes);
        assert!(s.anuncios.is_empty(), "de varias a la vez, ninguna");
        s.descarga_abierta = Some("a".to_owned());
        avances(&mut s, &antes);
        assert_eq!(s.anuncios.len(), 1, "salvo la que se mira");

        let mut s = con(vec![una("a", 50.5, Some(590))]);
        s.voz.se_oye = false;
        avances(&mut s, &antes);
        assert!(s.anuncios.is_empty());
    }

    /// Se oye en alto y delante de cualquiera: que hay una descarga se dice, y cuál es, no.
    #[test]
    fn con_el_candado_echado_no_se_nombra_lo_de_adultos() {
        let antes = [una("a", 49.0, Some(600))];
        let mut s = con(vec![una("a", 50.5, Some(590))]);
        crate::continuar::marcar_adulta(&mut s, "a");
        assert!(como_van(&s).contains("Archivo a"), "con él abierto, sí");
        s.preferencias.con_candado = true;
        let dicho = como_van(&s);
        assert!(!dicho.contains("Archivo a"), "{dicho}");
        assert!(dicho.starts_with("1 descargando"), "{dicho}");
        avances(&mut s, &antes);
        assert!(s.anuncios.is_empty(), "{:?}", s.anuncios);
    }

    #[test]
    fn se_dice_como_van_todas_de_una_vez() {
        assert_eq!(
            como_van(&State::default()),
            "No hay ninguna descarga a medias"
        );
        let mut parada = una("c", 10.0, None);
        parada.estado = EstadoDescarga::Error;
        let s = con(vec![
            una("a", 50.0, Some(120)),
            una("b", 3.0, Some(600)),
            parada,
        ]);
        let dicho = como_van(&s);
        assert!(dicho.starts_with("2 descargando"), "{dicho}");
        assert!(
            dicho.contains("quedan 10 min") && dicho.ends_with("1 con error"),
            "{dicho}"
        );
    }
}
