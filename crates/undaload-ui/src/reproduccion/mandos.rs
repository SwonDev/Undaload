//! Lo que se puede hacer mientras se ve algo: una sola tabla de la que salen el menú «Reproducción», el del
//! botón derecho sobre la imagen, las teclas y la ayuda, para que no digan cosas distintas.
//!
//! Lo que depende de lo que se ve (capítulos, salidas de sonido) se añade al abrir el menú del botón derecho.

use rune::{Key, KeyEvent, PopupAnchor, Tx};
use undaload_reproductor::{Orden, Sentido, Tipo};

use super::{
    Fase, PASO_DESFASE, PASO_LARGO, PASO_RETRASO, PASO_TAMANO, Viendo, alternar_pantalla,
    alternar_pausa, alternar_silencio, aspecto, capitulos, captura, captura::Para, detras, guardar,
    ir_a, medidas, montajes, mover_desfase, mover_subtitulos, mover_velocidad, otras,
    poner_volumen, repetir, revelado, revelado::Voz, sacar, salidas, saltos, se_puede_sacar,
    siguiente_pista, subtitulos, tele, traer, tramos, ver_anterior, ver_siguiente,
};
use crate::errores::Sujeto;
use crate::formato;
use crate::icons;
use crate::llegar::atajos;
use crate::menus::{self, Hoja, Linea, Sobre};
use crate::state::State;

/// Lo que se avanza o retrocede con J y L.
pub const SALTO_LARGO: f64 = 30.0;
/// Lo mismo con las flechas y Mayúsculas.
const SALTO_FINO: f64 = 1.0;
/// Saltos que se ofrecen para las flechas.
pub const SALTOS: [u16; 6] = [5, 10, 15, 30, 45, 60];

/// Una cosa que se puede hacer con lo que se ve.
pub struct Mando {
    pub id: &'static str,
    /// Como se ofrece en los menús.
    pub nombre: &'static str,
    /// Su tecla, sola: `⇧R` es con Mayúsculas y `⌥←`, con Opción. Vacía, no tiene.
    pub tecla: &'static str,
    /// Lo que se cuenta de él en la ayuda, si su nombre se queda corto.
    pub ayuda: &'static str,
    pub hacer: fn(&mut State, &mut Tx),
    /// Para lo que se marca: si ahora está puesto.
    pub marcado: Option<fn(&State) -> bool>,
    /// Con lo que se ve ahora tiene sentido.
    pub sirve: fn(&State, &Viendo) -> bool,
    /// Va separado de lo anterior.
    pub separado: bool,
    /// Sale en los menús. Lo demás solo tiene tecla.
    pub en_menu: bool,
}

const fn mando(
    id: &'static str,
    nombre: &'static str,
    tecla: &'static str,
    hacer: fn(&mut State, &mut Tx),
) -> Mando {
    Mando {
        id,
        nombre,
        tecla,
        ayuda: "",
        hacer,
        marcado: None,
        sirve: |_, _| true,
        separado: false,
        en_menu: true,
    }
}

impl Mando {
    const fn marca(mut self, marcado: fn(&State) -> bool) -> Self {
        self.marcado = Some(marcado);
        self
    }

    const fn si(mut self, sirve: fn(&State, &Viendo) -> bool) -> Self {
        self.sirve = sirve;
        self
    }

    const fn separado(mut self) -> Self {
        self.separado = true;
        self
    }

    const fn solo_tecla(mut self) -> Self {
        self.en_menu = false;
        self
    }

    const fn en_la_ayuda(mut self, que: &'static str) -> Self {
        self.ayuda = que;
        self
    }

    /// ¿Es la suya? Con la que hay que escribir con ⌥ en algunos teclados, también así.
    fn es(&self, s: &State, ev: &KeyEvent) -> bool {
        let suya = atajos::de_mando(&s.preferencias, self);
        if suya.is_empty() {
            return false;
        }
        let mut tecla = suya;
        let mut lleva = |signo: char| {
            let sin = tecla.strip_prefix(signo);
            tecla = sin.unwrap_or(tecla);
            sin.is_some()
        };
        let (opcion, mayusculas, orden) = (lleva('⌥'), lleva('⇧'), lleva('⌘'));
        let pulsada = match &ev.key {
            Key::Command(c) => Some(c.to_lowercase().to_string()),
            _ => letra(ev),
        };
        let Some(letra) = pulsada else {
            return false;
        };
        // Con ⌥ también se escriben signos: en una letra no dice nada.
        let con_opcion = ev.mods.alt && !matches!(ev.key, Key::Text(_));
        (es_signo(tecla) || ev.mods.shift == mayusculas)
            && con_opcion == opcion
            && ev.mods.cmd == orden
            && letra == tecla.to_lowercase()
    }
}

/// La tecla sola, como se escribe en la tabla y en minúscula.
pub(crate) fn letra(ev: &KeyEvent) -> Option<String> {
    Some(match &ev.key {
        Key::Text(t) => t.to_lowercase(),
        Key::Left => "←".to_owned(),
        Key::Right => "→".to_owned(),
        Key::Up => "↑".to_owned(),
        Key::Down => "↓".to_owned(),
        Key::PageUp => "⇞".to_owned(),
        Key::PageDown => "⇟".to_owned(),
        _ => return None,
    })
}

/// Un signo ya lleva dentro sus Mayúsculas: en cada teclado está en un sitio.
pub(crate) fn es_signo(tecla: &str) -> bool {
    let mut letras = tecla.chars();
    matches!((letras.next(), letras.next()), (Some(c), None) if c.is_ascii_punctuation())
}

/// Lleva una tecla de las que no se usan solas, y ningún mando la quiere: es de otro sitio.
pub(super) fn de_otros(s: &State, ev: &KeyEvent) -> bool {
    // En muchos teclados, los corchetes se escriben con la tecla Opción.
    let con_opcion = ev.mods.alt && !matches!(&ev.key, Key::Text(t) if t == "[" || t == "]");
    ev.mods.ctrl || (con_opcion || ev.mods.cmd) && !MANDOS.iter().any(|m| m.es(s, ev))
}

fn con_video(_: &State, v: &Viendo) -> bool {
    v.enviable() && !v.en_la_tele()
}

/// Con el sonido sin tocar no se le puede hacer nada.
fn con_sonido(s: &State, v: &Viendo) -> bool {
    con_video(s, v) && !s.preferencias.cine.sin_tocar && v.de(Tipo::Audio).next().is_some()
}

fn aqui(_: &State, v: &Viendo) -> bool {
    !v.en_la_tele()
}

/// Sube o baja el volumen y dice en cuánto queda.
fn mover_volumen(s: &mut State, cuanto: f64) {
    let actual = tele::sonido(s).map(|(v, _)| f64::from(v));
    poner_volumen(s, actual.unwrap_or(0.0) + cuanto, true);
    // La tele que no deja moverlo ya ha dicho con qué se cambia.
    if actual.is_some()
        && let Some((queda, _)) = tele::sonido(s)
        && let Some(v) = &mut s.viendo
    {
        v.decir(tf!("Volumen: {queda:.0} %"));
    }
}

/// Los números van a esa décima parte: el 5, a la mitad.
fn ir_por_decimas(s: &mut State, ev: &KeyEvent) -> bool {
    let Key::Text(t) = &ev.key else { return false };
    let Some(cifra) = t.parse::<u8>().ok().filter(|_| t.len() == 1) else {
        return false;
    };
    let dura = s.viendo.as_ref().filter(|v| !v.es_musica());
    let dura = dura.and_then(|v| v.duracion).filter(|d| *d > 0.0);
    // En algún teclado se escriben con Mayúsculas.
    let Some(dura) = dura.filter(|_| !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt)) else {
        return false;
    };
    s.cine.tocado();
    super::ir_a(s, dura * f64::from(cifra) / 10.0, true);
    decir_por_donde(s);
    true
}

/// Avanza o retrocede y dice adónde.
fn saltar(s: &mut State, segundos: f64) {
    super::saltar(s, segundos);
    decir_por_donde(s);
}

/// En la ventana flotante no hay reloj, y con los controles apagados tampoco.
fn decir_por_donde(s: &mut State) {
    if let Some(v) = s
        .viendo
        .as_mut()
        .filter(|v| !v.es_musica() && v.espera_a_que_llegue().is_none())
    {
        let por = formato::reloj(v.ahora() as u64);
        v.decir(match v.duracion {
            Some(dura) => tf!("{por} de {}", formato::reloj(dura as u64)),
            None => por,
        });
    }
}

/// Con el vídeo en marcha, la coma y el punto cambian la velocidad; en pausa, van de imagen en imagen.
fn coma(s: &mut State, sentido: Sentido) {
    let en_pausa = s
        .viendo
        .as_ref()
        .is_some_and(|v| v.pausa && v.ofrece.is_none() && v.enviable() && !v.en_la_tele());
    if en_pausa {
        fotograma(s, sentido);
    } else {
        mover_velocidad(s, if sentido == Sentido::Atras { -1 } else { 1 });
    }
}

/// Va a la imagen siguiente o a la anterior. Se queda en pausa.
pub fn fotograma(s: &mut State, sentido: Sentido) {
    let Some(v) = s
        .viendo
        .as_mut()
        .filter(|v| v.enviable() && !v.en_la_tele())
    else {
        return;
    };
    if !v.pausa {
        v.pausa = true;
    }
    v.acabado = false;
    v.ordenar(Orden::Fotograma(sentido));
}

/// Los segundos que saltan las flechas y los botones.
pub fn salto(s: &State) -> f64 {
    f64::from(s.preferencias.cine.salto)
}

/// Todos, en el orden en que salen en los menús.
pub const MANDOS: &[Mando] = &[
    mando("cine-pausa", "Pausar o seguir", " ", |s, _| alternar_pausa(s)),
    mando("cine-pausa-k", "Pausar o seguir", "K", |s, _| {
        alternar_pausa(s);
    })
    .solo_tecla(),
    mando("cine-siguiente", "Ver el siguiente", "N", |s, _| {
        ver_siguiente(s);
    })
    .si(|_, v| v.siguiente.is_some()),
    mando("cine-anterior", "Ver el anterior", "⇧N", |s, _| {
        ver_anterior(s);
    })
    .si(|_, v| v.anterior.is_some())
    .en_la_ayuda("Volver al principio; si acaba de empezar, ver el anterior"),
    mando("cine-tramo", "Saltar la cabecera", "E", |s, _| {
        tramos::saltar(s);
    })
    .si(|_, v| tramos::se_puede(v).is_some())
    .en_la_ayuda("Saltar la cabecera, el resumen o los créditos"),
    mando("cine-solas", "Saltar siempre su cabecera", "", |s, _| {
        tramos::alternar_solas(s);
    })
    .si(|_, v| tramos::puede_llevar(v))
    .marca(tramos::solas),
    mando("cine-minuto", "Ir a un minuto…", "", |s, tx| {
        capitulos::pedir_minuto(s, tx);
    })
    .si(|s, v| v.duracion.is_some() && !s.cine.en_otra)
    .en_la_ayuda("Ir a un minuto")
    .separado(),
    mando("cine-capitulo-antes", "Capítulo anterior", "[", |s, _| {
        capitulos::saltar(s, -1);
    })
    .si(|_, v| v.capitulos.len() > 1),
    mando("cine-capitulo", "Capítulo siguiente", "]", |s, _| {
        capitulos::saltar(s, 1);
    })
    .si(|_, v| v.capitulos.len() > 1),
    mando("cine-capitulo-antes-pagina", "Capítulo anterior", "⇞", |s, _| {
        capitulos::saltar(s, -1);
    })
    .solo_tecla(),
    mando("cine-capitulo-pagina", "Capítulo siguiente", "⇟", |s, _| {
        capitulos::saltar(s, 1);
    })
    .solo_tecla(),
    mando("cine-imagen-antes", "Imagen anterior", "", |s, _| {
        fotograma(s, Sentido::Atras);
    })
    .si(con_video),
    mando("cine-imagen", "Imagen siguiente", "", |s, _| {
        fotograma(s, Sentido::Adelante);
    })
    .si(con_video),
    mando("cine-trozo", "Repetir un trozo", "R", |s, _| {
        repetir::marcar(s);
    })
    .si(aqui)
    .marca(repetir::hay_trozo)
    .en_la_ayuda("Repetir un trozo: la primera vez marca dónde empieza; la segunda, dónde acaba; la tercera lo quita")
    .separado(),
    mando("cine-entero", "Repetir entero", "⇧R", |s, _| {
        repetir::alternar_entero(s);
    })
    .si(aqui)
    .marca(repetir::entero)
    .en_la_ayuda("Repetirlo entero"),
    mando("cine-revelado", "Imagen…", "V", |s, _| {
        revelado::alternar_panel(s);
    })
    .si(|s, v| con_video(s, v) && !s.cine.en_otra)
    .en_la_ayuda("Luz, color, forma y giro de la imagen")
    .separado(),
    mando("cine-traer", "Poner subtítulos…", "", |s, _| {
        traer::abrir(s);
    })
    .si(|s, v| traer::se_puede(v) && !v.en_la_tele() && !s.cine.en_otra)
    .en_la_ayuda("Poner los de otro archivo o sacarlos del sonido"),
    mando("cine-llenar", "Llenar la pantalla", "⇧F", |s, _| {
        revelado::alternar_llenar(s);
    })
    .si(con_video)
    .marca(|s| revelado::actual(s).llenar)
    .en_la_ayuda("Llenar la pantalla, o verlo entero"),
    mando("cine-claras", "Voces más claras", "", |s, _| {
        revelado::alternar_voces(s, Voz::Claras);
    })
    .si(con_sonido)
    .marca(|s| s.preferencias.cine.voces.claras),
    mando("cine-noche", "Volumen parejo, para la noche", "", |s, _| {
        revelado::alternar_voces(s, Voz::Noche);
    })
    .si(con_sonido)
    .marca(|s| s.preferencias.cine.voces.noche),
    mando("cine-copiar", "Copiar la imagen", "C", |s, _| {
        captura::pedir(s, Para::Copiar);
    })
    .si(con_video)
    .separado(),
    mando("cine-guardar", "Guardar la imagen", "⇧C", |s, _| {
        captura::pedir(s, Para::Guardar);
    })
    .si(con_video),
    mando("cine-leer", "Copiar el texto que se ve", "T", |s, _| {
        captura::pedir(s, Para::Leer);
    })
    .si(con_video)
    .en_la_ayuda("Copiar el texto que se ve en la imagen"),
    mando("cine-pantalla", "Pantalla completa", "F", alternar_pantalla).separado(),
    mando("cine-sacar", "Ventana flotante", "P", sacar)
        .si(|s, _| se_puede_sacar(s) && !s.cine.en_otra),
    mando("cine-otra", "Abrir en otra ventana", "O", otras::sacar)
        .si(|s, _| otras::se_puede(s))
    .en_la_ayuda("Llevarlo a otra ventana, para ver varios a la vez"),
    mando("cine-cola", "Lo que viene después", "Q", |s, _| {
        detras::alternar_lista(s);
    })
    .si(|s, v| !v.de_audio && !s.cine.en_otra)
    .marca(|s| s.cine.lista)
    .en_la_ayuda("Lo que viene después, para ordenarlo"),
    mando("cine-datos", "Datos técnicos", "I", |s, _| {
        medidas::alternar(s);
    })
    .si(|s, v| con_video(s, v) && !s.cine.en_otra)
    .marca(|s| s.viendo.as_ref().is_some_and(|v| v.medidas.is_some()))
    .en_la_ayuda("Datos técnicos de lo que se ve"),
    // Lo de siempre: solo teclas, que en la pantalla ya tiene su botón.
    mando("cine-atras", "Atrasar", "←", |s, _| {
        let n = salto(s);
        saltar(s, -n);
    })
    .solo_tecla(),
    mando("cine-adelante", "Adelantar", "→", |s, _| {
        let n = salto(s);
        saltar(s, n);
    })
    .solo_tecla(),
    mando("cine-atras-fino", "Atrasar un segundo", "⇧←", |s, _| saltar(s, -SALTO_FINO))
        .solo_tecla(),
    mando("cine-adelante-fino", "Adelantar un segundo", "⇧→", |s, _| {
        saltar(s, SALTO_FINO);
    })
    .solo_tecla(),
    mando("cine-atras-largo", "Atrasar treinta segundos", "J", |s, _| saltar(s, -SALTO_LARGO))
        .solo_tecla(),
    mando("cine-adelante-largo", "Adelantar treinta segundos", "L", |s, _| {
        saltar(s, SALTO_LARGO);
    })
    .solo_tecla(),
    mando("cine-frase-antes", "Volver al principio de la frase, o a la de antes", "⌥←", |s, _| {
        saltos::frase(s, Sentido::Atras);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-frase", "Ir a la frase siguiente", "⌥→", |s, _| {
        saltos::frase(s, Sentido::Adelante);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-volver", "Volver a donde estabas antes del salto", "⌘Z", |s, _| saltos::volver(s))
        .solo_tecla(),
    mando("cine-coma", "Más despacio; en pausa, imagen anterior", ",", |s, _| coma(s, Sentido::Atras))
        .solo_tecla(),
    mando("cine-punto", "Más deprisa; en pausa, imagen siguiente", ".", |s, _| coma(s, Sentido::Adelante)).solo_tecla(),
    // Las de casi todas partes, además de las de aquí.
    mando("cine-menos-veloz", "Más despacio", "<", |s, _| mover_velocidad(s, -1)).solo_tecla(),
    mando("cine-mas-veloz", "Más deprisa", ">", |s, _| mover_velocidad(s, 1)).solo_tecla(),
    mando("cine-datos-orden", "Datos técnicos", "⌘I", |s, _| medidas::alternar(s))
        .si(|s, v| con_video(s, v) && !s.cine.en_otra)
        .solo_tecla(),
    mando("cine-sube", "Subir el volumen; pasado el 100 %, lo refuerza hasta el 200 %", "↑", |s, _| {
        mover_volumen(s, 5.0);
    })
    .solo_tecla(),
    mando("cine-baja", "Bajar el volumen", "↓", |s, _| {
        mover_volumen(s, -5.0);
    })
    .solo_tecla(),
    mando("cine-silencio", "Quitar o poner el sonido", "M", |s, _| alternar_silencio(s)).solo_tecla(),
    mando("cine-pista", "Otro sonido", "A", |s, _| {
        siguiente_pista(s, Tipo::Audio);
    })
    .solo_tecla(),
    mando("cine-subtitulos", "Otros subtítulos", "S", |s, _| {
        let sin_ninguno = s.viendo.as_ref().is_some_and(traer::hace_falta);
        if sin_ninguno && !s.cine.en_otra {
            traer::abrir(s);
        } else {
            siguiente_pista(s, Tipo::Subtitulos);
        }
    })
    .solo_tecla(),
    mando("cine-con-subtitulos", "Poner o quitar los subtítulos", "U", |s, _| {
        super::alternar_subtitulos(s);
    })
    .solo_tecla(),
    mando("cine-descripcion", "Poner o quitar la audiodescripción", "D", |s, _| {
        super::alternar_descripcion(s);
    })
    .solo_tecla(),
    mando("cine-segundos", "Unos segundos subtítulos, arriba", "⇧S", |s, _| {
        aspecto::siguiente_segundo(s);
    })
    .solo_tecla()
    .en_la_ayuda("Unos segundos subtítulos, arriba"),
    mando("cine-antes", "Adelantar los subtítulos", "Z", |s, _| {
        mover_subtitulos(s, -PASO_RETRASO);
    })
    .solo_tecla(),
    mando("cine-despues", "Retrasar los subtítulos", "X", |s, _| {
        mover_subtitulos(s, PASO_RETRASO);
    })
    .solo_tecla(),
    mando("cine-antes-largo", "Adelantar los subtítulos un segundo", "⇧Z", |s, _| {
        mover_subtitulos(s, -PASO_LARGO);
    })
    .solo_tecla(),
    mando("cine-despues-largo", "Retrasar los subtítulos un segundo", "⇧X", |s, _| {
        mover_subtitulos(s, PASO_LARGO);
    })
    .solo_tecla(),
    mando("cine-letra-mas", "Subtítulos más grandes", "+", |s, _| {
        subtitulos::agrandar(s, PASO_TAMANO);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-letra-menos", "Subtítulos más pequeños", "-", |s, _| {
        subtitulos::agrandar(s, -PASO_TAMANO);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-subir-subtitulos", "Subir los subtítulos", "⇧↑", |s, _| {
        subtitulos::subir(s, aspecto::PASO_ALTURA);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-bajar-subtitulos", "Bajar los subtítulos", "⇧↓", |s, _| {
        subtitulos::subir(s, -aspecto::PASO_ALTURA);
    })
    .si(aqui)
    .solo_tecla(),
    mando("cine-desfase-antes", "Adelantar el sonido", "G", |s, _| {
        mover_desfase(s, -PASO_DESFASE);
    })
    .solo_tecla(),
    mando("cine-desfase", "Retrasar el sonido", "H", |s, _| {
        mover_desfase(s, PASO_DESFASE);
    })
    .solo_tecla(),
    mando("cine-desfase-antes-fino", "Adelantar el sonido, para afinar", "⇧G", |s, _| {
        mover_desfase(s, -super::desfase::PASO_FINO);
    })
    .solo_tecla(),
    mando("cine-desfase-fino", "Retrasar el sonido, para afinar", "⇧H", |s, _| {
        mover_desfase(s, super::desfase::PASO_FINO);
    })
    .solo_tecla(),
];

/// Hace lo de esa tecla. Dice si era de alguno.
pub(super) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.viendo.as_ref().is_some_and(|v| montajes::tecla(v, ev)) {
        s.cine.tocado();
        return true;
    }
    // Si la persona ha puesto un número a otra cosa, manda lo suyo.
    let Some(m) = MANDOS.iter().find(|m| m.es(s, ev)) else {
        return ir_por_decimas(s, ev);
    };
    s.cine.tocado();
    if s.viendo.as_ref().is_some_and(|v| (m.sirve)(s, v)) {
        (m.hacer)(s, tx);
    }
    true
}

/// Lo hace desde un menú, o dice por qué no.
pub fn hacer(s: &mut State, id: &str, tx: &mut Tx) {
    let Some(m) = MANDOS.iter().find(|m| m.id == id) else {
        return;
    };
    s.cine.tocado();
    match s.viendo.as_ref().filter(|v| v.fase == Fase::Abierto) {
        None => s.avisar(
            crate::state::Tono::Mal(Sujeto::LaApp),
            t!("Abre antes un vídeo"),
        ),
        Some(v) if (m.sirve)(s, v) => (m.hacer)(s, tx),
        Some(_) => {
            if let Some(v) = &mut s.viendo {
                v.decir(t!("Con esto no se puede"));
            }
        }
    }
}

const CAPITULO: &str = "capitulo:";
const SALIDA: &str = "salida:";
const DORMIR: &str = "dormir:";
const SALTAR: &str = "saltar:";

/// Un mando como línea de un menú, si con lo que se ve sirve. También los que solo tienen tecla.
pub(super) fn linea(s: &State, id: &str) -> Option<Linea> {
    let v = s.viendo.as_ref()?;
    let m = MANDOS
        .iter()
        .find(|m| m.id == id)
        .filter(|m| (m.sirve)(s, v))?;
    let mut l = Linea::nueva(m.id, undaload_idioma::texto(m.nombre));
    l.tecla = atajos::sola(atajos::de_mando(&s.preferencias, m));
    Some(l)
}

/// Lo que se ofrece en el menú de lo que se ve. Dónde va cada cosa lo dice la tabla de los menús.
pub(crate) fn lineas(s: &State) -> Vec<Linea> {
    let Some(v) = &s.viendo else {
        return Vec::new();
    };
    // En los créditos, saltarlos es ver el siguiente: con decirlo una vez basta.
    let ya_se_dice = tramos::se_puede(v) == Some(t!("Ver el siguiente"));
    let sirven = MANDOS
        .iter()
        .filter(|m| m.en_menu && (m.sirve)(s, v))
        .filter(|m| m.id != "cine-siguiente" || !ya_se_dice);
    let mut hay: Vec<Linea> = sirven
        .map(|m| {
            let nombre = match m.id {
                "cine-pausa" if v.parado() => t!("Continuar"),
                "cine-pausa" => t!("Pausar"),
                "cine-trozo" => repetir::siguiente_paso(s),
                "cine-tramo" => tramos::se_puede(v).unwrap_or(m.nombre),
                _ => m.nombre,
            };
            let nombre = undaload_idioma::texto(nombre);
            let mut l = Linea::nueva(m.id, nombre);
            l.icono = match m.id {
                "cine-pausa" if v.parado() => Some(&icons::SEGUIR),
                "cine-tramo" if nombre == undaload_idioma::texto(t!("Ver el siguiente")) => {
                    Some(&icons::SIGUIENTE)
                }
                _ => None,
            };
            l.marcada = m.marcado.map(|puesto| puesto(s));
            l.tecla = atajos::sola(atajos::de_mando(&s.preferencias, m));
            l
        })
        .collect();
    let mut abre = |id: &str, nombre: &str, grupos: Vec<Vec<Linea>>| {
        let mut l = Linea::nueva(id, nombre);
        l.dentro = Some(Hoja::con_grupos(grupos));
        hay.push(l);
    };
    if v.capitulos.len() > 1 {
        let ahora = capitulos::actual(v);
        let suyos = v.capitulos.iter().enumerate().map(|(i, c)| {
            let cuando = formato::reloj(c.desde as u64);
            let nombre = format!("{} · {cuando}", capitulos::nombre(v, i));
            Linea::nueva(format!("{CAPITULO}{}", c.desde), nombre).marcada(ahora == Some(i))
        });
        abre("capitulos", t!("Capítulos"), vec![suyos.collect()]);
    }
    if let Some((titulo, suyos)) = montajes::lineas(v) {
        abre("montajes", titulo, vec![suyos]);
    }
    if let Some(suyos) = guardar::lineas(s, v) {
        abre("guardar", t!("Guardar una copia"), suyos);
    }
    if !v.en_la_tele() {
        let elegida = s.preferencias.cine.salida.as_ref().map(|x| x.id.as_str());
        let suyas = s.salidas.todas.iter().map(|x| {
            Linea::nueva(format!("{SALIDA}{}", x.id), x.nombre.clone())
                .marcada(elegida == Some(&x.id))
        });
        let del_mac = Linea::nueva(SALIDA, t!("Por donde suene el Mac")).marcada(elegida.is_none());
        abre(
            "salidas",
            t!("Suena por"),
            vec![vec![del_mac], suyas.collect()],
        );
    }
    abre(
        "parar",
        &detras::cuando_para(s).unwrap_or_else(|| t!("Parar solo").to_owned()),
        cuando_parar(s, v),
    );
    let puesto = s.preferencias.cine.salto;
    let saltos = SALTOS
        .iter()
        .map(|n| Linea::nueva(format!("{SALTAR}{n}"), tf!("{n} segundos")).marcada(*n == puesto));
    abre("saltos", t!("Las flechas saltan"), vec![saltos.collect()]);
    hay
}

/// Cuándo se para solo, para quien se duerme.
fn cuando_parar(s: &State, v: &Viendo) -> Vec<Vec<Linea>> {
    use crate::musica::Dormir;
    let dentro_de = detras::MINUTOS.iter().map(|minutos| {
        Linea::nueva(
            format!("{DORMIR}{minutos}"),
            tf!("Dentro de {minutos} minutos"),
        )
    });
    let mut al_acabar = vec![
        Linea::nueva(format!("{DORMIR}este"), t!("Al acabar este"))
            .marcada(s.musica.dormir == Some(Dormir::AlAcabar)),
    ];
    if v.capitulos.len() > 1 {
        al_acabar.push(
            Linea::nueva(format!("{DORMIR}capitulo"), t!("Al acabar el capítulo"))
                .marcada(matches!(s.musica.dormir, Some(Dormir::AlCapitulo(_)))),
        );
    }
    let noche = s.preferencias.cine.noche;
    al_acabar.push(
        Linea::nueva(
            format!("{DORMIR}noche"),
            tf!("Cada noche, a los {} min", noche.minutos),
        )
        .marcada(noche.siempre),
    );
    vec![
        vec![Linea::nueva(DORMIR, t!("No parar solo")).marcada(s.musica.dormir.is_none())],
        dentro_de.collect(),
        al_acabar,
    ]
}

/// Abre el menú donde se ha pulsado.
pub fn abrir_menu(s: &mut State, donde: impl Into<PopupAnchor>, tx: &mut Tx) {
    if s.viendo.as_ref().is_none_or(|v| v.fase != Fase::Abierto) {
        return;
    }
    s.cine.tocado();
    menus::abrir(s, Sobre::Cine, donde, tx);
}

pub(crate) fn elegir(s: &mut State, elegido: &str, tx: &mut Tx) {
    if let Some(desde) = elegido.strip_prefix(CAPITULO) {
        if let Ok(desde) = desde.parse() {
            ir_a(s, desde, true);
        }
    } else if let Some(id) = elegido.strip_prefix(SALIDA) {
        salidas::elegir(s, (!id.is_empty()).then_some(id));
    } else if let Some(cuando) = elegido.strip_prefix(DORMIR) {
        detras::parar(s, cuando);
    } else if let Some(n) = elegido.strip_prefix(SALTAR) {
        if let Ok(n) = n.parse() {
            crate::runtime::preferir(s, |p| p.cine.salto = n);
        }
    } else if !montajes::elegir(s, elegido) && !guardar::elegir(s, elegido) {
        hacer(s, elegido, tx);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use rune::Mods;

    use super::*;

    fn pulsa(texto: &str, mods: Mods) -> KeyEvent {
        KeyEvent {
            key: Key::Text(texto.into()),
            mods,
        }
    }

    #[test]
    fn ningun_mando_repite_nombre_ni_tecla() {
        let mut ids = HashSet::new();
        let mut teclas = HashSet::new();
        for m in MANDOS {
            assert!(ids.insert(m.id), "{}", m.id);
            assert!(m.tecla.is_empty() || teclas.insert(m.tecla), "{}", m.tecla);
            assert!(!m.en_menu || !m.nombre.is_empty(), "{} sin nombre", m.id);
            assert!(
                m.en_menu || !m.tecla.is_empty(),
                "a {} no se llega de ninguna forma",
                m.id
            );
        }
    }

    #[test]
    fn los_numeros_van_a_esa_decima_parte() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(1, "a", 0, std::path::Path::new("a.mkv"));
        v.mostrar(100.0, 3_600.0, 0.5);
        s.viendo = Some(v);
        let mut tx = Tx::default();
        for (cifra, donde) in [("5", 1_800.0), ("0", 0.0), ("9", 3_240.0)] {
            assert!(tecla(&mut s, &pulsa(cifra, Mods::default()), &mut tx));
            assert_eq!(s.viendo.as_ref().map(Viendo::ahora), Some(donde));
        }
        let con_orden = Mods {
            cmd: true,
            ..Mods::default()
        };
        assert!(
            !tecla(&mut s, &pulsa("5", con_orden), &mut tx),
            "⌘5 es de otro"
        );
        assert!(MANDOS.iter().all(|m| m.tecla.parse::<u8>().is_err()));
        // Sin saber cuánto dura no hay a dónde ir.
        s.viendo.as_mut().expect("abierto").duracion = None;
        assert!(!tecla(&mut s, &pulsa("5", Mods::default()), &mut tx));
    }

    #[test]
    fn los_corchetes_valen_como_los_escriba_cada_teclado() {
        let s = State::default();
        let de = |ev: &KeyEvent| MANDOS.iter().find(|m| m.es(&s, ev)).map(|m| m.id);
        let con_opcion = Mods {
            alt: true,
            ..Mods::default()
        };
        assert_eq!(de(&pulsa("[", con_opcion)), Some("cine-capitulo-antes"));
        assert_eq!(de(&pulsa("]", Mods::default())), Some("cine-capitulo"));
        let mayusculas = Mods {
            shift: true,
            ..Mods::default()
        };
        assert_eq!(de(&pulsa("R", mayusculas)), Some("cine-entero"));
        assert_eq!(de(&pulsa("r", Mods::default())), Some("cine-trozo"));
    }
}
