//! Varias descargas a la vez: elegirlas como en el Finder, lo que se hace con todas y en qué orden esperan.

use std::collections::HashSet;

use rune::{DragItem, DragPayload, Key, KeyEvent, LiveRegion, PopupAnchor, Tx};

use undaload_engines::EngineKind;
use undaload_engines::salud::se_llega_a;

use crate::biblioteca::{Toque, repetidos};
use crate::descarga::{self, Que, Situacion};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::{self, Orden};
use crate::state::{Dialogo, Fila, Paso, State, Tono};

/// Lo elegido en Descargas.
#[derive(Debug, Default)]
pub struct Elegidas {
    ids: HashSet<String>,
    /// Desde cuál se cuenta al estirar con ⇧.
    ancla: Option<String>,
    /// Dónde caería lo que se lleva: encima de cuál y si detrás de ella.
    pub hueco: Option<(String, bool)>,
    /// Lo que se lleva ahora mismo de un puesto a otro.
    en_mano: HashSet<String>,
}

impl Elegidas {
    pub fn hay(&self) -> bool {
        !self.ids.is_empty()
    }

    pub fn tiene(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// ¿Va en la mano, camino de otro puesto?
    pub fn se_lleva(&self, id: &str) -> bool {
        self.en_mano.contains(id)
    }

    pub fn cuantas(&self) -> usize {
        self.ids.len()
    }

    /// Deja solo las que siguen en la lista.
    pub(crate) fn al_listar(&mut self, siguen: &HashSet<String>) {
        self.ids.retain(|id| siguen.contains(id));
    }
}

/// Lo que se lleva de un sitio a otro de la cola.
pub struct EnLaMano(pub Vec<String>);

/// Lo que se puede hacer con unas cuantas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obra {
    Pausar,
    Seguir,
    /// Sin esperar turno.
    Ya,
    Primeras,
    Ultimas,
    /// La misma velocidad como mucho para cada una.
    Limitar,
    Mover,
    Finder,
    Enviar,
    Quitar,
}

impl Obra {
    pub const TODAS: [Self; 10] = [
        Self::Seguir,
        Self::Pausar,
        Self::Ya,
        Self::Primeras,
        Self::Ultimas,
        Self::Limitar,
        Self::Finder,
        Self::Mover,
        Self::Enviar,
        Self::Quitar,
    ];

    pub fn clave(self) -> &'static str {
        match self {
            Self::Pausar => "pausar-elegidas",
            Self::Seguir => "seguir-elegidas",
            Self::Ya => "ya-elegidas",
            Self::Primeras => "primeras-elegidas",
            Self::Ultimas => "ultimas-elegidas",
            Self::Limitar => "limitar-elegidas",
            Self::Mover => "mover-elegidas",
            Self::Finder => "finder-elegidas",
            Self::Enviar => "enviar-elegidas",
            Self::Quitar => "quitar-elegidas",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Pausar => t!("Pausar"),
            Self::Seguir => t!("Continuar"),
            Self::Ya => t!("Empezar ya"),
            Self::Primeras => t!("Poner las primeras"),
            Self::Ultimas => t!("Poner las últimas"),
            Self::Limitar => t!("Limitar la velocidad…"),
            Self::Mover => t!("Mover a otra carpeta…"),
            Self::Finder => t!("Mostrar en el Finder"),
            Self::Enviar => t!("Enviar por AirDrop, Mensajes o Correo…"),
            Self::Quitar => t!("Quitar…"),
        }
    }

    /// ¿Se le puede hacer a esta?
    fn admite(self, s: &State, f: &Fila) -> bool {
        let espera = || matches!(descarga::situacion(s, f), Situacion::EnCola(_));
        match self {
            Self::Pausar => descarga::se_puede_pausar(s, f),
            Self::Seguir => descarga::se_puede_seguir(s, f),
            Self::Ya => espera() && s.cola.contains(&f.id),
            Self::Primeras | Self::Ultimas => espera(),
            // A eD2k no se le puede poner por archivo.
            Self::Limitar => !f.terminada() && f.motor != EngineKind::Amule,
            Self::Mover => descarga::ofrece(&descarga::opciones(s, f), Que::Mover).is_some(),
            Self::Finder => descarga::ofrece(&descarga::opciones(s, f), Que::Finder).is_some(),
            Self::Enviar => descarga::ofrece(&descarga::opciones(s, f), Que::Enviar).is_some(),
            Self::Quitar => true,
        }
    }

    /// Con todas las que esperan elegidas, ponerlas delante de las demás no mueve ninguna.
    fn cambia_algo(self, s: &State) -> bool {
        !matches!(self, Self::Primeras | Self::Ultimas)
            || s.cola.iter().any(|id| !s.elegidas.tiene(id))
    }

    /// ¿Basta con que una lo admita? Lo que lleva los archivos a otro sitio, no: se quedaría alguna atrás.
    fn con_una_basta(self) -> bool {
        !matches!(self, Self::Mover | Self::Finder | Self::Enviar)
    }
}

/// Las elegidas, en el orden en que se ven.
pub fn elegidas(s: &State) -> Vec<Fila> {
    s.filas_hechas()
        .iter()
        .filter(|f| s.elegidas.tiene(&f.id))
        .cloned()
        .collect()
}

/// Lo que admiten: lo que solo es de unas se ofrece y se hace a esas.
pub fn opciones(s: &State, filas: &[Fila]) -> Vec<Obra> {
    Obra::TODAS
        .into_iter()
        .filter(|o| o.cambia_algo(s))
        .filter(|o| {
            if o.con_una_basta() {
                filas.iter().any(|f| o.admite(s, f))
            } else {
                filas.iter().all(|f| o.admite(s, f))
            }
        })
        .collect()
}

/// ¿Hay alguna entre ellas a la que se le pueda hacer? Es lo que pregunta la barra en cada fotograma, y con mil
/// elegidas no puede mirar también lo que solo sale en el menú.
pub fn alguna_admite(s: &State, filas: &[&Fila], obra: Obra) -> bool {
    obra.cambia_algo(s) && filas.iter().any(|f| obra.admite(s, f))
}

/// Suelta lo elegido. Dice si había algo.
pub fn soltar(s: &mut State) -> bool {
    s.elegidas.ancla = None;
    !std::mem::take(&mut s.elegidas.ids).is_empty()
}

/// Se ha pulsado una fila con ⌘ o con ⇧, o su casilla.
pub fn tocar(s: &mut State, id: &str, toque: Toque) {
    let renglones = crate::vista::descargas::en_orden(s);
    let de = |id: &str| renglones.iter().position(|r| r.ids.iter().any(|i| i == id));
    let Some(aqui) = de(id) else { return };
    // La ficha abierta cuenta como la primera elegida: es la que se estaba mirando.
    if !s.elegidas.hay()
        && toque != Toque::Sola
        && let Some(abierta) = s.descarga_abierta.clone()
        && let Some(i) = de(&abierta)
    {
        s.elegidas.ids.extend(renglones[i].ids.iter().cloned());
        s.elegidas.ancla.get_or_insert(abierta);
        if i == aqui {
            return;
        }
    }
    match toque {
        Toque::Sola => {
            s.elegidas.ids = renglones[aqui].ids.iter().cloned().collect();
            s.elegidas.ancla = Some(id.to_owned());
        }
        Toque::Suma => {
            let suyas = &renglones[aqui].ids;
            if suyas.iter().all(|i| s.elegidas.tiene(i)) {
                s.elegidas.ids.retain(|i| !suyas.contains(i));
            } else {
                s.elegidas.ids.extend(suyas.iter().cloned());
            }
            s.elegidas.ancla = Some(id.to_owned());
        }
        Toque::Hasta => {
            let desde = s.elegidas.ancla.as_deref().and_then(de).unwrap_or(aqui);
            s.elegidas.ancla.get_or_insert_with(|| id.to_owned());
            s.elegidas.ids = renglones[desde.min(aqui)..=desde.max(aqui)]
                .iter()
                .flat_map(|r| r.ids.iter().cloned())
                .collect();
        }
    }
}

/// Lo mismo, sin perderla de vista. La barra de lo elegido acorta la lista: la que se acaba de elegir no se queda detrás.
pub fn tocar_a_la_vista(s: &mut State, id: &str, toque: Toque, tx: &mut Tx) {
    tocar(s, id, toque);
    if s.elegidas.tiene(id) {
        tx.scroll_into_view_in("lista-descargas", format!("descarga-{id}"));
    }
}

/// Todas las que se ven.
pub fn elegir_todas(s: &mut State) {
    s.elegidas.ids = crate::vista::descargas::en_orden(s)
        .into_iter()
        .flat_map(|r| r.ids)
        .collect();
}

/// Hace algo con todas las que lo admiten.
pub fn hacer(s: &mut State, obra: Obra, tx: &mut Tx) {
    let filas = elegidas(s);
    let admiten: Vec<&Fila> = filas.iter().filter(|f| obra.admite(s, f)).collect();
    if admiten.is_empty() || !obra.con_una_basta() && admiten.len() < filas.len() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Con lo elegido no se puede hacer eso ahora"),
        );
        return;
    }
    let ids: Vec<String> = admiten.iter().map(|f| f.id.clone()).collect();
    match obra {
        Obra::Pausar => runtime::varias(s, Orden::Pausar, ids),
        Obra::Seguir => runtime::varias(s, Orden::Seguir, ids),
        Obra::Ya => {
            for id in ids {
                runtime::ordenar(s, Orden::Seguir, &id);
            }
        }
        Obra::Primeras => {
            let ids = en_su_turno(s, ids);
            let primera = s.cola.iter().find(|h| !ids.contains(h)).cloned();
            mover(s, &ids, primera.as_deref());
        }
        Obra::Ultimas => {
            let ids = en_su_turno(s, ids);
            mover(s, &ids, None);
        }
        Obra::Limitar => {
            let puesto = |f: &&Fila| {
                let suyos = s.entorno.motores.limites_puestos(f.motor, &f.id);
                suyos.bajada.map_or(0, |v| v.get() / 1024)
            };
            // Con uno distinto en cada una, no se enseña ninguno.
            let el_de_todas = admiten.first().map_or(0, puesto);
            let iguales = admiten.iter().all(|f| puesto(f) == el_de_todas);
            let de_partida = if iguales { el_de_todas } else { 0 };
            crate::velocidad::pedir(s, crate::velocidad::Cual::DeVarias(ids), de_partida);
        }
        Obra::Mover => crate::torrents::mover_varias(tx, ids),
        Obra::Finder => {
            for f in &filas {
                crate::entregar::hacer(s, &f.id, Que::Finder, tx);
            }
        }
        Obra::Enviar => crate::entregar::enviar_varias(s, &filas, tx),
        Obra::Quitar => {
            let pregunta = preguntar(s, &filas);
            s.abrir(pregunta);
        }
    }
}

/// `ids` en el orden en que esperan ahora.
fn en_su_turno(s: &State, mut ids: Vec<String>) -> Vec<String> {
    let puesto = |id: &String| s.cola.iter().position(|h| h == id);
    ids.sort_by_key(|id| puesto(id).unwrap_or(0));
    ids
}

/// El cuadro que pregunta antes de quitar varias.
pub fn preguntar(s: &State, filas: &[Fila]) -> Dialogo {
    let (propias, demas): (Vec<&Fila>, Vec<&Fila>) =
        filas.iter().partition(|f| s.propias.contains(&f.id));
    let a_medias: Vec<&&Fila> = demas
        .iter()
        .filter(|f| crate::entregar::borra_al_quitar(f))
        .collect();
    let la_que_se_borra = match a_medias.as_slice() {
        [una] => Some(crate::runtime::nombre_de_aviso(s, una)),
        _ => None,
    };
    let se_borran = a_medias.len();
    let a_la_papelera = demas.iter().map(|f| f.id.as_str()).collect();
    Dialogo::QuitarVarias {
        ids: filas.iter().map(|f| f.id.clone()).collect(),
        bytes: filas.iter().filter_map(|f| f.tamano).sum(),
        propias: propias.len(),
        se_borran,
        la_que_se_borra,
        sin_copia: repetidos::se_van_con(s, &a_la_papelera),
    }
}

/// Lleva unas cuantas delante de otra, o al final. La lista lo enseña ya.
pub fn mover(s: &mut State, ids: &[String], delante_de: Option<&str>) {
    let llevadas: HashSet<&String> = ids.iter().collect();
    let mut quedan: Vec<String> = s.cola.clone();
    // Si se suelta sobre una de las que se llevan, el sitio es el de la siguiente que se queda.
    let destino = delante_de.and_then(|d| {
        let desde = quedan.iter().position(|h| h == d)?;
        quedan[desde..]
            .iter()
            .find(|h| !llevadas.contains(h))
            .cloned()
    });
    quedan.retain(|h| !llevadas.contains(h));
    let donde = destino
        .as_ref()
        .and_then(|d| quedan.iter().position(|h| h == d))
        .unwrap_or(quedan.len());
    quedan.splice(donde..donde, ids.iter().cloned());
    if quedan == s.cola {
        return;
    }
    s.cola = quedan;
    s.brillos.gotear();
    crate::sonidos::pedir(s, undaload_voz::Sonido::Sigue);
    let (motores, ids) = (s.entorno.motores(), ids.to_vec());
    // Puede tener que escribir la lista de alguno de los motores.
    s.entorno.lanzar(async move {
        let _ = tokio::task::spawn_blocking(move || {
            motores.mover_en_la_cola(&ids, destino.as_deref());
        })
        .await;
    });
}

/// Sube o baja un puesto en la cola; desde el teclado.
fn un_puesto(s: &mut State, id: &str, abajo: bool, tx: &mut Tx) -> bool {
    let Some(i) = s.cola.iter().position(|h| h == id) else {
        return false;
    };
    let delante = if abajo {
        if i + 1 == s.cola.len() {
            return true;
        }
        s.cola.get(i + 2).cloned()
    } else {
        let Some(anterior) = i.checked_sub(1) else {
            return true;
        };
        s.cola.get(anterior).cloned()
    };
    mover(s, &[id.to_owned()], delante.as_deref());
    let puesto = if abajo { i + 2 } else { i };
    tx.announce(tf!("Puesto {puesto} de la cola"), LiveRegion::Polite);
    true
}

/// Se ha empezado a llevar.
pub fn coger(s: &mut State, lleva: &DragPayload) {
    if let Some(EnLaMano(ids)) = lleva.downcast_ref::<EnLaMano>() {
        s.elegidas.en_mano = ids.iter().cloned().collect();
    }
}

/// Ya no se lleva nada: se ha soltado, dentro o fuera, o se ha dejado con Escape.
pub fn dejar(s: &mut State) {
    s.elegidas.en_mano.clear();
    s.elegidas.hueco = None;
}

/// Lo que se lleva al arrastrar una que espera: ella o, si está elegida, todas las elegidas que esperan.
pub fn en_la_mano(s: &State, id: &str) -> Option<DragPayload> {
    if !s.cola.iter().any(|h| h == id) {
        return None;
    }
    let ids = if s.elegidas.tiene(id) {
        s.cola
            .iter()
            .filter(|h| s.elegidas.tiene(h))
            .cloned()
            .collect()
    } else {
        vec![id.to_owned()]
    };
    Some(DragPayload::new(EnLaMano(ids)))
}

/// Se suelta lo que se lleva encima de otra que espera.
pub fn caer(s: &mut State, lleva: &EnLaMano, sobre: &str, detras: bool) {
    s.elegidas.hueco = None;
    let delante = if detras {
        let i = s.cola.iter().position(|h| h == sobre);
        i.and_then(|i| s.cola.get(i + 1)).cloned()
    } else {
        Some(sobre.to_owned())
    };
    // Pasan por encima de las que se apartan, sin dejar que se lean a través.
    for id in &lleva.0 {
        if let Some((_, paso)) = s.mudanzas.get_mut().get_mut(id) {
            *paso = Paso::Sale;
        }
    }
    mover(s, &lleva.0, delante.as_deref());
}

/// Lo que se lleva fuera de la ventana al arrastrar una terminada que está elegida: todas.
pub fn arrastre(s: &State) -> Option<DragItem> {
    let mut lleva = DragItem::new();
    let mut hay = false;
    for f in elegidas(s) {
        for ruta in descarga::a_mano(s, &f)?
            .into_iter()
            .filter(|r| se_llega_a(r))
        {
            lleva = lleva.file(ruta);
            hay = true;
        }
    }
    hay.then_some(lleva)
}

/// El menú de lo elegido, el mismo del botón derecho y del de más opciones de la barra.
pub fn abrir_menu(s: &mut State, ancla: impl Into<PopupAnchor>, tx: &mut Tx) {
    crate::menus::abrir(s, crate::menus::Sobre::Elegidas, ancla, tx);
}

/// «3 elegidas».
pub fn cuenta(n: usize) -> String {
    match n {
        1 => t!("1 elegida").to_owned(),
        n => tf!("{} elegidas", formato::cantidad(n as u64)),
    }
}

/// Las teclas con una fila delante. Las del Finder para elegir y ⌥ con las flechas para ordenar, como en la música.
pub fn tecla(s: &mut State, id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let abajo = match &ev.key {
        // ⌘↓ la abre, como en el Finder y en la Biblioteca.
        Key::Down if ev.mods.cmd => return crate::entregar::abrir_lo_suyo(s, id, tx),
        Key::Up => false,
        Key::Down => true,
        Key::Backspace | Key::Delete if ev.mods.cmd => {
            quitar_lo_que_toca(s, id, tx);
            return true;
        }
        Key::Text(t) if t.as_str() == " " && ev.mods.cmd => {
            tocar_a_la_vista(s, id, Toque::Suma, tx);
            return true;
        }
        // La ficha, como en el Finder y en la Biblioteca.
        _ if ev.is_command('i') => {
            crate::vista::descargas::alternar_ficha(s, id);
            return true;
        }
        _ => return false,
    };
    if ev.mods.cmd || ev.mods.ctrl {
        return false;
    }
    if ev.mods.alt {
        return un_puesto(s, id, abajo, tx);
    }
    let renglones = crate::vista::descargas::en_orden(s);
    let Some(aqui) = renglones.iter().position(|r| r.ids.iter().any(|i| i == id)) else {
        return false;
    };
    let otra = if abajo {
        (aqui + 1 < renglones.len()).then_some(aqui + 1)
    } else {
        aqui.checked_sub(1)
    };
    let Some(otra) = otra.map(|i| &renglones[i]) else {
        return true;
    };
    if ev.mods.shift {
        if !s.elegidas.hay() {
            tocar(s, id, Toque::Sola);
        }
        tocar(s, &otra.ids[0], Toque::Hasta);
        tx.announce(cuenta(s.elegidas.cuantas()), LiveRegion::Polite);
    }
    tx.scroll_into_view(otra.clave.clone());
    tx.focus_when_shown_in(otra.clave.clone(), "abrir-ficha", true);
    true
}

/// ⌘⌫: manda a la Papelera lo elegido o, sin nada elegido, la que se está mirando. Lo que «Deshacer» no devolvería
/// se pregunta, como con la equis.
fn quitar_lo_que_toca(s: &mut State, id: &str, tx: &mut Tx) {
    let varias = s.elegidas.tiene(id) && s.elegidas.cuantas() > 1;
    let ids = if varias {
        elegidas(s).into_iter().map(|f| f.id).collect()
    } else {
        crate::comprimidos::con_ella(s, id)
    };
    let sigue = la_que_queda(s, id, &ids);
    if tirar(s, ids) {
        // El teclado pasa a la siguiente, para seguir desde ahí.
        if let Some(clave) = sigue {
            tx.focus_when_shown_in(clave, "abrir-ficha", true);
        }
    } else if varias {
        hacer(s, Obra::Quitar, tx);
    } else {
        crate::entregar::hacer(s, id, Que::Quitar, tx);
    }
}

/// El renglón que queda en el sitio de una cuando se van `ids`: el de debajo o, si no hay, el de encima.
pub(crate) fn la_que_queda(s: &State, id: &str, ids: &[String]) -> Option<String> {
    let renglones = crate::vista::descargas::en_orden(s);
    let aqui = renglones
        .iter()
        .position(|r| r.ids.iter().any(|i| i == id))?;
    let queda = |r: &&crate::vista::descargas::Visible| !r.ids.iter().any(|i| ids.contains(i));
    let (antes, despues) = renglones.split_at(aqui);
    let sigue = despues.iter().find(queda);
    let sigue = sigue.or_else(|| antes.iter().rev().find(queda))?;
    Some(sigue.clave.clone())
}

/// Las manda a la Papelera sin preguntar, si «Deshacer» las devuelve todas. Dice si lo ha hecho.
fn tirar(s: &mut State, ids: Vec<String>) -> bool {
    let filas = s.filas_hechas();
    let mut suyas = filas.iter().filter(|f| ids.contains(&f.id)).peekable();
    if suyas.peek().is_none() || !suyas.all(|f| vuelve(s, f)) {
        return false;
    }
    soltar(s);
    runtime::quitar_varias(s, ids, true);
    true
}

/// ¿La deja «Deshacer» como estaba? Vuelven los archivos y, con ellos, un torrent y lo que había terminado. Lo que
/// se baja a medias de una web o de eD2k no sabría seguir, y de lo que no está en el disco no hay nada que devolver.
fn vuelve(s: &State, f: &Fila) -> bool {
    let torrent = f.motor == EngineKind::Rqbit;
    match descarga::situacion(s, f) {
        _ if s.propias.contains(&f.id) => false,
        Situacion::Terminada => torrent || f.ruta.is_some(),
        Situacion::ConMalware => descarga::sin_apartar(s, &f.id),
        Situacion::SinArchivo(_) | Situacion::Comprobando | Situacion::SinMotor(_) => false,
        _ => torrent && f.progreso > 0.0,
    }
}

/// Los atajos de la sección, esté donde esté el teclado dentro de ella.
pub fn atajos(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.dialogo.is_some() || s.escribiendo() {
        return false;
    }
    if ev.is_command('a') {
        elegir_todas(s);
        tx.announce(cuenta(s.elegidas.cuantas()), LiveRegion::Polite);
        return true;
    }
    // Los mismos que en la Biblioteca, sobre lo elegido o la ficha que se ve.
    if ev.is_command('o') || ev.is_command('r') || ev.is_command('i') {
        let varias = s.elegidas.cuantas() > 1;
        if varias && ev.is_command('r') {
            hacer(s, Obra::Finder, tx);
            return true;
        }
        let una = s.elegidas.ids.iter().next().filter(|_| !varias).cloned();
        let Some(id) = una.or_else(|| s.descarga_abierta.clone()) else {
            return false;
        };
        if ev.is_command('o') {
            return crate::entregar::abrir_lo_suyo(s, &id, tx);
        }
        if ev.is_command('i') {
            crate::vista::descargas::alternar_ficha(s, &id);
            return true;
        }
        crate::entregar::hacer(s, &id, Que::Finder, tx);
        return true;
    }
    if !s.elegidas.hay() {
        return false;
    }
    match &ev.key {
        Key::Escape => soltar(s),
        Key::Backspace | Key::Delete if ev.mods.cmd => {
            let ids = elegidas(s).into_iter().map(|f| f.id).collect();
            if !tirar(s, ids) {
                hacer(s, Obra::Quitar, tx);
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
