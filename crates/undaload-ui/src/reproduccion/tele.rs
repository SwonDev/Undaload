//! Lo que se está viendo, en una tele o un altavoz de casa: buscarlos, elegir uno y seguirlo desde aquí.
//!
//! Hay una sola lista. Las de Apple solo las enseña macOS, así que ocupan una fila que lleva a la
//! suya; lo demás lo lleva un [`Mando`]. Nada se convierte ni se abre a la red de casa hasta que se elige.

use std::time::Duration;

use rune::Tx;
use undaload_engines::para_tele::{ConSubtitulos, Nivel, Sacados};
use undaload_engines::tele::{
    self, Admite, Busqueda, Clase, Estado, Fase, Hallazgo, Mando, Tele, Traba,
};
use undaload_reproductor::{Orden, Tipo};

use super::{EnTele, FaseTele, Viendo, preparar_tele, volver_de_la_tele};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{Evento, preferir};
use crate::state::{Rol, State, Tono};

/// Cada cuánto se mira cómo va.
const MIRADA: f64 = 0.25;
/// Lo que se espera a que la tele se entere de que se cierra la app.
pub(crate) const DESPEDIDA: Duration = Duration::from_millis(1_500);

/// La lista de teles mientras está abierta. Al soltarla se deja de preguntar.
#[derive(Debug, Default)]
pub struct Buscando {
    numero: u64,
    _busqueda: Option<Busqueda>,
    /// Lo encontrado hasta ahora.
    pub hallazgo: Hallazgo,
    /// Antes de buscar por primera vez se cuenta para qué va a pedir permiso macOS.
    pub por_explicar: bool,
}

impl Buscando {
    /// Con algo ya encontrado, para las escenas.
    pub(crate) fn de_muestra(hallazgo: Hallazgo, por_explicar: bool) -> Self {
        Self {
            hallazgo,
            por_explicar,
            ..Self::default()
        }
    }
}

/// La tele elegida.
#[derive(Debug)]
pub struct Aparato {
    /// Cuál es.
    pub tele: Tele,
    /// Falta en las escenas.
    mando: Option<Mando>,
    pub(super) admite: Option<Admite>,
    /// Cuánto hay que tocar lo que se le da.
    pub(super) nivel: Nivel,
    /// Los subtítulos, pintados en la imagen.
    pub(super) pintar: bool,
    /// Los que ya se han sacado del archivo.
    pub(super) sacados: Sacados,
    /// Lo último que se sabe de ella.
    pub estado: Estado,
    /// No ha podido con el archivo tal cual: se está convirtiendo.
    pub convierte: bool,
    /// Lo que se le dio antes sigue en pie hasta que coge lo nuevo.
    pub(super) anterior: Option<undaload_engines::para_tele::ParaTele>,
    /// Cómo han ido los subtítulos.
    pub subtitulos: ConSubtitulos,
    vista: bool,
    /// Ha llegado a pedirle algo a este Mac.
    llega: bool,
}

impl Aparato {
    fn nuevo(tele: Tele, pintar: bool, mando: Option<Mando>) -> Self {
        Self {
            tele,
            mando,
            admite: None,
            nivel: Nivel::ComoVenga,
            pintar,
            sacados: Sacados::default(),
            estado: Estado::default(),
            convierte: false,
            anterior: None,
            subtitulos: ConSubtitulos::No,
            vista: false,
            llega: false,
        }
    }

    /// Una sin nada detrás, para las escenas.
    pub(crate) fn de_muestra(tele: Tele, estado: Estado, convierte: bool) -> Self {
        Self {
            estado,
            convierte,
            subtitulos: ConSubtitulos::Aparte,
            ..Self::nuevo(tele, false, None)
        }
    }

    pub(super) fn mandar(&self, que: impl FnOnce(&Mando)) {
        if let Some(mando) = &self.mando {
            que(mando);
        }
    }

    /// Todavía se puede probar a dárselo de otra forma.
    pub fn puede_convertir_mas(&self) -> bool {
        self.nivel < Nivel::DelTodo
    }

    /// Los subtítulos van aparte y podría no enseñarlos.
    pub fn puede_pintar(&self) -> bool {
        !self.pintar && self.subtitulos == ConSubtitulos::Aparte
    }
}

/// Lo que se cuenta cuando la tele deja de estar: sigue aquí, en pausa.
#[derive(Clone, Debug)]
pub struct Corte {
    /// Qué ha pasado.
    pub que: String,
    /// Qué se puede hacer.
    pub detalle: String,
    /// La tele, para volver a intentarlo.
    pub tele: Tele,
}

/// Cómo se dice una tele.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nombre {
    /// En la lista: «Tele del salón».
    pub titulo: String,
    /// Dentro de una frase: «la tele del salón».
    pub en_frase: String,
    /// Qué es, si el título no lo dice.
    pub detalle: String,
}

/// Mucha gente llama a su tele como la habitación: entonces se dice entero.
pub fn nombre(t: &Tele) -> Nombre {
    const SITIOS: [(&[&str], &str); 10] = [
        (&["salon", "living room", "living"], "del salón"),
        (&["comedor", "dining room"], "del comedor"),
        (
            &["dormitorio", "bedroom", "master bedroom"],
            "del dormitorio",
        ),
        (&["cocina", "kitchen"], "de la cocina"),
        (&["despacho", "oficina", "office"], "del despacho"),
        (&["estudio", "study"], "del estudio"),
        (&["habitacion", "cuarto"], "de la habitación"),
        (&["sala", "sala de estar", "family room"], "de la sala"),
        (&["terraza"], "de la terraza"),
        (&["baño", "bathroom"], "del baño"),
    ];
    let (clase, articulo) = match t.clase {
        Clase::Tele => (t!("Tele"), t!("la tele")),
        Clase::Altavoz => (t!("Altavoz"), t!("el altavoz")),
    };
    let llano = formato::llano(&t.nombre);
    let corto = ["tv", "tele", "television"]
        .iter()
        .find_map(|x| llano.strip_suffix(x))
        .unwrap_or(&llano)
        .trim();
    let sitio = SITIOS.iter().find(|(n, _)| n.contains(&corto));
    // «LG webOS TV» y «LG Electronics LG TV» dicen lo mismo: con la marca en el nombre, basta.
    let marca = formato::llano(&t.modelo);
    let marca = marca.split(' ').next().unwrap_or_default();
    let modelo =
        (!marca.is_empty() && !llano.split(' ').any(|p| p == marca)).then_some(t.modelo.as_str());
    if let Some((_, sitio)) = sitio {
        return Nombre {
            titulo: format!("{clase} {sitio}"),
            en_frase: format!("{articulo} {sitio}"),
            detalle: modelo.unwrap_or_default().to_owned(),
        };
    }
    Nombre {
        titulo: t.nombre.clone(),
        en_frase: tf!("«{}»", t.nombre),
        detalle: match modelo {
            Some(modelo) => format!("{clase} · {modelo}"),
            None => clase.to_owned(),
        },
    }
}

impl Viendo {
    /// Se puede llevar a una tele o a un altavoz: hay algo que ver o que oír.
    pub fn para_la_tele(&self) -> bool {
        // La tele pide un archivo, y un disco no lo es.
        self.disco().is_none()
            && self
                .pistas
                .iter()
                .any(|p| p.puesta && matches!(p.tipo, Tipo::Imagen | Tipo::Audio))
    }

    /// La tele elegida, si no es de las de Apple.
    pub fn aparato(&self) -> Option<&Aparato> {
        self.tele.as_ref()?.aparato.as_ref()
    }

    /// La que está enseñando esto ahora mismo.
    fn al_aparato(&self) -> Option<&Aparato> {
        self.aparato().filter(|_| self.en_la_tele())
    }

    /// Sigue o pausa fuera de aquí. Dice si se está viendo fuera.
    pub(super) fn sonar_fuera(&self, si: bool) -> bool {
        if let Some(jugador) = self.jugador() {
            jugador.sonar(si);
        }
        if let Some(a) = self.al_aparato() {
            a.mandar(|m| m.sonar(si));
        }
        self.en_la_tele()
    }
}

/// El volumen que mueven los controles y si está quitado. Fuera es el de la tele; si ella no lo deja
/// mover, no hay ninguno.
pub fn sonido(s: &State) -> Option<(f32, bool)> {
    let Some(v) = &s.viendo else {
        return Some((super::volumen(s), false));
    };
    if !v.en_la_tele() {
        return Some((super::volumen(s), v.silencio));
    }
    let e = &v.aparato()?.estado;
    Some((e.volumen?, e.silencio))
}

/// Cambia el volumen de la tele. Dice si es ella la que suena.
pub(super) fn volumen_fuera(s: &mut State, volumen: f32) -> bool {
    let Some(v) = s.viendo.as_mut().filter(|v| v.en_la_tele()) else {
        return false;
    };
    let se_puede = v.aparato().is_some_and(|a| a.estado.volumen.is_some());
    if let Some(a) = v.tele.as_mut().and_then(|t| t.aparato.as_mut())
        && se_puede
    {
        // Lo que se ve es lo pedido; la tele lo confirma enseguida.
        a.estado.volumen = Some(volumen);
        a.mandar(|m| m.volumen(volumen));
        if a.estado.silencio {
            a.estado.silencio = false;
            a.mandar(|m| m.callar(false));
        }
    } else {
        v.decir(t!("El volumen se cambia con el mando de la tele"));
    }
    true
}

/// Quita o devuelve el sonido de la tele. Dice si es ella la que suena.
pub(super) fn silencio_fuera(s: &mut State) -> bool {
    let Some(v) = s.viendo.as_mut().filter(|v| v.en_la_tele()) else {
        return false;
    };
    if let Some(a) = v.tele.as_mut().and_then(|t| t.aparato.as_mut()) {
        a.estado.silencio = !a.estado.silencio;
        let si = a.estado.silencio;
        a.mandar(|m| m.callar(si));
    } else {
        v.decir(t!("El sonido se quita con el mando de la tele"));
    }
    true
}

/// Se ha pedido hablando: queda lo que se ha dicho, por si nombra la tele. Lo último puede ser solo «sí».
pub(crate) fn dicho_al_asistente(s: &mut State) {
    let suyos = s.mensajes.iter().rev().filter(|m| m.rol == Rol::Usuario);
    let dicho: Vec<&str> = suyos.take(2).map(|m| m.texto.as_str()).collect();
    s.tele_dicha = Some(dicho.join(" "));
}

/// Abre la lista de teles.
pub fn abrir_panel_tele(s: &mut State) {
    let explicada = s.preferencias.red_local_explicada;
    let Some(v) = &mut s.viendo else { return };
    v.panel_tele = true;
    v.corte = None;
    if let Some(l) = v.tele.as_ref().and_then(|t| t.lista.as_ref()) {
        l.eligiendo(true);
    }
    // Con una a medias, el panel cuenta cómo va; la lista es para elegir.
    if v.tele.is_some() && !v.en_la_tele() {
        return;
    }
    if explicada {
        empezar_a_buscar(s);
    } else {
        v.busca = Some(Buscando::de_muestra(Hallazgo::default(), true));
    }
}

/// Ya se ha contado para qué es el permiso: ahora puede salir la pregunta de macOS.
pub fn buscar_teles(s: &mut State) {
    preferir(s, |p| p.red_local_explicada = true);
    empezar_a_buscar(s);
}

fn empezar_a_buscar(s: &mut State) {
    let numero = s.entorno.numero();
    let buzon = s.entorno.buzon();
    let destinos = s.entorno.destinos_de_tele.clone();
    let asa = s.entorno.asa();
    let Some(v) = &mut s.viendo else { return };
    let _dentro = asa.enter();
    let busqueda = tele::buscar(destinos, move |h| buzon.enviar(Evento::Teles(numero, h)));
    v.busca = Some(Buscando {
        numero,
        _busqueda: Some(busqueda),
        ..Buscando::default()
    });
}

/// Hay más teles en la lista, o menos.
pub fn recibir_teles(s: &mut State, numero: u64, hallazgo: Hallazgo) {
    if super::antes::recibir(s, numero, &hallazgo) {
        return;
    }
    let ultima = s.preferencias.ultima_tele.clone();
    let Some(v) = &mut s.viendo else { return };
    let con_imagen = v.enviable();
    let Some(b) = v.busca.as_mut().filter(|b| b.numero == numero) else {
        return;
    };
    b.hallazgo = hallazgo;
    // En un altavoz no se ve nada: solo se ofrece para lo que solo suena.
    b.hallazgo
        .teles
        .retain(|t| !con_imagen || t.clase == Clase::Tele);
    // La de la última vez, la primera.
    b.hallazgo.teles.sort_by_key(|t| t.id != ultima);
    if v.tele.is_some() {
        return;
    }
    if let Some(tele) = la_que_se_pide(&b.hallazgo, v.pedida.as_deref(), &ultima) {
        elegir_tele(s, tele);
    }
}

/// Al pedirlo hablando no hace falta señalar: vale la que se ha nombrado, la de la última vez o la única
/// que hay.
fn la_que_se_pide(h: &Hallazgo, pedida: Option<&str>, ultima: &str) -> Option<Tele> {
    let pedida = formato::llano(pedida?);
    let nombrada = h.teles.iter().find(|t| {
        let suyo = nombre(t);
        [&suyo.titulo, &t.nombre].iter().any(|n| {
            let n = formato::llano(n);
            !n.is_empty() && format!(" {pedida} ").contains(&format!(" {n} "))
        })
    });
    let de_siempre = || h.teles.iter().find(|t| t.id == ultima);
    // Otra podría estar aún por contestar.
    let unica = || h.teles.first().filter(|_| h.asentada && h.teles.len() == 1);
    nombrada.or_else(de_siempre).or_else(unica).cloned()
}

/// Lleva lo que se ve a esta tele, desde el segundo por el que va.
pub fn elegir_tele(s: &mut State, tele: Tele) {
    let pintar = s.preferencias.teles_con_textos_pintados.contains(&tele.id);
    let asa = s.entorno.asa();
    let Some(v) = &mut s.viendo else { return };
    v.pedida = None;
    v.busca = None;
    v.corte = None;
    v.ofrece = None;
    v.panel_tele = true;
    let sonaba = !v.parado() || v.acabado;
    if std::mem::take(&mut v.acabado) {
        // Ya se había visto entero: allí se ve otra vez.
        v.tiempo = 0.0;
        v.poner_reloj();
    }
    // Si estaba en otra, esa se apaga al soltarla.
    let _dentro = asa.enter();
    let mando = Mando::de(&tele);
    v.tele = Some(EnTele {
        aparato: Some(Aparato::nuevo(tele, pintar, Some(mando))),
        sonaba,
        ..EnTele::de_muestra(FaseTele::Preparando)
    });
    v.ordenar(Orden::Pausa(true));
    preparar_tele(s);
}

/// En la tele no se ve bien: se le da convertido.
pub fn no_se_ve_bien(s: &mut State) {
    let Some(a) = aparato_mut(s) else { return };
    a.nivel = match a.nivel {
        Nivel::ComoVenga if !a.convierte => Nivel::Convertido,
        _ => Nivel::DelTodo,
    };
    a.convierte = true;
    otra_vez(s);
}

/// En la tele no salen los subtítulos: se pintan en la imagen, y la próxima vez también.
pub fn no_salen_los_subtitulos(s: &mut State) {
    let Some(a) = aparato_mut(s) else { return };
    a.pintar = true;
    let id = a.tele.id.clone();
    preferir(s, |p| {
        p.teles_con_textos_pintados.insert(id);
    });
    otra_vez(s);
}

fn aparato_mut(s: &mut State) -> Option<&mut Aparato> {
    s.viendo.as_mut()?.tele.as_mut()?.aparato.as_mut()
}

fn otra_vez(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        v.panel_tele = true;
        v.busca = None;
        if let Some(t) = &mut v.tele {
            t.sonaba = !v.pausa;
            t.fase = FaseTele::Preparando;
        }
    }
    preparar_tele(s);
}

/// Abre los ajustes de macOS donde se da permiso para la red local.
pub fn dar_permiso(_: &mut State) {
    crate::sistema::abrir_red_local();
}

/// Vuelve a intentarlo con la que ha dejado de estar.
pub fn reintentar_tele(s: &mut State) {
    if let Some(corte) = s.viendo.as_mut().and_then(|v| v.corte.take()) {
        elegir_tele(s, corte.tele);
    }
}

/// Se queda aquí.
pub fn seguir_aqui(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        v.corte = None;
        v.pausa = false;
        v.ordenar(Orden::Pausa(false));
    }
}

/// Vuelve aquí en pausa, por donde iba, y cuenta por qué.
fn cortar(s: &mut State, que: String, detalle: &str) {
    let Some(tele) = aparato_mut(s).map(|a| a.tele.clone()) else {
        return;
    };
    volver_de_la_tele(s);
    if let Some(v) = &mut s.viendo {
        v.pausa = true;
        v.ordenar(Orden::Pausa(true));
        v.corte = Some(Corte {
            que,
            detalle: detalle.to_owned(),
            tele,
        });
    }
}

/// Sigue lo que pasa en la tele elegida. Devuelve si hay que volver a montar la vista.
pub(super) fn mirar_aparato(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    let Some(v) = &mut s.viendo else { return false };
    let Some(t) = &mut v.tele else { return false };
    let Some(a) = &mut t.aparato else {
        return false;
    };
    crate::reloj::Reloj::MirarLaTele.en(tx, Duration::from_secs_f64(MIRADA));
    if ahora - t.mirado < MIRADA * 0.8 {
        return false;
    }
    t.mirado = ahora;
    let Some(estado) = a.mando.as_ref().map(Mando::estado) else {
        return false;
    };
    let antes = std::mem::replace(&mut a.estado, estado.clone());
    let nombre = nombre(&a.tele);
    let motivo = t
        .lista
        .as_ref()
        .and_then(undaload_engines::para_tele::ParaTele::fallo);
    if let Some(motivo) = motivo {
        cortar(s, tf!("No se puede seguir en {}", nombre.en_frase), &motivo);
        return true;
    }
    let Some(a) = aparato_mut(s) else { return true };
    let de_esta = estado.numero;
    match estado.fase {
        Fase::Perdida if a.vista => {
            let que = tf!("{} ha dejado de contestar", en_mayuscula(&nombre.en_frase));
            cortar(
                s,
                que,
                t!("Puede que se haya apagado o que haya perdido la wifi."),
            );
            return true;
        }
        Fase::Perdida => {
            let que = tf!("No se llega a {}", nombre.en_frase);
            let detalle = if s.preferencias.interfaz.is_empty() {
                t!("Comprueba que esté encendida y en la misma red que este Mac.")
            } else {
                *CON_VPN
            };
            cortar(s, que, detalle);
            return true;
        }
        Fase::Ocupada => {
            let que = tf!("En {} han puesto otra cosa", nombre.en_frase);
            cortar(s, que, t!("Puedes seguir aquí o volver a ponerlo allí."));
            return true;
        }
        Fase::Parada => {
            volver_de_la_tele(s);
            if let Some(v) = &mut s.viendo {
                v.pausa = true;
                v.ordenar(Orden::Pausa(true));
                v.decir(tf!("Se ha parado en {}: sigue aquí", nombre.en_frase));
            }
            return true;
        }
        _ => {}
    }
    let Some(v) = &mut s.viendo else { return true };
    let Some(t) = &mut v.tele else { return true };
    let Some(a) = &mut t.aparato else { return true };
    // Lo que cuente de lo anterior ya no interesa.
    let Some(lista) = t.lista.as_ref().filter(|_| de_esta == t.preparacion) else {
        return antes != estado;
    };
    a.anterior = None;
    match estado.fase {
        Fase::NoAdmite => {
            a.llega |= lista.pedido();
            let llega = a.llega;
            let Some(nivel) = lista.siguiente_nivel() else {
                if !llega {
                    let que = tf!(
                        "{} no consigue leer de este Mac",
                        en_mayuscula(&nombre.en_frase)
                    );
                    cortar(s, que, *NO_LLEGA);
                    return true;
                }
                let que = tf!(
                    "{} no puede con este archivo",
                    en_mayuscula(&nombre.en_frase)
                );
                cortar(
                    s,
                    que,
                    t!("Ni siquiera convertido. Puedes seguir viéndolo aquí."),
                );
                return true;
            };
            a.nivel = nivel;
            a.convierte = true;
            t.fase = FaseTele::Preparando;
            preparar_tele(s);
            true
        }
        Fase::Acabada => {
            let cambio = !std::mem::replace(&mut v.acabado, true);
            v.pausa = true;
            if let Some(dura) = v.duracion.filter(|_| cambio) {
                v.tiempo = dura;
                v.poner_reloj();
            }
            cambio
        }
        Fase::Viendose => {
            a.vista = true;
            let empieza = t.fase != FaseTele::Viendose;
            t.fase = FaseTele::Viendose;
            let destino = lista.empieza() + estado.tiempo;
            if v.arrastre.is_none() {
                v.tiempo = destino;
                v.poner_reloj();
            }
            v.acabado = false;
            let cambio = std::mem::replace(&mut v.pausa, estado.pausa) != estado.pausa;
            let toca = v.toca_apuntar();
            if empieza {
                v.panel_tele = false;
                if a_medida(v) {
                    v.decir(tf!(
                        "{} no abre este formato: se convierte mientras lo ves",
                        en_mayuscula(&nombre.en_frase)
                    ));
                }
                recordar(s);
            }
            if toca {
                super::apuntar(s, false);
            }
            empieza
                || cambio
                || (antes.volumen, antes.silencio, antes.esperando)
                    != (estado.volumen, estado.silencio, estado.esperando)
        }
        _ => antes != estado,
    }
}

textos! { /// Con una VPN elegida, lo más probable es que sea ella.
pub const CON_VPN: &str = t!("Con una VPN puesta, a veces este Mac no llega a los aparatos de casa. \
                                  Mira si la tuya deja usar la red local, o páusala un momento."); }

textos! { /// La tele contesta, pero nunca ha pedido nada: algo no la deja entrar.
const NO_LLEGA: &str = t!("Mira que el cortafuegos de macOS deje entrar conexiones a Undaload, y que la \
                        tele no esté en una wifi de invitados."); }

/// Se le da convertido porque tal cual no podía.
fn a_medida(v: &Viendo) -> bool {
    v.aparato().is_some_and(|a| a.convierte)
}

/// Lo visto en privado no dice cómo se llama fuera de aquí, ni lo de adultos si no se ha encendido.
pub(crate) fn discreto(s: &State, v: &Viendo) -> bool {
    v.sin_rastro(s)
        || crate::fuera::se_calla(s, || {
            v.en_linea.as_ref().is_some_and(|e| e.publicacion.adulta)
                || crate::continuar::es_adulta(s, &v.id, &v.ruta)
        })
}

/// La próxima vez, esta va la primera.
fn recordar(s: &mut State) {
    if let Some(id) = aparato_mut(s).map(|a| a.tele.id.clone())
        && s.preferencias.ultima_tele != id
    {
        preferir(s, |p| p.ultima_tele = id);
    }
}

fn en_mayuscula(texto: &str) -> String {
    let mut letras = texto.chars();
    letras
        .next()
        .map(|l| l.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// Suelta la tele al cerrar la app. Lo que devuelve espera a que se entere: fuera del hilo de la interfaz.
pub(crate) fn despedir_la_tele(s: &mut State) -> Option<impl FnOnce() + Send + 'static> {
    let mando = aparato_mut(s)?.mando.take()?;
    Some(move || mando.despedirse(DESPEDIDA))
}

/// Por qué no hay lista, dicho para la persona.
pub fn por_que_no(traba: Traba) -> (&'static str, &'static str) {
    match traba {
        Traba::SinRed => (
            t!("Este Mac no está en una red de casa"),
            t!("Conéctalo a la misma wifi que la tele."),
        ),
        Traba::SinPermiso => (
            t!("macOS no deja buscar en tu red"),
            t!("Activa Undaload en Ajustes del Sistema, en «Red local»."),
        ),
    }
}

/// Avisa de que no hay nada que llevar a la tele.
pub(super) fn nada_que_enviar(s: &mut State) {
    s.avisar(
        Tono::Mal(Sujeto::puesto(s)),
        t!("Aquí no hay nada que se pueda ver ni oír en la tele"),
    );
}

#[cfg(test)]
mod pruebas;

#[cfg(test)]
mod tests {
    use super::*;

    fn tele(id: &str, nombre: &str, modelo: &str) -> Tele {
        Tele::de_muestra(id, nombre, modelo, Clase::Tele)
    }

    #[test]
    fn las_teles_se_dicen_como_en_casa() {
        let n = nombre(&tele("a", "Salón", "Chromecast"));
        assert_eq!(
            (n.titulo.as_str(), n.detalle.as_str()),
            ("Tele del salón", "Chromecast")
        );
        assert_eq!(n.en_frase, "la tele del salón");
        let n = nombre(&tele("a", "Living Room TV", ""));
        assert_eq!(
            (n.titulo.as_str(), n.detalle.as_str()),
            ("Tele del salón", "")
        );
        let n = nombre(&tele("a", "LG webOS TV OLED65B9", "LG Electronics LG TV"));
        assert_eq!(n.titulo, "LG webOS TV OLED65B9");
        assert_eq!(n.en_frase, "«LG webOS TV OLED65B9»");
        assert_eq!(n.detalle, "Tele");
        let altavoz = Tele::de_muestra("a", "Cocina", "Nest Mini", Clase::Altavoz);
        assert_eq!(nombre(&altavoz).en_frase, "el altavoz de la cocina");
    }

    #[test]
    fn al_pedirlo_hablando_va_a_la_que_toca() {
        let h = |teles: &[Tele], asentada| Hallazgo {
            teles: teles.to_vec(),
            asentada,
            ..Hallazgo::default()
        };
        let (a, b) = (tele("a", "Salón", ""), tele("b", "Dormitorio", ""));
        let dos = h(&[a.clone(), b.clone()], true);
        let cual = |h: &Hallazgo, p: Option<&str>, u: &str| la_que_se_pide(h, p, u).map(|t| t.id);
        assert_eq!(
            cual(&dos, Some("ponlo en la tele"), ""),
            None,
            "se elige en la lista"
        );
        assert_eq!(
            cual(&dos, Some("Ponla en la tele del dormitorio"), "a"),
            Some("b".into())
        );
        assert_eq!(cual(&dos, Some("ponlo en la tele"), "b"), Some("b".into()));
        let una = std::slice::from_ref(&a);
        assert_eq!(
            cual(&h(una, true), Some("ponlo en la tele"), ""),
            Some("a".into())
        );
        assert_eq!(
            cual(&h(una, false), Some("ponlo en la tele"), ""),
            None,
            "aún puede salir otra"
        );
        assert_eq!(
            cual(&h(una, true), None, "a"),
            None,
            "con el botón se elige siempre"
        );
    }
}
