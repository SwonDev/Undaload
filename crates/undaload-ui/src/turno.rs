//! De qué se habla, y qué puede hacer cada mensaje. Todo lo que se escribe pasa primero por aquí: lo que es de algo ya enseñado,
//! descargado o en marcha lo resuelve la app al momento, sin buscar y sin modelo. «Esa», «el primero», «bórralo», «¿dónde está?»
//! y «páralo» van contra lo que se tiene delante.
//!
//! | La persona… | Cambia | Pregunta antes |
//! |---|---|---|
//! | pregunta | nada | nunca |
//! | pide descargar o señala lo enseñado | descarga eso | nunca |
//! | pide parar o seguir | eso | nunca |
//! | pide borrar una | a la Papelera, con «Deshacer» | nunca |
//! | pide borrar varias, o vaciar la Papelera | eso | una vez, con cuántas y cuánto ocupan |

use undaload_brain::acciones::es_si;
use undaload_brain::descargar::{
    self, DeLoHallado, de_lo_hallado, pide_descargar, pide_que_vuelva,
};
use undaload_brain::turno::{self as dice, Acto, Dato, De};
use undaload_engines::engine::EstadoDescarga;

use crate::descarga::{self, Acceso, Que, Situacion};
use crate::formato;
use crate::hallado::{self, AMedias, ParaBajar};
use crate::runtime;
use crate::state::{Fila, Mensaje, Resultado, Rol, State, Verificacion};

pub(crate) mod orden;
mod tema;

use tema::{Tema, de_que_se_habla, su_nombre};

/// Se enseñan y se cuentan estas; de más, cuántas son.
const CABEN: usize = 3;

/// La para, la sigue o la tira: antes hay que saber cuál es. Instalar ya se pregunta.
fn toca(acto: &Acto) -> bool {
    [Acto::Parar, Acto::Seguir, Acto::Borrar].contains(acto)
}

/// Lo atiende, si va de algo de aquí. Dice si lo ha hecho.
pub(crate) fn atender(s: &mut State, i: usize) -> bool {
    let dicho = s.mensajes[i].texto.clone();
    if s.un_camino && crate::unico::acepta_los_capitulos(s, i)
        || contestar_lo_pendiente(s, i)
        || otra_vez(s, i, &dicho)
        || hallado::atender(s, i)
        || un_si_de_mas(s, i)
    {
        return true;
    }
    if de_lo_que_se_ve(s, i, &dicho) {
        return true;
    }
    if de_una_nombrada(s, &dicho) {
        return true;
    }
    if descargar::dice_deshacer(&dicho)
        && !matches!(de_que_se_habla(s, i), Some(Tema::Descargas(_)))
    {
        contestar(s, t!("Ahora no hay nada que deshacer.").to_owned(), None);
        return true;
    }
    let Some(turno) = leida(s, i, &dicho) else {
        return nada_que_parar(s, &dicho) || puede_que_la_quiera(s, i, &dicho);
    };
    // Desde un móvil no se tira nada sin estar delante del Mac.
    if s.mensajes[i].desde_movil
        && turno
            .actos
            .iter()
            .any(|a| [Acto::Borrar, Acto::Vaciar].contains(a))
    {
        return false;
    }
    if turno.actos == [Acto::Vaciar] {
        return vaciar(s);
    }
    let turno = aclarado(s, turno, &dicho);
    let mut suyas = de_cual(s, i, &turno.de, &turno.actos);
    // «El disco ese», y lo último que se nombró es un programa: si solo hay un disco, es ese; si no consta, elige quien entiende la frase.
    if s.un_camino {
        match la_que_dice(s, &turno, suyas, &dicho) {
            Some(las) => suyas = las,
            None => return false,
        }
    }
    let instala = turno.actos.contains(&Acto::Instalar);
    if turno.de == De::Todo {
        todo_lo_que_se_prepara(s, &turno.actos);
    }
    // Las que aún buscan a quien las comparte no están en la lista, y también son de esa obra.
    let preparan = if turno.actos.contains(&Acto::Borrar) {
        las_que_se_preparan(s, &turno.de, &suyas)
    } else {
        Vec::new()
    };
    // «Páralo», detrás de ocho que se pusieron de una vez, es también las que aún no han entrado en la lista.
    if s.un_camino
        && turno
            .actos
            .iter()
            .any(|a| matches!(a, Acto::Parar | Acto::Seguir))
    {
        let claves = las_que_se_preparan(s, &turno.de, &suyas);
        crate::agente::parar_al_llegar(s, &claves, turno.actos.contains(&Acto::Parar));
    }
    if suyas.is_empty() && preparan.is_empty() {
        return !instala && (de_su_tema(s, i, &turno) || no_hay_ninguna(s, i, &turno));
    }
    // Desde un móvil no se tiene delante lo que se pregunta.
    if instala && s.mensajes[i].desde_movil {
        return false;
    }
    s.pensando = false;
    if instala {
        instalar(s, &suyas, &turno.actos);
        return true;
    }
    if undaload_brain::turno::cancela(&s.mensajes[i].texto) {
        // «Cancélala» es que no siga bajando: lo que ya está entero no se tira por eso.
        suyas.retain(|f| f.estado != EstadoDescarga::Completada);
        if suyas.is_empty() && preparan.is_empty() {
            return false;
        }
    }
    if turno.actos.contains(&Acto::Borrar) {
        // Nombradas una a una, se sabe cuáles son: no se pregunta.
        let nombradas = match &turno.de {
            De::Llamada(palabras) => las_llamadas(&suyas, palabras).is_empty(),
            _ => false,
        };
        let pregunta = if nombradas {
            Pregunta::Nunca
        } else {
            Pregunta::SiSonVarias
        };
        return borrar(s, &suyas, preparan, pregunta);
    }
    if s.un_camino && matches!(turno.actos[..], [Acto::Parar | Acto::Seguir]) {
        para_o_sigue(s, turno.actos[0], suyas);
        return true;
    }
    let mut dicho: Vec<String> = Vec::new();
    if suyas.len() > 2 && turno.actos == [Acto::ComoVa] {
        dicho.push(como_van(s, &suyas));
    } else {
        for f in suyas.iter().take(CABEN) {
            dicho.push(de_una(s, f, &turno.actos));
        }
        if suyas.len() > CABEN {
            dicho.push(tf!("Y {} más.", suyas.len() - CABEN));
        }
    }
    let ids = suyas.into_iter().map(|f| f.id).collect();
    contestar(s, dicho.join(" "), Some(ParaBajar::Suyas(ids)));
    true
}

/// De las que parece que habla, las que son lo que ha dicho y admiten lo que pide. Nada si hay otras a las que les pega más: entonces no
/// consta cuál es.
fn la_que_dice(s: &State, turno: &dice::Turno, suyas: Vec<Fila>, dicho: &str) -> Option<Vec<Fila>> {
    if turno.de != De::Eso {
        return Some(suyas);
    }
    let puede = |f: &Fila| match turno.actos[..] {
        [Acto::Parar] => descarga::se_puede_pausar(s, f),
        [Acto::Seguir] => descarga::se_puede_seguir(s, f),
        _ => true,
    };
    let clase = dice::de_que_dice_que_es(dicho);
    let es = |f: &Fila| clase.is_none_or(|c| es_de(s, f, c));
    let cambia = turno.actos.iter().any(toca);
    if suyas.is_empty() && (!cambia || clase.is_none())
        || !suyas.is_empty() && suyas.iter().all(es) && suyas.iter().any(puede)
    {
        return Some(suyas);
    }
    let otras: Vec<Fila> = crate::candado::filas(s)
        .into_iter()
        .filter(|f| es(f) && puede(f))
        .collect();
    match (&otras[..], clase) {
        // Ninguna otra puede ser: se dice cómo está la que se había nombrado.
        ([], None) => Some(suyas),
        ([_], Some(_)) => Some(otras),
        // Solo hay un disco, y no se puede parar: también es ese, y se dice cómo está.
        ([], Some(_)) => {
            let mut suya: Vec<Fila> = crate::candado::filas(s);
            suya.retain(es);
            (suya.len() == 1).then_some(suya)
        }
        _ => None,
    }
}

/// Qué es una descarga, por de dónde salió o por su archivo.
fn clase_de_la_descarga(s: &State, f: &Fila) -> undaload_sources::category::Category {
    use undaload_sources::category::Category;
    let vistos = s.mensajes.iter().rev().flat_map(|m| {
        let copias = m.entera.iter().flat_map(|o| &o.copias);
        m.resultados.iter().chain(copias)
    });
    let es_ella = |r: &&Resultado| s.bajados.get(&r.clave()) == Some(&f.id);
    let suyo = vistos.chain(&s.resultados).find(es_ella);
    if let Some(r) = suyo.filter(|r| r.hit.category != Category::Otros) {
        return r.hit.category;
    }
    if f.proyecto.is_some() {
        return Category::Programas;
    }
    match crate::encargo::clase(s, f) {
        "audio" => Category::Music,
        "vídeo" => Category::Movies,
        _ => Category::Otros,
    }
}

fn es_de(s: &State, f: &Fila, c: undaload_brain::assistant::Category) -> bool {
    use undaload_sources::category::Category;
    let de_ver = |c| matches!(c, Category::Movies | Category::Tv | Category::Anime);
    let suya = clase_de_la_descarga(s, f);
    let Some(pide) = crate::consultor::categoria_de(c) else {
        return true;
    };
    // Los juegos del Mac van en el catálogo de programas.
    let programa = |c| matches!(c, Category::Games | Category::Programas);
    suya == pide || de_ver(suya) && de_ver(pide) || programa(suya) && programa(pide)
}

/// Lo mismo, para quien lee la lista.
pub(crate) fn que_es(s: &State, f: &Fila) -> &'static str {
    use undaload_sources::category::Category;
    match clase_de_la_descarga(s, f) {
        Category::Movies => "film",
        Category::Tv | Category::Anime => "series",
        Category::Music => "music",
        Category::Libros => "book",
        Category::Games => "game",
        Category::Programas | Category::Android => "program",
        _ => "file",
    }
}

/// De las que se está hablando ahora, por su identificador.
pub(crate) fn de_las_que_se_habla(s: &State) -> Vec<String> {
    let suyas = las_de_ahora(s, s.mensajes.len());
    suyas.into_iter().map(|f| f.id).collect()
}

/// Para o sigue todas, y lo cuenta cuando consta. De las que no se pueden parar ni seguir se dice cómo están, si no hay otra.
fn para_o_sigue(s: &mut State, acto: Acto, suyas: Vec<Fila>) {
    let ids: Vec<String> = suyas.iter().map(|f| f.id.clone()).collect();
    let (pueden, demas): (Vec<Fila>, Vec<Fila>) = suyas.into_iter().partition(|f| {
        if acto == Acto::Parar {
            descarga::se_puede_pausar(s, f)
        } else {
            descarga::se_puede_seguir(s, f)
        }
    });
    if pueden.is_empty() {
        let dicho: Vec<String> = demas
            .iter()
            .take(CABEN)
            .map(|f| de_una(s, f, &[acto]))
            .collect();
        contestar(s, dicho.join(" "), Some(ParaBajar::Suyas(ids)));
        return;
    }
    let (texto, camino) = orden::mandar(s, acto, pueden);
    contestar(s, texto, Some(ParaBajar::Suyas(ids)));
    s.en_camino.push(camino);
}

/// Lo mismo que [`hacer_con`]. Si la app ya había preguntado si borra justo esas, antes de ese mensaje, volver a mandarlo es su sí.
///
/// Lo que aún baja se cancela sin preguntar, que «Deshacer» lo vuelve a poner; de varias enteras se pregunta. Con `desconfia`, siempre;
/// y de lo que se borra sin pasar por la Papelera, también.
pub(crate) fn hacer_lo_elegido(
    s: &mut State,
    hasta: usize,
    acto: Acto,
    ids: &[String],
    desconfia: bool,
) -> bool {
    let ya_preguntado = |m: &Mensaje| {
        matches!(&m.para_bajar, Some(ParaBajar::PideBorrar(suyas))
            if suyas.len() == ids.len() && ids.iter().all(|id| suyas.contains(id)))
    };
    let pregunta = s.mensajes[..hasta].iter().rposition(ya_preguntado);
    match pregunta.filter(|_| acto == Acto::Borrar && !ids.is_empty()) {
        Some(j) => {
            aceptar(s, j);
            true
        }
        None => {
            let entera = |id: &String| s.fila_por_id(id).is_some_and(|f| f.terminada());
            let pregunta = if desconfia {
                Pregunta::Siempre
            } else if ids.iter().any(entera) {
                Pregunta::SiSonVarias
            } else {
                Pregunta::Nunca
            };
            hacer_preguntando(s, acto, ids, pregunta)
        }
    }
}

/// Hace eso con esas, elegidas por quien ha entendido la frase, y lo cuenta. Dice si había alguna.
pub(crate) fn hacer_con(s: &mut State, acto: Acto, ids: &[String]) -> bool {
    hacer_preguntando(s, acto, ids, Pregunta::SiSonVarias)
}

fn hacer_preguntando(s: &mut State, acto: Acto, ids: &[String], pregunta: Pregunta) -> bool {
    let todas = crate::candado::filas(s);
    let suyas: Vec<Fila> = ids
        .iter()
        .filter_map(|id| todas.iter().find(|f| f.id == *id).cloned())
        .collect();
    let preparan: Vec<String> = ids
        .iter()
        .filter(|id| s.altas.contains_key(*id))
        .cloned()
        .collect();
    if suyas.is_empty() && preparan.is_empty() {
        return false;
    }
    if acto == Acto::Borrar {
        return borrar(s, &suyas, preparan, pregunta);
    }
    if matches!(acto, Acto::Parar | Acto::Seguir) && !suyas.is_empty() {
        crate::agente::parar_al_llegar(s, &preparan, acto == Acto::Parar);
        para_o_sigue(s, acto, suyas);
        return true;
    }
    if matches!(acto, Acto::Parar | Acto::Seguir) {
        crate::agente::parar_al_llegar(s, &preparan, acto == Acto::Parar);
    }
    let mut dicho: Vec<String> = Vec::new();
    for f in suyas.iter().take(CABEN) {
        dicho.push(de_una(s, f, &[acto]));
    }
    for c in &preparan {
        let nombres = tf!("«{}»", como_se_llama_la_que_se_prepara(s, c));
        dicho.push(if crate::agente::se_para_al_llegar(s, c) {
            tf!(
                "{nombres} se está preparando, y se queda parada en cuanto termine. Dime «sigue» cuando quieras."
            )
        } else {
            tf!("{nombres} se está preparando: aún no tiene sitio ni se sabe cuánto le queda.")
        });
    }
    if suyas.len() > CABEN {
        dicho.push(tf!("Y {} más.", suyas.len() - CABEN));
    }
    let suyos = suyas.into_iter().map(|f| f.id).collect();
    contestar(s, dicho.join(" "), Some(ParaBajar::Suyas(suyos)));
    true
}

/// Lo que resuelve la app sola no espera a lo que esté en marcha: parar, menos que nada. Pone el mensaje y lo contesta. Dice si
/// era de esto; si no, no ha tocado nada.
pub(crate) fn al_momento(s: &mut State, texto: &str) -> bool {
    let i = s.mensajes.len();
    // Con una tarea en marcha, o pensando, «para» a secas es para ella.
    let a_secas = ["para", "stop", "停", "暂停"]
        .contains(&formato::llano(texto).trim_matches(['.', '!', '¡']));
    let aconseja = crate::consejo::mirando(s);
    if a_secas && (s.pensando || aconseja || crate::agente::en_marcha(s).is_some()) {
        return false;
    }
    // Dar las gracias no interrumpe nada, y se contesta.
    let trabaja = s.pensando || crate::agente::ocupada(s).is_some();
    if trabaja && !crate::agente::espera_permiso(s) && crate::con_un_si::es_gracias(texto) {
        let pensaba = s.pensando;
        runtime::dice_la_persona(s, texto.to_owned());
        contestar(s, t!("De nada.").to_owned(), None);
        s.pensando = pensaba;
        return true;
    }
    let de_lo_visto = dice::de_lo_visto(texto).is_some();
    let suyo = de_lo_visto
        || !las_que_nombra(s, texto).is_empty()
        || leida(s, i, texto).is_some_and(|t| {
            let t = aclarado(s, t, texto);
            t.actos == [Acto::Vaciar]
                || !de_cual(s, i, &t.de, &t.actos).is_empty()
                || t.de == De::Eso
                    && !t.actos.contains(&Acto::Instalar)
                    && (de_que_se_habla(s, i).is_some()
                        || !trabaja
                            && t.actos.iter().any(toca)
                            && !crate::candado::filas(s).is_empty())
        });
    let contesta = (es_si(texto) || crate::con_un_si::es_no(texto)) && queda_pendiente(s, i);
    let otra_vez = cual_pide_otra_vez(s, i, texto).is_some()
        || descargar::dice_deshacer(texto)
        || descargar::puede_que_pida_descargarla(texto) && de_que_se_habla(s, i).is_some();
    if !suyo && !contesta && !otra_vez && !hallado::es_de_lo_hallado(s, i, texto) {
        return false;
    }
    // «Páralo», mientras se busca o se piensa: nada de lo que estaba en camino puede empezar después.
    let lo_para = leida(s, i, texto)
        .is_some_and(|t| t.actos.contains(&Acto::Parar) && matches!(t.de, De::Eso | De::Todo));
    runtime::dice_la_persona(s, texto.to_owned());
    let atendido = atender(s, i);
    if atendido && lo_para {
        crate::unico::detener(s);
    }
    // Lo que se contesta de paso no acaba lo que se estaba pensando.
    s.pensando |= crate::unico::en_marcha(s);
    if !atendido {
        // Se ha quedado en nada: que siga su camino como si no se hubiera mirado.
        s.mensajes.truncate(i);
    }
    atendido
}

/// Las descargas que nombra una pregunta, con las palabras que sea. Vacío si no pregunta nada de ellas.
fn las_que_nombra(s: &State, dicho: &str) -> Vec<Fila> {
    if dice::pregunta_por(dicho).is_empty() {
        return Vec::new();
    }
    let palabras = |t: &str| -> Vec<String> {
        let t = formato::llano(t);
        let suyas = t
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty());
        suyas.map(str::to_owned).collect()
    };
    let suyas = palabras(dicho);
    // Su nombre, sin el año, la temporada ni la calidad.
    let nombrada = |f: &Fila| {
        let titulo = f.titulo();
        let nombre = palabras(titulo.split(['(', '·', '[']).next().unwrap_or(&titulo));
        nombre.concat().chars().count() > 2 && nombre.iter().all(|p| suyas.contains(p))
    };
    let mut filas = crate::candado::filas(s);
    filas.retain(nombrada);
    if filas.len() > CABEN {
        Vec::new()
    } else {
        filas
    }
}

/// Pregunta algo de una descarga que nombra: se contesta.
fn de_una_nombrada(s: &mut State, dicho: &str) -> bool {
    let filas = las_que_nombra(s, dicho);
    if filas.is_empty() {
        return false;
    }
    let actos = dice::pregunta_por(dicho);
    let dicho: Vec<String> = filas.iter().map(|f| de_una(s, f, &actos)).collect();
    let ids = filas.into_iter().map(|f| f.id).collect();
    contestar(s, dicho.join(" "), Some(ParaBajar::Suyas(ids)));
    true
}

/// Pregunta o comenta algo de lo que tiene delante: se le dice lo que consta, y no se toca nada.
fn de_lo_que_se_ve(s: &mut State, i: usize, dicho: &str) -> bool {
    let Some(habla) = dice::de_lo_visto(dicho) else {
        return false;
    };
    if habla.datos == [Dato::Perder] {
        let suyas = de_cual(s, i, &habla.de, &[]);
        let [una] = &suyas[..] else { return false };
        let texto = tf!(
            "Si borras «{}», va a la Papelera: con «Deshacer» vuelve entera, y se pierde solo si vacías la Papelera.",
            crate::candado::titulo(s, una)
        );
        let ids = vec![una.id.clone()];
        contestar(s, texto, Some(ParaBajar::Suyas(ids)));
        return true;
    }
    let n = match habla.de {
        De::Una(n) => n,
        De::Ultima if s.un_camino => {
            hallado::lo_que_se_ensena(s, i).map_or(0, |v| v.len().saturating_sub(1))
        }
        De::Eso => 0,
        // Si nombra otra cosa, no es de lo que se ve.
        _ => return false,
    };
    // De la que no ha salido no consta nada, aunque se vean otras que se parecen.
    if habla.de == De::Eso
        && let Some(Tema::NoEsta(j)) = de_que_se_habla(s, i)
    {
        let nombre = su_nombre(s, j);
        contestar(
            s,
            tf!("{nombre} no está en Descargas: no la he encontrado."),
            None,
        );
        return true;
    }
    let Some(vistos) = hallado::lo_que_se_ensena(s, i) else {
        return false;
    };
    // «¿Cuánto ocupa?», con la de 2017 y la de 1990 delante: de cuál habla lo sabe quien ha seguido la conversación.
    let anos: std::collections::BTreeSet<_> = vistos.iter().filter_map(|r| r.ficha.año).collect();
    if s.un_camino && habla.de == De::Eso && anos.len() > 1 {
        return false;
    }
    let Some(r) = vistos.get(n) else { return false };
    // «La primera», detrás de una lista: la elige, y falta que diga si la quiere.
    if s.un_camino
        && habla.datos.is_empty()
        && solo_la_elige(dicho)
        && matches!(habla.de, De::Una(_) | De::Ultima)
        && r.descargable()
    {
        let texto = tf!("{} ¿La descargo?", hallado::como_es_esa(s, r));
        let r = r.clone();
        s.pensando = false;
        s.mensajes.push(Mensaje {
            resultados: vec![r],
            para_bajar: Some(ParaBajar::Ofrece),
            ..Mensaje::nuevo(Rol::Asistente, texto)
        });
        return true;
    }
    let texto = hallado::lo_que_consta(s, r, &vistos, &habla.datos);
    contestar(s, texto, None);
    true
}

/// «La primera», «vale, el segundo»: la elige. «Qué buena pinta tiene la primera» solo lo comenta.
pub(crate) fn solo_la_elige(dicho: &str) -> bool {
    const SOLO: &[&str] = &[
        "la", "el", "lo", "the", "one", "of", "them", "de", "esas", "esos", "todas", "vale", "ok",
        "okay", "pues", "venga", "mejor", "esa", "ese", "me", "quedo", "con", "quiero", "elijo",
        "prefiero", "ponme", "i", "ll", "take", "want", "pick", "please", "porfa", "primera",
        "primero", "segunda", "segundo", "tercera", "tercero", "cuarta", "cuarto", "quinta",
        "quinto", "ultima", "ultimo", "antigua", "antiguo", "vieja", "viejo", "nueva", "nuevo",
        "moderna", "older", "old", "newer", "new", "first", "second", "third", "fourth", "fifth",
        "last",
    ];
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return dicho.chars().filter(|c| c.is_alphanumeric()).count() <= 5;
    }
    let llano = formato::llano(dicho);
    let mut palabras = llano
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty());
    palabras.all(|p| SOLO.contains(&p))
}

/// Lo dice la app. Al modelo solo le queda que lo ha contestado: los nombres los pone cualquiera.
fn contestar(s: &mut State, texto: String, para_bajar: Option<ParaBajar>) {
    s.pensando = false;
    s.mensajes.push(Mensaje {
        eco: hallado::eco(),
        para_bajar,
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
}

/// «¿Dónde está?», «páralo», sin nada en Descargas ni a la vista: se dice, y no se busca «dónde está».
fn no_hay_ninguna(s: &mut State, i: usize, turno: &dice::Turno) -> bool {
    // De cómo va lo que se descarga ya se contesta en su sitio.
    let de_abrir = |a: &Acto| [Acto::Abrir, Acto::Finder, Acto::ComoVa].contains(a);
    let sin_tema = turno.de == De::Eso && de_que_se_habla(s, i).is_none();
    if sin_tema && turno.actos.iter().any(toca) {
        let filas = crate::candado::filas(s);
        if !filas.is_empty() {
            let nombres: Vec<String> = filas
                .iter()
                .take(CABEN)
                .map(|f| tf!("«{}»", crate::candado::titulo(s, f)))
                .collect();
            let nombres =
                formato::enumerar(&nombres.iter().map(String::as_str).collect::<Vec<_>>());
            contestar(
                s,
                tf!("No sé de cuál hablas: dime su nombre. En Descargas tienes {nombres}."),
                None,
            );
            let titulos: Vec<String> = filas
                .iter()
                .take(CABEN)
                .map(|f| crate::candado::titulo(s, f))
                .collect();
            let con_su_orden = |t: &String| match turno.actos.iter().find(|a| toca(a)) {
                Some(Acto::Parar) => tf!("Para «{t}»"),
                Some(Acto::Seguir) => tf!("Sigue «{t}»"),
                _ => tf!("Borra «{t}»"),
            };
            let opciones = titulos.iter().map(con_su_orden).collect();
            if let Some(m) = s.mensajes.last_mut() {
                m.opciones = opciones;
            }
            return true;
        }
    }
    if turno.de != De::Eso
        || turno.actos.iter().any(de_abrir)
        || !crate::candado::filas(s).is_empty()
        || de_que_se_habla(s, i).is_some()
    {
        return false;
    }
    contestar(s, t!("Aún no hay nada en Descargas.").to_owned(), None);
    true
}

/// Un «vale» a algo que ya está hecho, o que solo se ha contado, no pide nada: ni se busca «vale» ni se hace otra vez.
fn un_si_de_mas(s: &mut State, i: usize) -> bool {
    let dicho = &s.mensajes[i].texto;
    if crate::con_un_si::es_gracias(dicho) {
        contestar(s, t!("De nada.").to_owned(), None);
        return true;
    }
    if !es_si(dicho) {
        return false;
    }
    let ultimo = s.mensajes[..i].iter().rfind(|m| m.rol == Rol::Asistente);
    let ya_esta = ultimo.is_some_and(|m| {
        (m.eco == hallado::eco() || m.para_bajar.is_some())
            && m.para_bajar != Some(ParaBajar::Ofrece)
            && m.opciones.is_empty()
            && m.encargo.is_none()
            && m.propuesta.is_none()
    });
    if ya_esta {
        contestar(s, t!("Vale. Dime si quieres algo más.").to_owned(), None);
    }
    ya_esta
}

/// «Déjalo», sin nada en marcha: no hay nada que parar, ni es un título.
fn nada_que_parar(s: &mut State, dicho: &str) -> bool {
    if !crate::con_un_si::es_parar(dicho) {
        return false;
    }
    let en_marcha = crate::candado::filas(s)
        .iter()
        .any(|f| descarga::se_puede_pausar(s, f));
    if en_marcha {
        return false;
    }
    contestar(s, t!("Vale, lo dejo.").to_owned(), None);
    true
}

/// Ha escrito otra cosa: lo que se le preguntaba deja de estar en pie, y lo dicho deja de preguntarlo. Una pregunta suya no lo
/// toca: puede que la haga para decidirse.
pub(crate) fn dejar_lo_propuesto(s: &mut State, i: usize) {
    use crate::state::EstadoPropuesta;
    if undaload_brain::parar::pregunta(&s.mensajes[i].texto) {
        return;
    }
    let desde = s.mensajes[..i]
        .iter()
        .rposition(|m| m.rol == Rol::Usuario)
        .unwrap_or(0);
    for j in desde..i {
        if let Some(id) = s.mensajes[j].encargo {
            crate::encargo::descartar(s, id);
        }
        let Some(m) = s.mensajes.get_mut(j) else {
            continue;
        };
        if let Some(p) = m
            .propuesta
            .as_mut()
            .filter(|p| p.estado == EstadoPropuesta::Pendiente)
        {
            p.estado = EstadoPropuesta::Descartada;
        }
        if matches!(
            m.para_bajar,
            Some(ParaBajar::Ofrece | ParaBajar::PideBorrar(_) | ParaBajar::PideVaciar(_))
        ) {
            m.para_bajar = None;
        }
    }
}

/// ¿Lo último que se dijo es una pregunta de las de aquí?
fn queda_pendiente(s: &State, i: usize) -> bool {
    let ultimo = s.mensajes[..i].iter().rfind(|m| m.rol == Rol::Asistente);
    ultimo.is_some_and(|m| {
        matches!(
            m.para_bajar,
            Some(ParaBajar::PideBorrar(_) | ParaBajar::PideVaciar(_))
        )
    })
}

/// El sí o el no a lo que se acaba de preguntar.
fn contestar_lo_pendiente(s: &mut State, i: usize) -> bool {
    let Some(j) = s.mensajes[..i]
        .iter()
        .rposition(|m| m.rol == Rol::Asistente)
    else {
        return false;
    };
    if !matches!(
        s.mensajes[j].para_bajar,
        Some(ParaBajar::PideBorrar(_) | ParaBajar::PideVaciar(_))
    ) {
        return false;
    }
    let dicho = s.mensajes[i].texto.clone();
    if es_si(&dicho) {
        aceptar(s, j);
        return true;
    }
    let suyas_del_no = match &s.mensajes[j].para_bajar {
        Some(ParaBajar::PideBorrar(ids)) => ids.clone(),
        _ => Vec::new(),
    };
    // Lo que diga después manda: la pregunta deja de estar en pie.
    s.mensajes[j].para_bajar = None;
    if crate::con_un_si::es_no(&dicho) {
        // Si se pararon para preguntar, así se quedan, y se dice.
        let paradas = s.un_camino && {
            let suyas = suyas_del_no.iter().filter_map(|id| s.fila_por_id(id));
            suyas.into_iter().any(|f| descarga::se_puede_seguir(s, &f))
        };
        let texto = if paradas {
            t!("Vale, no borro nada. Siguen paradas: dime «sigue» cuando quieras.")
        } else {
            t!("Vale, no toco nada.")
        };
        contestar(
            s,
            texto.to_owned(),
            paradas.then_some(ParaBajar::Suyas(suyas_del_no)),
        );
        return true;
    }
    false
}

/// Ha dicho que sí, pulsando o escribiéndolo, a lo que preguntaba ese mensaje. Vale una vez.
pub fn aceptar(s: &mut State, j: usize) {
    let Some(que) = s.mensajes.get_mut(j).and_then(|m| m.para_bajar.take()) else {
        return;
    };
    match que {
        ParaBajar::PideBorrar(ids) => {
            // Desde que se preguntó, alguna que se preparaba puede haber entrado ya en la lista.
            let en_la_lista = |s: &State, id: &String| {
                let ya = s.fila_por_id(id).is_some();
                if ya {
                    Some(id.clone())
                } else {
                    let suyo = s.bajados.get(id)?;
                    s.fila_por_id(suyo).map(|f| f.id)
                }
            };
            let (mut filas, mut altas): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
            for id in &ids {
                match en_la_lista(s, id) {
                    Some(suyo) if !filas.contains(&suyo) => filas.push(suyo),
                    None if s.altas.contains_key(id) => altas.push(id.clone()),
                    _ => {}
                }
            }
            if filas.len() + altas.len() < ids.len() {
                let quedan: Vec<Fila> = filas.iter().filter_map(|id| s.fila_por_id(id)).collect();
                if quedan.is_empty() && altas.is_empty() {
                    contestar(s, t!("Eso ya no está en Descargas.").to_owned(), None);
                } else {
                    borrar(s, &quedan, altas, Pregunta::SiSonVarias);
                }
                return;
            }
            let suyas: Vec<Fila> = filas.iter().filter_map(|id| s.fila_por_id(id)).collect();
            borrar_ya(s, &suyas, &altas);
        }
        // Desde que se preguntó ha cambiado lo que hay: el sí era para otra cosa.
        ParaBajar::PideVaciar(apuntes) if apuntes != los_de_la_papelera(s) => {
            vaciar(s);
        }
        ParaBajar::PideVaciar(apuntes) => {
            crate::biblioteca::acciones::vaciar_estos(s, apuntes);
            contestar(s, t!("Vaciando la Papelera de Undaload.").to_owned(), None);
        }
        otro => {
            if let Some(m) = s.mensajes.get_mut(j) {
                m.para_bajar = Some(otro);
            }
        }
    }
}

/// Deja en pie lo que hay, sin hacer nada.
pub fn dejarlo(s: &mut State, j: usize) {
    if let Some(m) = s.mensajes.get_mut(j) {
        m.para_bajar = None;
    }
}

/// Puede que pida descargarla, y no está claro: se le enseña la que tiene delante con su botón o, si no hay, se dice qué pasa con
/// ella. Lo dice la app, que es quien lo sabe.
fn puede_que_la_quiera(s: &mut State, i: usize, dicho: &str) -> bool {
    if !descargar::puede_que_pida_descargarla(dicho) || !descargar::como_se_llaman(dicho).is_empty()
    {
        return false;
    }
    lo_que_consta_de_eso(s, i)
}

/// Contesta con lo que la app sabe de aquello de lo que se habla. Dice si sabía algo.
pub(crate) fn lo_que_consta_de_eso(s: &mut State, i: usize) -> bool {
    match de_que_se_habla(s, i) {
        Some(Tema::Ensenada(_)) => {
            s.pensando = false;
            s.mensajes.push(Mensaje::nuevo(Rol::Asistente, ""));
            let nuevo = s.mensajes.len() - 1;
            let hay = hallado::ofrece_lo_de_delante(s, nuevo);
            if !hay {
                s.mensajes.truncate(nuevo);
            }
            hay
        }
        Some(Tema::Descargas(_)) => {
            let Some(va) = como_va_eso(s, i) else {
                return false;
            };
            contestar(s, va, None);
            true
        }
        Some(_) => de_su_tema(
            s,
            i,
            &dice::Turno {
                actos: vec![Acto::ComoVa],
                de: De::Eso,
            },
        ),
        None => false,
    }
}

/// Lo que pide. «Quítala», a secas, es borrarla si se está hablando de una descarga.
fn leida(s: &State, i: usize, dicho: &str) -> Option<dice::Turno> {
    let la_quita = || {
        // Sin haber hablado de ninguna también: se le pregunta cuál.
        let de_una = match de_que_se_habla(s, i) {
            Some(Tema::Ensenada(_)) => false,
            Some(_) => true,
            None => !crate::candado::filas(s).is_empty(),
        };
        (de_una && dice::quita_eso(dicho)).then(|| dice::Turno {
            actos: vec![Acto::Borrar],
            de: De::Eso,
        })
    };
    dice::leer(dicho).or_else(la_quita)
}

/// «Bórrala anda, q no la voy a ver», «delete it, I'm not going to watch it»: lo que sobra no nombra ninguna. Manda el trozo
/// que lleva la orden, y si no, el pronombre.
fn aclarado(s: &State, turno: dice::Turno, dicho: &str) -> dice::Turno {
    let De::Llamada(palabras) = &turno.de else {
        return turno;
    };
    let filas = crate::candado::filas(s);
    if !las_llamadas(&filas, palabras).is_empty() || !cada_nombre(&filas, palabras).is_empty() {
        return turno;
    }
    if let Some(corto) = dice::de_un_trozo(dicho) {
        return corto;
    }
    let de = if turno.actos.iter().any(|a| a.cambia()) && dice::es_de_eso(palabras) {
        De::Eso
    } else {
        turno.de
    };
    dice::Turno { de, ..turno }
}

/// No salió, y la pide otra vez: se busca la misma, y no lo que el modelo crea que es «esa».
fn buscarla_otra_vez(s: &mut State, i: usize, n: usize) -> bool {
    let suyo = |b: &&crate::state::Busqueda| Some(b.id) == s.mensajes[n].busqueda;
    let buscado = || s.busqueda.as_ref().filter(suyo).map(|b| b.texto.clone());
    let citada = || {
        undaload_brain::salida::citas(&s.mensajes[n].texto)
            .into_iter()
            .next()
    };
    let Some(consulta) = s.mensajes[n]
        .consulta
        .clone()
        .or_else(buscado)
        .or_else(citada)
    else {
        return false;
    };
    let suya = s
        .busqueda
        .as_ref()
        .filter(|b| Some(b.id) == s.mensajes[n].busqueda && !b.dicho.is_empty());
    // Con las palabras con que la pidió: ahí van también su clase y su idioma.
    let pedida = suya.map_or_else(|| tf!("Descarga «{consulta}»"), |b| b.dicho.clone());
    if !crate::seguidas::buscar_lo_nombrado(s, i, &pedida) {
        return false;
    }
    if let Some(b) = &mut s.busqueda {
        b.dicho = pedida;
    }
    true
}

/// La que se quitó, o la que no salió, si es la que pide otra vez. Y si es que no salió.
fn cual_pide_otra_vez(s: &State, i: usize, dicho: &str) -> Option<(usize, bool)> {
    let (n, no_salio) = match de_que_se_habla(s, i)? {
        Tema::Quitada(n) => (n, false),
        Tema::NoEsta(n) => (n, true),
        _ => return None,
    };
    let nombre = [su_nombre(s, n)];
    // Lo que va delante de la coma es arrepentirse: «actually no, download it again».
    let detras = dicho.split_once([',', '，']).map_or(dicho, |(_, d)| d);
    let lo_pide = |d: &str| {
        let esa = matches!(
            de_lo_hallado(d, &nombre),
            Some(DeLoHallado::Todo | DeLoHallado::Una(0))
        );
        pide_descargar(d) && esa
    };
    // «Era broma», «déjala», «devuélvela»: de una quitada es que vuelva.
    let vuelve = !no_salio && pide_que_vuelva(dicho);
    (vuelve || descargar::pide_otra_vez(dicho) || lo_pide(dicho) || lo_pide(detras))
        .then_some((n, no_salio))
}

/// «Bueno no, descárgala otra vez»: lo que se acaba de quitar vuelve, y lo que no salió se busca otra vez.
fn otra_vez(s: &mut State, i: usize, dicho: &str) -> bool {
    let Some((n, no_salio)) = cual_pide_otra_vez(s, i, dicho) else {
        return false;
    };
    if no_salio {
        return buscarla_otra_vez(s, i, n);
    }
    let suyas = match &s.mensajes[n].para_bajar {
        Some(ParaBajar::Borradas(suyas, false)) if suyas.enlaces.is_empty() => {
            suyas.resultados.clone()
        }
        Some(ParaBajar::Borradas(..)) => {
            hallado::deshacer_hablando(s, n);
            contestar(s, t!("Hecho: vuelve a estar como antes.").to_owned(), None);
            return true;
        }
        Some(ParaBajar::Bajadas(_)) => hallado::las_copias(s, n),
        _ => Vec::new(),
    };
    if suyas.is_empty() {
        return false;
    }
    // Ya ha vuelto: «Deshacer» no la pediría otra vez.
    for j in 0..i {
        if matches!(
            s.mensajes[j].para_bajar,
            Some(ParaBajar::Borradas(_, false))
        ) && let Some(m) = s.mensajes.get_mut(j)
        {
            m.para_bajar = None;
        }
    }
    hallado::descargar_aparte(s, &suyas);
    true
}

/// «Páralo todo» es también lo que aún se prepara.
fn todo_lo_que_se_prepara(s: &mut State, actos: &[Acto]) {
    if actos.contains(&Acto::Parar) || actos.contains(&Acto::Seguir) {
        let claves: Vec<String> = s.altas.keys().cloned().collect();
        crate::agente::parar_al_llegar(s, &claves, actos.contains(&Acto::Parar));
    }
}

/// Habla de algo que no está en Descargas: se dice cómo está eso, y no se toca otra cosa.
fn de_su_tema(s: &mut State, i: usize, turno: &dice::Turno) -> bool {
    let filas = crate::candado::filas(s);
    let (sin_filas, baja_otra) = (filas.is_empty(), filas.iter().any(|f| !f.terminada()));
    if turno.de != De::Eso && !(turno.de == De::Todo && sin_filas) {
        return false;
    }
    let toca = |s: &mut State, texto: String, para_bajar| {
        contestar(s, texto, para_bajar);
        true
    };
    let deja = turno
        .actos
        .iter()
        .any(|a| [Acto::Parar, Acto::Borrar].contains(a));
    match de_que_se_habla(s, i) {
        Some(Tema::Prepara(n)) => de_lo_que_empieza(s, n, turno),
        Some(Tema::Quitada(n)) => {
            let sigue = match &s.mensajes[n].para_bajar {
                Some(suya @ ParaBajar::Borradas(_, papelera)) => Some((suya.clone(), *papelera)),
                _ => None,
            };
            let texto = if sigue.as_ref().is_some_and(|(_, p)| *p) {
                t!("En la Papelera. Con «Deshacer» vuelve a su sitio.").to_owned()
            } else {
                tf!(
                    "{} ya no está en Descargas. Si la quieres, dime «descárgala».",
                    su_nombre(s, n)
                )
            };
            toca(s, texto, sigue.map(|(p, _)| p))
        }
        Some(Tema::Buscando(n)) => {
            let nombre = su_nombre(s, n);
            if deja {
                if let Some(b) = &mut s.busqueda {
                    (b.se_descarga, b.la_queria) = (false, false);
                }
                return toca(
                    s,
                    tf!("Vale: si sale {nombre} te lo enseño, y no lo descargo."),
                    None,
                );
            }
            toca(
                s,
                tf!("Todavía estoy buscando {nombre}: aún no hay nada descargado."),
                None,
            )
        }
        Some(Tema::NoEsta(n)) => {
            let nombre = su_nombre(s, n);
            toca(
                s,
                tf!("{nombre} no está en Descargas: no la he encontrado."),
                None,
            )
        }
        // «¿Cuánto queda?», con otra descargándose, puede ser de esa.
        Some(Tema::Ensenada(_)) if turno.actos == [Acto::ComoVa] && baja_otra => false,
        Some(Tema::Ensenada(_)) => de_lo_ensenado(s, i, turno),
        Some(Tema::Descargas(_)) | None => false,
    }
}

/// Instalar cambia el Mac: se pregunta una vez y, con «Encargarse», ninguna. Lo que se haya leído de otros no lo manda.
fn instalar(s: &mut State, suyas: &[Fila], actos: &[Acto]) {
    use undaload_brain::acciones::Faena;
    let [una] = suyas else {
        let ids = suyas.iter().map(|f| f.id.clone()).collect();
        let dicho = t!("Tienes varias que encajan. ¿Cuál quieres?").to_owned();
        return contestar(s, dicho, Some(ParaBajar::Suyas(ids)));
    };
    let titulo = crate::candado::titulo(s, una);
    let sobre = (una.id.clone(), una.nombre.clone());
    let mut pedidos = vec![(sobre.clone(), Faena::Instalar)];
    if actos.contains(&Acto::Abrir) {
        pedidos.push((sobre, Faena::Abrir));
    }
    let id = match crate::encargo::proponer(s, &pedidos) {
        Ok(id) => id,
        Err(motivo) => return contestar(s, motivo, Some(ParaBajar::Suyas(vec![una.id.clone()]))),
    };
    let sola = crate::agente::encargarse::de_seguido(s) && !crate::agente::conversacion_marcada(s);
    let texto = if sola {
        tf!("Me pongo con «{titulo}».")
    } else {
        tf!("¿Instalo «{titulo}»?")
    };
    contestar(s, texto, None);
    if let Some(m) = s.mensajes.iter().rposition(|m| m.rol == Rol::Asistente)
        && let Some(m) = s.mensajes.get_mut(m)
    {
        m.encargo = Some(id);
        // Lo que pone cambia con ello.
        m.sabido = Some(String::new());
    }
    if sola {
        crate::encargo::aceptar(s, id);
    }
}

/// Lo recién pedido que aún no está en la lista: se contesta de ello. Pararlo es pararlo, y no quitarlo.
fn de_lo_que_empieza(s: &mut State, j: usize, turno: &dice::Turno) -> bool {
    let hace = |a: Acto| turno.actos.contains(&a);
    if hace(Acto::Borrar) {
        let nombres = hallado::los_de(s, j);
        let suyas = hallado::las_copias(s, j);
        hallado::deshacer_hablando(s, j);
        // Se puede volver a pedir: con «Deshacer» o diciéndolo.
        let vuelve = AMedias {
            resultados: suyas,
            ..AMedias::default()
        };
        let vuelve = (!vuelve.is_empty()).then_some(ParaBajar::Borradas(vuelve, false));
        contestar(s, tf!("He quitado {nombres} de Descargas."), vuelve);
        return true;
    }
    let claves = match &s.mensajes[j].para_bajar {
        Some(ParaBajar::Bajadas(claves)) => claves.clone(),
        _ => Vec::new(),
    };
    if hace(Acto::Parar) || hace(Acto::Seguir) {
        crate::agente::parar_al_llegar(s, &claves, hace(Acto::Parar));
    }
    // Lo que ha fallado se cuenta como está.
    if claves
        .iter()
        .any(|c| s.altas.get(c).is_some_and(|a| a.fallo.is_some()))
    {
        let texto = hallado::como_esta(s, j);
        contestar(s, texto, None);
        return true;
    }
    let nombres = hallado::los_de(s, j);
    let texto = if claves
        .iter()
        .any(|c| crate::agente::se_para_al_llegar(s, c))
    {
        tf!(
            "{nombres} se está preparando, y se queda parada en cuanto termine. Dime «sigue» cuando quieras."
        )
    } else {
        tf!("{nombres} se está preparando: aún no tiene sitio ni se sabe cuánto le queda.")
    };
    contestar(s, texto, None);
    true
}

/// Habla de lo que se le ha enseñado, y no está en Descargas: se dice eso, y cuánto ocupa si lo pregunta.
fn de_lo_ensenado(s: &mut State, i: usize, turno: &dice::Turno) -> bool {
    let Some(r) = hallado::lo_que_se_ve(s, i).filter(|_| turno.de == De::Eso) else {
        return false;
    };
    let nombre = crate::obra::de_tarjeta(s, &r);
    // «¿Cuánto ocupa?» es eso, y no si está descargada.
    if turno.actos == [Acto::Cuanto] {
        let texto = match r.hit.size.filter(|b| *b > 0) {
            Some(bytes) => tf!("«{nombre}» ocupa {}.", formato::tamano(bytes)),
            None => tf!("Quien publica «{nombre}» no dice cuánto ocupa."),
        };
        contestar(s, texto, None);
        return true;
    }
    let mut texto = if turno.actos.contains(&Acto::Seguir) {
        tf!(
            "«{nombre}» no está en Descargas, así que no hay nada que seguir. Si la quieres, dime «descárgala»."
        )
    } else if turno
        .actos
        .iter()
        .any(|a| [Acto::Parar, Acto::Borrar].contains(a))
    {
        tf!("«{nombre}» no está en Descargas: no hay nada que parar ni que borrar.")
    } else {
        tf!("«{nombre}» aún no está descargado.")
    };
    if turno.actos.contains(&Acto::Cuanto)
        && let Some(bytes) = r.hit.size.filter(|b| *b > 0)
    {
        texto.push(' ');
        texto.push_str(&tf!("Ocupa {}.", formato::tamano(bytes)));
    }
    contestar(s, texto, None);
    true
}

/// ¿Se habla de una que se ha enseñado y no se ha descargado?
pub(crate) fn se_habla_de_una_ensenada(s: &State, i: usize) -> bool {
    matches!(de_que_se_habla(s, i), Some(Tema::Ensenada(_)))
}

/// ¿Se está hablando de algo en concreto?
pub(crate) fn se_habla_de_algo(s: &State, i: usize) -> bool {
    de_que_se_habla(s, i).is_some()
}

/// Cómo va aquello de lo que se habla, si está en Descargas.
pub(crate) fn como_va_eso(s: &State, i: usize) -> Option<String> {
    let suyas = las_de_ahora(s, i);
    let dicho: Vec<String> = suyas
        .iter()
        .take(CABEN)
        .map(|f| tf!("«{}»: {}.", crate::candado::titulo(s, f), como_va(s, f)))
        .collect();
    (!dicho.is_empty()).then(|| dicho.join(" "))
}

/// Las descargas de las que se habla, en su orden. Vacío si no se habla de ninguna.
fn las_de_ahora(s: &State, i: usize) -> Vec<Fila> {
    match de_que_se_habla(s, i) {
        Some(Tema::Descargas(suyas)) => suyas,
        _ => Vec::new(),
    }
}

/// Las que se llaman así. Con todas sus palabras enteras, si hay alguna: «Faro 1» no es «Faro 10».
fn las_llamadas(filas: &[Fila], palabras: &[String]) -> Vec<Fila> {
    let palabras: Vec<String> = palabras.iter().map(|p| formato::llano(p)).collect();
    let titulos = filas.iter().map(|f| (f, formato::llano(&f.titulo())));
    let suyas: Vec<(&Fila, bool)> = titulos
        .filter(|(_, t)| palabras.iter().all(|p| t.contains(p.as_str())))
        .map(|(f, t)| {
            let enteras: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).collect();
            (f, palabras.iter().all(|p| enteras.contains(&p.as_str())))
        })
        .collect();
    let alguna = suyas.iter().any(|(_, entera)| *entera);
    let suyas = suyas.into_iter().filter(|(_, entera)| *entera || !alguna);
    suyas.map(|(f, _)| f.clone()).collect()
}

/// «Borra Dune y Metropolis»: cada nombre es de una. Vacío si alguno no es de nadie o puede ser de varias.
fn cada_nombre(filas: &[Fila], palabras: &[String]) -> Vec<Fila> {
    let (mut suyas, mut i): (Vec<Fila>, usize) = (Vec::new(), 0);
    while i < palabras.len() {
        let trozo = (i + 1..=palabras.len()).rev().find_map(|j| {
            let hay = las_llamadas(filas, &palabras[i..j]);
            (!hay.is_empty()).then_some((j, hay))
        });
        let Some((j, hay)) = trozo.filter(|(_, hay)| hay.len() == 1) else {
            return Vec::new();
        };
        for f in hay {
            if !suyas.iter().any(|x| x.id == f.id) {
                suyas.push(f);
            }
        }
        i = j;
    }
    suyas
}

/// De cuáles habla. Vacío si no consta: entonces no es de aquí.
fn de_cual(s: &State, i: usize, de: &De, actos: &[Acto]) -> Vec<Fila> {
    let filas = || crate::candado::filas(s);
    let ahora = las_de_ahora(s, i);
    // De lo que se pide depende qué puede ser cuando no se dice.
    let sirve = |f: &Fila| match actos {
        [Acto::Parar] => descarga::se_puede_pausar(s, f),
        [Acto::Seguir] => descarga::se_puede_seguir(s, f),
        _ => true,
    };
    match de {
        De::Llamada(palabras) => {
            let mut suyas = filas();
            suyas = las_llamadas(&suyas, palabras);
            if suyas.is_empty() {
                return cada_nombre(&filas(), palabras);
            }
            // De dos que se llaman igual, la de la que se venía hablando.
            let hablada: Vec<Fila> = ahora
                .into_iter()
                .filter(|a| suyas.iter().any(|f| f.id == a.id))
                .collect();
            if hablada.is_empty() { suyas } else { hablada }
        }
        De::Todo if ahora.len() > 1 => ahora.into_iter().filter(sirve).collect(),
        De::Todo => filas().into_iter().filter(sirve).collect(),
        De::Una(n) => ahora.into_iter().nth(*n).into_iter().collect(),
        De::Ultima => ahora.into_iter().last().into_iter().collect(),
        De::Eso if !ahora.is_empty() => ahora,
        // Se habla de otra cosa, que no está en Descargas: ninguna de las que hay es esa.
        De::Eso if de_que_se_habla(s, i).is_some() => Vec::new(),
        // No se ha hablado de ninguna: que solo haya una no la convierte en esa.
        De::Eso if actos.iter().any(toca) => Vec::new(),
        De::Eso => {
            let suyas: Vec<Fila> = filas().into_iter().filter(sirve).collect();
            if suyas.len() == 1 { suyas } else { Vec::new() }
        }
    }
}

/// Todo lo que se ha preguntado o pedido de una, en su orden: a dos preguntas, dos respuestas.
fn de_una(s: &mut State, f: &Fila, actos: &[Acto]) -> String {
    let titulo = crate::candado::titulo(s, f);
    let mut partes: Vec<String> = Vec::new();
    // Dónde está una a medias ya dice por dónde va.
    let ya_dice_como_va = actos.contains(&Acto::Donde) && !f.terminada() && f.ruta.is_some();
    for acto in actos {
        partes.push(match acto {
            Acto::ComoVa if ya_dice_como_va => continue,
            Acto::Donde => donde(s, f),
            Acto::Cuanto => match f.tamano.filter(|t| *t > 0) {
                Some(bytes) => tf!("ocupa {}", formato::tamano(bytes)),
                None => t!("aún no se sabe cuánto ocupa").to_owned(),
            },
            Acto::Seguro => seguro(s, f).to_owned(),
            Acto::ComoVa => como_va(s, f),
            Acto::Instalado => {
                let opciones = descarga::opciones(s, f);
                if descarga::ofrece(&opciones, Que::AbrirApp).is_some() {
                    t!("está instalado").to_owned()
                } else {
                    t!("no está instalado").to_owned()
                }
            }
            Acto::Abrir | Acto::Finder => abrir(s, f, *acto),
            Acto::Parar => {
                if descarga::se_puede_pausar(s, f) {
                    runtime::ordenar(s, runtime::Orden::Pausar, &f.id);
                    t!("parada").to_owned()
                } else if f.terminada() {
                    t!("ya está descargada entera, no hay nada que parar").to_owned()
                } else if descarga::situacion(s, f) == Situacion::EnPausa {
                    t!("ya estaba parada").to_owned()
                } else {
                    como_va(s, f)
                }
            }
            Acto::Seguir => {
                if descarga::se_puede_seguir(s, f) {
                    runtime::ordenar(s, runtime::Orden::Seguir, &f.id);
                    t!("sigue descargándose").to_owned()
                } else {
                    como_va(s, f)
                }
            }
            // Van aparte: preguntan o se deshacen.
            Acto::Borrar | Acto::Vaciar | Acto::Instalar => continue,
        });
    }
    tf!(
        "«{titulo}»: {}.",
        formato::enumerar(&partes.iter().map(String::as_str).collect::<Vec<_>>())
    )
}

fn donde(s: &State, f: &Fila) -> String {
    let ruta = f.ruta.as_deref().map(std::path::Path::new);
    match descarga::situacion(s, f) {
        Situacion::ConMalware => t!("está apartada en la cuarentena").to_owned(),
        Situacion::SinArchivo(_) => t!("su archivo ya no está donde se guardó").to_owned(),
        _ => match ruta {
            // La carpeta, que es lo que se busca: el nombre ya se ha dicho.
            Some(r) if !f.terminada() => {
                tf!(
                    "se está guardando en {}, {}",
                    formato::en_que_carpeta(r.parent().unwrap_or(r)),
                    como_va(s, f)
                )
            }
            Some(r) => tf!(
                "está en {}",
                formato::en_que_carpeta(r.parent().unwrap_or(r))
            ),
            None => t!("aún no tiene sitio: está empezando").to_owned(),
        },
    }
}

fn seguro(s: &State, f: &Fila) -> &'static str {
    if descarga::situacion(s, f) == Situacion::ConMalware {
        return t!("el análisis ha encontrado algo malo, no la abras");
    }
    match s.verificaciones.get(&f.id) {
        Some(v @ Verificacion::Hecha(_)) if descarga::es_limpia(v) => {
            t!("el análisis no ha encontrado nada malo")
        }
        Some(Verificacion::Hecha(_)) => t!("el análisis pide que la mires con cuidado"),
        Some(Verificacion::Analizando) => t!("se está analizando ahora"),
        Some(Verificacion::Fallo(_)) => t!("no se ha podido analizar"),
        None if f.terminada() => t!("aún no se ha analizado"),
        None => t!("se analiza en cuanto termine de descargarse"),
    }
}

fn como_va(s: &State, f: &Fila) -> String {
    match descarga::situacion(s, f) {
        Situacion::Terminada => t!("ya está descargada entera").to_owned(),
        Situacion::Bajando => {
            let va = tf!("va por el {:.0} %", f.progreso);
            match f.restante.filter(|r| *r > 0) {
                Some(r) => format!("{va}, {}", descarga::lo_que_queda(r)),
                None => va,
            }
        }
        Situacion::EnPausa => tf!("está parada al {:.0} %", f.progreso),
        Situacion::EnCola(_) => t!("espera su turno").to_owned(),
        _ => descarga::en_pocas_palabras(s, f)
            .first()
            .map_or_else(String::new, |p| formato::minuscula(p)),
    }
}

/// Cómo van varias: una cuenta, y no lo mismo repetido por cada una.
fn como_van(s: &State, suyas: &[Fila]) -> String {
    let (mut hechas, mut bajando, mut esperan, mut fallan) = (0, 0, 0, 0);
    let mut queda: Option<u64> = None;
    for f in suyas {
        match descarga::situacion(s, f) {
            Situacion::Terminada => hechas += 1,
            Situacion::Bajando => {
                bajando += 1;
                queda = queda.max(f.restante.filter(|r| *r > 0));
            }
            Situacion::EnPausa | Situacion::EnCola(_) => esperan += 1,
            _ => fallan += 1,
        }
    }
    if fallan == suyas.len() {
        return t!(
            "No se está descargando ninguna: no han podido empezar. El motivo está en Descargas."
        )
        .to_owned();
    }
    let mut partes: Vec<String> = Vec::new();
    if bajando > 0 {
        partes.push(match queda {
            Some(r) => tf!(
                "{bajando} descargándose ({} para la que más tarda)",
                descarga::lo_que_queda(r)
            ),
            None => tf!("{bajando} descargándose"),
        });
    }
    if hechas > 0 {
        partes.push(tf!("{hechas} descargadas"));
    }
    if esperan > 0 {
        partes.push(tf!("{esperan} en espera"));
    }
    if fallan > 0 {
        partes.push(tf!(
            "{fallan} que no han podido, y el motivo está en Descargas"
        ));
    }
    let partes: Vec<&str> = partes.iter().map(String::as_str).collect();
    tf!("De las {}: {}.", suyas.len(), formato::enumerar(&partes))
}

/// Abre o enseña lo que hay. Lo que el análisis no da por bueno no se abre: lo pregunta su cuadro, como siempre.
fn abrir(s: &mut State, f: &Fila, acto: Acto) -> String {
    let opciones = descarga::opciones(s, f);
    let que = match acto {
        Acto::Finder => Some(Que::Finder),
        _ => descarga::como_se_usa(s, f, &opciones),
    };
    let puede = que.filter(|q| {
        descarga::ofrece(&opciones, *q).is_some_and(|o| o.no.is_none())
            && descarga::acceso(s, f) != Acceso::No
    });
    match puede {
        Some(q) => {
            crate::agente::al_abrir_luego(s, f.id.clone(), q);
            if acto == Acto::Finder {
                t!("te la enseño en el Finder").to_owned()
            } else {
                t!("la abro").to_owned()
            }
        }
        None if f.estado != EstadoDescarga::Completada && !f.terminada() => {
            tf!("todavía no se puede abrir, {}", como_va(s, f))
        }
        None => tf!("no se puede abrir, {}", seguro(s, f)),
    }
}

/// De esas, las que estaban a medias, tal como se pidieron: con eso se vuelven a poner.
fn las_que_iban(s: &State, ids: &[String]) -> AMedias {
    let mut suyas = AMedias::default();
    for id in ids {
        let Some(f) = s.fila_por_id(id).filter(|f| !f.terminada()) else {
            continue;
        };
        let vistos = s.mensajes.iter().rev().flat_map(|m| {
            let copias = m.entera.iter().flat_map(|o| &o.copias);
            m.resultados.iter().chain(copias)
        });
        let suyo = vistos
            .chain(&s.resultados)
            .find(|r| s.descarga_de(r).is_some_and(|x| x.id == f.id));
        if let Some(r) = suyo {
            suyas.resultados.push(r.clone());
            continue;
        }
        // Se añadió con su enlace, que es con lo que se la conoce.
        let clave = s
            .bajados
            .iter()
            .find(|(_, suya)| *suya == id)
            .map(|(c, _)| c.clone());
        suyas
            .enlaces
            .extend(clave.filter(|c| crate::enlace::Enlace::leer(c).is_some()));
    }
    suyas
}

/// Las que se han pedido y aún no están en la lista, si son de lo que se nombra o de lo mismo que las que sí están.
fn las_que_se_preparan(s: &State, de: &De, suyas: &[Fila]) -> Vec<String> {
    let palabras: Vec<String> = match de {
        De::Llamada(palabras) => palabras.iter().map(|p| formato::llano(p)).collect(),
        // «Quítalas», de un grupo que se pidió junto: con las que aún faltan por entrar.
        De::Eso | De::Todo => {
            let de_esas = |m: &&Mensaje| match &m.para_bajar {
                Some(ParaBajar::Bajadas(claves)) => claves.iter().any(|c| {
                    let suyo = s.bajados.get(c);
                    suyo.is_some_and(|id| suyas.iter().any(|f| f.id == *id))
                }),
                _ => false,
            };
            let Some(ParaBajar::Bajadas(claves)) = s
                .mensajes
                .iter()
                .rev()
                .find(de_esas)
                .and_then(|m| m.para_bajar.clone())
            else {
                return Vec::new();
            };
            let sin_entrar = claves.into_iter().filter(|c| s.altas.contains_key(c));
            return sin_entrar.collect();
        }
        _ => return Vec::new(),
    };
    let lleva = |clave: &&String| {
        let titulo = formato::llano(&como_se_llama_la_que_se_prepara(s, clave));
        let suyo = s.altas.get(*clave).map(|a| formato::llano(&a.titulo));
        let todas = |t: &str| palabras.iter().all(|p| t.contains(p.as_str()));
        todas(&titulo) || suyo.is_some_and(|t| todas(&t))
    };
    s.altas.keys().filter(lleva).cloned().collect()
}

/// El resultado del que salió una que se prepara.
fn de_donde_salio(s: &State, clave: &str) -> Option<Resultado> {
    let vistos = s.mensajes.iter().rev().flat_map(|m| {
        let copias = m.entera.iter().flat_map(|o| &o.copias);
        m.resultados.iter().chain(copias)
    });
    let mut vistos = vistos.chain(&s.resultados);
    vistos.find(|r| r.clave() == clave).cloned()
}

pub(crate) fn como_se_llama_la_que_se_prepara(s: &State, clave: &str) -> String {
    let suya = de_donde_salio(s, clave).map(|r| crate::obra::de_tarjeta(s, &r));
    suya.or_else(|| Some(s.altas.get(clave)?.titulo.clone()))
        .unwrap_or_default()
}

/// Deja de buscar a quien las comparte. Da con qué se vuelven a pedir.
fn dejar_de_preparar(s: &mut State, claves: &[String]) -> Vec<Resultado> {
    let suyas = claves.iter().filter_map(|c| de_donde_salio(s, c)).collect();
    for c in claves {
        runtime::cancelar_alta(s, c);
    }
    suyas
}

/// Lo que hay en Descargas, con su nombre y cómo va: primero lo que falta por llegar.
pub(crate) fn ensenar_lo_que_hay(s: &mut State, filas: Vec<Fila>) {
    let (hechas, quedan): (Vec<Fila>, Vec<Fila>) = filas.into_iter().partition(Fila::terminada);
    let bajando = !quedan.is_empty();
    let suyas = if bajando { quedan } else { hechas };
    let mut dicho: Vec<String> = Vec::new();
    for f in suyas.iter().take(CABEN) {
        dicho.push(de_una(s, f, &[Acto::ComoVa]));
    }
    if suyas.len() > CABEN {
        dicho.push(tf!("Y {} más.", suyas.len() - CABEN));
    }
    let ids = suyas.into_iter().map(|f| f.id).collect();
    contestar(s, dicho.join(" "), Some(ParaBajar::Suyas(ids)));
}

/// Cuándo se pregunta antes de borrar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pregunta {
    Nunca,
    SiSonVarias,
    Siempre,
}

/// Las que se nombran una a una; de más, cuántas quedan.
const SE_NOMBRAN: usize = 4;

/// Lo que dice el nombre de un archivo y no dicen los de las otras: de qué viene, quién lo ha hecho, en qué idioma. Las primeras.
fn lo_que_cambia(suyo: &str, otras: &[&str]) -> String {
    const CUANTAS: usize = 3;
    let palabras = |nombre: &str| -> Vec<String> {
        let sueltas = nombre.split(|c: char| !(c.is_alphanumeric() || c == '-'));
        let sueltas = sueltas.map(|p| p.trim_matches('-'));
        // Una letra o un número sueltos no distinguen nada.
        let sueltas = sueltas.filter(|p| p.chars().count() > 1);
        sueltas.map(str::to_owned).collect()
    };
    let de_las_otras: Vec<String> = otras
        .iter()
        .flat_map(|o| palabras(o))
        .map(|p| formato::llano(&p))
        .collect();
    let mut suyas = palabras(suyo);
    suyas.retain(|p| !de_las_otras.contains(&formato::llano(p)));
    suyas.truncate(CUANTAS);
    suyas.join(" ")
}

/// Cómo se dice cada una. Dos copias de la misma obra se llaman igual: se dice lo que ocupará cada una o, si es lo mismo, en
/// qué se diferencian sus archivos.
fn sin_confundirlas(s: &State, suyas: &[Fila]) -> Vec<String> {
    let titulos: Vec<String> = suyas.iter().map(|f| crate::candado::titulo(s, f)).collect();
    let mide = |f: &Fila| f.tamano.map(formato::tamano);
    let como = |(i, f): (usize, &Fila)| {
        let nombre = &titulos[i];
        let iguales: Vec<&Fila> = suyas
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i && titulos[*j] == *nombre)
            .map(|(_, otra)| otra)
            .collect();
        // De lo que no se deja ver no se dice nada más.
        if iguales.is_empty() || !crate::candado::deja_ver_la_fila(s, f) {
            return tf!("«{nombre}»");
        }
        match mide(f) {
            Some(suyo)
                if iguales
                    .iter()
                    .all(|otra| mide(otra).as_ref() != Some(&suyo)) =>
            {
                tf!("«{nombre}» de {suyo}")
            }
            _ => {
                // Mejor «1080p · Castellano» que un trozo de su archivo.
                let de_las_otras: Vec<String> =
                    iguales.iter().flat_map(|otra| otra.como_viene()).collect();
                let mut como = f.como_viene();
                como.retain(|c| !de_las_otras.contains(c));
                let suyo = if como.is_empty() {
                    let otras: Vec<&str> =
                        iguales.iter().map(|otra| otra.nombre.as_str()).collect();
                    lo_que_cambia(&f.nombre, &otras)
                } else {
                    como.join(" · ")
                };
                match suyo.as_str() {
                    "" => tf!("«{nombre}»"),
                    suyo => tf!("«{nombre}» ({suyo})"),
                }
            }
        }
    };
    suyas.iter().enumerate().map(como).collect()
}

/// ¿Se borra sin pasar por la Papelera? «Deshacer» no la trae.
fn no_vuelve(s: &State, f: &Fila) -> bool {
    !s.propias.contains(&f.id) && crate::entregar::borra_al_quitar(f)
}

/// Unas cuantas, por su nombre; de más, cuántas quedan.
fn unas_cuantas(nombres: &[&str]) -> String {
    let mas = nombres.len().saturating_sub(SE_NOMBRAN);
    if mas == 0 {
        formato::enumerar(nombres)
    } else {
        tf!("{} y {mas} más", nombres[..SE_NOMBRAN].join(", "))
    }
}

/// Lo que se pregunta antes de borrarlas. De lo que no puede volver, sabiéndolo.
fn lo_que_se_pregunta(s: &State, suyas: &[Fila], nombres: &[String]) -> String {
    let mut cuales = nombres
        .iter()
        .take(SE_NOMBRAN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if nombres.len() > SE_NOMBRAN {
        cuales = tf!("{cuales} y {} más", nombres.len() - SE_NOMBRAN);
    }
    let cuantas = nombres.len();
    let perdidas: Vec<&String> = suyas
        .iter()
        .zip(nombres)
        .filter(|(f, _)| no_vuelve(s, f))
        .map(|(_, n)| n)
        .collect();
    if perdidas.len() == cuantas {
        return match cuantas {
            1 => tf!(
                "{cuales} está a medias en eD2k: al quitarla se borra lo descargado y no se puede recuperar. ¿La quito?"
            ),
            _ => tf!(
                "{cuales} están a medias en eD2k: al quitarlas se borra lo descargado y no se puede recuperar. ¿Las quito?"
            ),
        };
    }
    if cuantas == 1 {
        return tf!("¿Mando {cuales} a la Papelera?");
    }
    let ocupan: u64 = suyas.iter().filter_map(Fila::ocupa).sum();
    let pregunta = tf!(
        "Son {} y ocupan {}: {cuales}. ¿Las mando a la Papelera?",
        cuantas,
        formato::tamano(ocupan)
    );
    let aviso = match perdidas.as_slice() {
        [] => return pregunta,
        [una] => tf!("{una} está a medias en eD2k: se borra y no se puede recuperar."),
        varias => tf!(
            "{} están a medias en eD2k: se borran y no se pueden recuperar.",
            formato::cantidad(varias.len() as u64)
        ),
    };
    format!("{aviso} {pregunta}")
}

/// Lo que se nombra va a la Papelera y se puede deshacer, sea una o sean tres. Un grupo sin nombrar se pregunta una vez, con
/// cuántas son, cuáles y cuánto ocupan. Y lo que no puede volver, siempre.
fn borrar(s: &mut State, suyas: &[Fila], preparan: Vec<String>, pregunta: Pregunta) -> bool {
    let cuantas = suyas.len() + preparan.len();
    let se_pierde = suyas.iter().any(|f| no_vuelve(s, f));
    if !se_pierde
        && pregunta != Pregunta::Siempre
        && (cuantas == 1 || pregunta != Pregunta::SiSonVarias)
    {
        borrar_ya(s, suyas, &preparan);
        return true;
    }
    let nombres = los_nombres_de(s, suyas, &preparan);
    let texto = lo_que_se_pregunta(s, suyas, &nombres);
    let ids = suyas.iter().map(|f| f.id.clone());
    let ids: Vec<String> = ids.chain(preparan.iter().cloned()).collect();
    // Mientras contesta no siguen bajando.
    let bajan: Vec<Fila> = suyas
        .iter()
        .filter(|f| s.un_camino && descarga::se_puede_pausar(s, f))
        .cloned()
        .collect();
    if s.un_camino {
        crate::agente::parar_al_llegar(s, &preparan, true);
    }
    if bajan.is_empty() {
        contestar(s, texto, Some(ParaBajar::PideBorrar(ids)));
        return true;
    }
    let (paro, camino) = orden::mandar(s, Acto::Parar, bajan);
    contestar(
        s,
        format!("{texto} {paro}"),
        Some(ParaBajar::PideBorrar(ids)),
    );
    s.en_camino.push(camino);
    true
}

/// Cómo se llama cada una: las que ya están en la lista y, detrás, las que se están preparando.
fn los_nombres_de(s: &State, suyas: &[Fila], preparan: &[String]) -> Vec<String> {
    let mut nombres = sin_confundirlas(s, suyas);
    let estas = preparan
        .iter()
        .map(|c| tf!("«{}»", como_se_llama_la_que_se_prepara(s, c)));
    nombres.extend(estas);
    nombres
}

/// Las quita ya, y dice de cada una lo que pasa: la que está entera va a la Papelera; lo que no ha llegado no está en ningún sitio,
/// se quita y se puede volver a poner.
fn borrar_ya(s: &mut State, suyas: &[Fila], preparan: &[String]) {
    let ids: Vec<String> = suyas.iter().map(|f| f.id.clone()).collect();
    let nombres = los_nombres_de(s, suyas, preparan);
    let mut a_medias = las_que_iban(s, &ids);
    a_medias.resultados.extend(dejar_de_preparar(s, preparan));
    let papelera = suyas.iter().any(Fila::terminada);
    let es_entera = |i: usize| suyas.get(i).is_some_and(Fila::terminada);
    let las = |enteras: bool| -> Vec<&str> {
        let cuales = nombres.iter().enumerate();
        let cuales = cuales.filter(|(i, _)| es_entera(*i) == enteras);
        cuales.map(|(_, n)| n.as_str()).collect()
    };
    let (enteras, sin_llegar) = (las(true), las(false));
    let (mut hecho, mut mientras) = (Vec::new(), Vec::new());
    if !enteras.is_empty() {
        let nombres = unas_cuantas(&enteras);
        mientras.push(tf!("Mando {nombres} a la Papelera."));
        hecho.push(match enteras.len() {
            1 => tf!("{nombres} está en la Papelera."),
            _ => tf!("{nombres} están en la Papelera."),
        });
    }
    if !sin_llegar.is_empty() {
        let nombres = unas_cuantas(&sin_llegar);
        mientras.push(tf!("Quito {nombres} y lo que llevaba descargado."));
        hecho.push(tf!("He quitado {nombres} y lo que llevaba descargado."));
    }
    let hecho = hecho.join(" ");
    // «Deshacer» es de lo último: el de antes traería esto.
    for m in 0..s.mensajes.len() {
        if matches!(s.mensajes[m].para_bajar, Some(ParaBajar::Borradas(..))) {
            s.mensajes[m].para_bajar = None;
        }
    }
    // Lo que no se terminó y no se sabe de dónde vino no se puede volver a poner.
    let vuelve = papelera || !a_medias.is_empty();
    hallado::dejar_como_esta(s, &ids);
    // «Está en la Papelera» se dice cuando ya no está en Descargas.
    let se_espera = s.un_camino && !suyas.is_empty();
    let texto = if se_espera {
        mientras.join(" ")
    } else {
        hecho.clone()
    };
    let camino = orden::de_borrar(s, suyas, &texto, hecho);
    runtime::quitar_varias(s, ids, true);
    contestar(
        s,
        texto,
        vuelve.then_some(ParaBajar::Borradas(a_medias, papelera)),
    );
    if se_espera {
        s.en_camino.push(camino);
    }
}

fn los_de_la_papelera(s: &State) -> Vec<i64> {
    s.biblioteca.papelera.iter().map(|p| p.apunte).collect()
}

/// De la Papelera vaciada no se vuelve: se pregunta una vez.
fn vaciar(s: &mut State) -> bool {
    let apuntes = los_de_la_papelera(s);
    if apuntes.is_empty() {
        contestar(
            s,
            t!("La Papelera de Undaload está vacía.").to_owned(),
            None,
        );
        return true;
    }
    let bytes = s.biblioteca.recupera_la_papelera(&apuntes);
    let texto = tf!(
        "En la Papelera de Undaload hay {} y ocupan {}. ¿Lo borro para siempre? No se puede deshacer.",
        apuntes.len(),
        formato::tamano(bytes)
    );
    contestar(s, texto, Some(ParaBajar::PideVaciar(apuntes)));
    true
}

#[cfg(test)]
mod pruebas;
