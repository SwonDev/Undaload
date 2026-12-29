//! Buscar en la web dónde hay algo. De un sitio conocido, de lo que sale en el buscador de la persona o de lo que se le
//! ocurra al modelo solo sale a qué webs preguntar: a cada una se le hace una búsqueda con lo pedido, y no se enseña ninguna
//! que no lo haya dado.
//!
//! Se prueban aparte: sin sesión ni cuentas, sin llegar a la red de casa y sin guardar nada hasta que la persona dice que sí.
//! Lo que contestan no le llega al modelo.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::time::Instant;
use undaload_brain::agente::orden::{PROPUESTAS, QueBusca};
use undaload_navega::direccion;
use undaload_sources::propio::libres::{self, Libre};
use undaload_sources::propio::{NoVale, mismo_sitio, webs_que_salen};
use undaload_sources::{rank, veto};

use crate::consultor::{self, InfraRed};
use crate::errores::Sujeto;
use crate::fuente_nueva::{Paso, Propuesta};
use crate::runtime::Evento;
use crate::state::{Mensaje, Pantalla, Rol, State, Tono};
use crate::webs::{self, Hallada, Hallazgo};

use super::fuentes::RespondeFuentes;

/// Webs distintas a las que se pregunta en un encargo.
const SE_PRUEBAN: usize = 8;
/// De las que ya se conocen: que quede sitio para las que salgan.
const CONOCIDAS: usize = 3;
/// De las que se le ocurren al modelo.
const SUYAS: usize = 3;
/// A la vez.
const JUNTAS: usize = 3;
/// Lo que se da a una, y a todo.
const PLAZO_DE_UNA: Duration = Duration::from_secs(35);
const PLAZO: Duration = Duration::from_secs(60);

/// Una web a la que preguntar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidata {
    direccion: String,
    /// Otra página suya, por si con su portada no basta.
    pagina: Option<String>,
    /// Si no se sabe, el que se dé ella.
    nombre: Option<String>,
    que_tiene: String,
    /// Con qué se le pregunta, por orden. Si da algo con una de las `justas` primeras, es lo que se pedía; con las demás, solo
    /// es de lo mismo.
    palabras: Vec<String>,
    justas: usize,
}

/// Por qué una no se enseña.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum No {
    SinNada,
    PideCuenta,
    /// No quiere programas, quiere ver a una persona o no se ha sabido buscar en ella.
    Cerrada,
    Muda,
}

/// Lo que se ha encontrado, con cuentas para decirlo.
#[derive(Debug, Default)]
pub struct Halladas {
    /// Lo que se pedía, con las palabras de la persona.
    pub que: String,
    /// El mensaje en el que se va contando.
    pub mensaje: u64,
    pub suyas: Vec<Propuesta>,
    /// De los sitios conocidos, los que no van y los que sí.
    pub caidas: Vec<String>,
    pub vivas: Vec<String>,
    /// Dan justo lo pedido, y no algo de lo mismo.
    pub justas: bool,
    pub probadas: usize,
    pub sin_nada: usize,
    /// Las que solo se pueden probar con una cuenta.
    pub cuentas: Vec<Propuesta>,
    pub no_se_dejan: usize,
    pub mudas: usize,
    /// Lo tienen, y son para adultos: ahora eso no se enseña.
    pub tapadas: usize,
    /// El buscador ha pedido comprobar que se es una persona.
    pub persona: bool,
    /// Su página con lo mismo, para que busque ella.
    pub buscador: Option<Propuesta>,
}

impl Halladas {
    fn contar(&mut self, no: No) {
        match no {
            No::SinNada => self.sin_nada += 1,
            // Va aparte, con su tarjeta.
            No::PideCuenta => {}
            No::Cerrada => self.no_se_dejan += 1,
            No::Muda => self.mudas += 1,
        }
    }
}

/// El buscador que la persona tiene en su navegador.
pub(crate) fn su_buscador(s: &State) -> direccion::Buscador {
    #[derive(serde::Deserialize)]
    struct Suyo {
        #[serde(default)]
        buscador: direccion::Buscador,
    }
    s.entorno
        .junto_a_ajustes("navegador")
        .and_then(|c| std::fs::read(crate::navegador::libro::archivo(&c)).ok())
        .and_then(|b| serde_json::from_slice::<Suyo>(&b).ok())
        .map(|s| s.buscador)
        .unwrap_or_default()
}

/// Con qué se pregunta a una web de la que solo se sabe que ha salido buscando: lo pedido, en inglés y sin decir de qué clase
/// de cosa es, que en una web de partituras no hace falta decir «partituras».
fn palabras_para(que: &QueBusca) -> Vec<String> {
    let mut todas: Vec<String> = Vec::new();
    let mut poner = |p: Vec<String>| {
        let p = p.join(" ");
        if !p.is_empty() && !todas.contains(&p) {
            todas.push(p);
        }
    };
    let suyas = rank::palabras_clave(&que.texto);
    let ingles = que.en_ingles.as_deref().map(rank::palabras_clave);
    poner(suyas.clone());
    if let Some(i) = &ingles {
        poner(i.clone());
    }
    if suyas.len() > 1 {
        poner(suyas[1..].to_vec());
    }
    todas
}

impl Candidata {
    fn conocida(l: Libre) -> Self {
        let justas = 1;
        let mut palabras = vec![l.frase];
        if !palabras.contains(&l.tema) {
            palabras.push(l.tema);
        }
        Self {
            direccion: l.direccion.to_owned(),
            pagina: None,
            nombre: Some(l.nombre.to_owned()),
            que_tiene: l.que_tiene.to_owned(),
            palabras,
            justas,
        }
    }

    fn de_fuera(direccion: String, pagina: Option<String>, titulo: &str, que: &QueBusca) -> Self {
        let palabras = palabras_para(que);
        // La clave que traiga una dirección de fuera es de otro: ni se manda ni se guarda.
        let sin_clave = |u: String| webs::separar(&u).0;
        let (direccion, pagina) = (sin_clave(direccion), pagina.map(sin_clave));
        Self {
            pagina: pagina.filter(|p| *p != direccion),
            direccion,
            nombre: None,
            que_tiene: titulo.to_owned(),
            justas: palabras.len(),
            palabras,
        }
    }

    /// Una que ha salido en el buscador.
    pub(crate) fn que_sale(w: undaload_sources::propio::EnLaWeb, que: &QueBusca) -> Self {
        Self::de_fuera(w.direccion, Some(w.pagina), &w.titulo, que)
    }

    pub(crate) fn es_la_misma(&self, otra: &Self) -> bool {
        mismo_sitio(&self.servidor(), &otra.servidor())
    }

    /// Ya la tiene la persona, o es de las que no se admiten.
    pub(crate) fn no_sirve(&self, ya: &[String]) -> bool {
        let suyo = self.servidor();
        let es_esa = |u: &String| {
            let otro = reqwest::Url::parse(u).ok();
            otro.and_then(|u| u.host_str().map(|h| mismo_sitio(h, &suyo)))
                .unwrap_or_default()
        };
        ya.iter().any(es_esa) || veto::fuente_vetada(&self.que_tiene, &self.direccion)
    }

    /// Es de los sitios que ya se conocen, y no ha salido buscando.
    pub(crate) fn se_conoce(&self) -> Option<&str> {
        self.nombre.as_ref().map(|_| &*self.direccion)
    }

    fn servidor(&self) -> String {
        let u = reqwest::Url::parse(&self.direccion).ok();
        u.and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

/// Las webs que ya tiene la persona, por su dirección.
pub(crate) fn las_que_tiene(s: &State) -> Vec<String> {
    let suya = |b: &undaload_sources::propio::Buscador| {
        b.dicha.clone().unwrap_or_else(|| b.plantilla.clone())
    };
    s.preferencias.webs.iter().map(suya).collect()
}

/// Lo que se deja descansar un sitio conocido que no iba. Después se vuelve a probar.
const DESCANSA: i64 = 30 * 24 * 60 * 60 * 1_000;

/// Los que no iban la última vez.
pub(crate) fn caidas(s: &State) -> BTreeSet<String> {
    let desde = consultor::ahora() - DESCANSA;
    let suyas = s.preferencias.libres_caidas.iter();
    suyas
        .filter(|(_, cuando)| **cuando > desde)
        .map(|(d, _)| d.clone())
        .collect()
}

/// Apunta cuáles de los conocidos no han ido, y olvida los que ya van.
pub(crate) fn apuntar_caidas(s: &mut State, no: &[String], si: &[String]) {
    let nuevas = no
        .iter()
        .any(|d| !s.preferencias.libres_caidas.contains_key(d));
    let vuelven = si
        .iter()
        .any(|d| s.preferencias.libres_caidas.contains_key(d));
    if !nuevas && !vuelven {
        return;
    }
    let ahora = consultor::ahora();
    crate::runtime::preferir(s, |p| {
        p.libres_caidas.retain(|d, _| !si.contains(d));
        p.libres_caidas
            .extend(no.iter().map(|d| (d.clone(), ahora)));
    });
}

/// Los sitios libres que ya se conocen de ese tema, menos los que no iban.
pub(crate) fn conocidas(que: &QueBusca, caidas: &BTreeSet<String>) -> Vec<Candidata> {
    libres::candidatos(&que.texto)
        .into_iter()
        .filter(|l| !caidas.contains(l.direccion))
        .map(Candidata::conocida)
        .collect()
}

/// Lo que se le ha ocurrido al modelo: solo webs cifradas de Internet, por su portada.
fn de_lo_que_sabe(que: &QueBusca) -> Vec<Candidata> {
    que.donde
        .iter()
        .filter_map(|d| {
            let d = d.trim();
            let entera = if d.contains("://") {
                d.to_owned()
            } else {
                format!("https://{d}")
            };
            let u = reqwest::Url::parse(&entera).ok()?;
            let h = u.host_str()?;
            let vale = u.scheme() == "https"
                && u.port().is_none()
                && u.username().is_empty()
                && h.contains('.')
                && h.parse::<std::net::IpAddr>().is_err()
                && !h.starts_with('[');
            vale.then(|| Candidata::de_fuera(format!("https://{h}/"), None, "", que))
        })
        .take(SUYAS)
        .collect()
}

/// Lo pide la persona con un botón, sin pasar por el modelo: así va también con el asistente apagado o sin instalar.
pub fn pedir(s: &mut State, texto: &str) {
    let texto = texto.trim();
    if texto.is_empty() {
        return;
    }
    if rank::consulta_vetada(texto, None) {
        return s.avisar(Tono::Mal(Sujeto::LaApp), veto::NO);
    }
    s.ir_a(Pantalla::Asistente);
    s.conversaciones.a_la_vista = false;
    let dicho = super::hacer::dentro(texto);
    s.mensajes.push(Mensaje::nuevo(
        Rol::Usuario,
        tf!("Busca una web que tenga «{dicho}»"),
    ));
    let que = QueBusca {
        texto: texto.to_owned(),
        ..QueBusca::default()
    };
    empezar(s, que, true, None);
}

/// Con lo que se acaba de buscar.
pub fn pedir_lo_buscado(s: &mut State) {
    if let Some(texto) = s.busqueda.as_ref().map(|b| b.texto.clone()) {
        pedir(s, &texto);
    }
}

/// Que la persona diga qué quiere encontrar: se deja escrito el principio.
pub fn preguntar_que(s: &mut State) {
    s.ir_a(Pantalla::Asistente);
    s.conversaciones.a_la_vista = false;
    s.borrador = rune::TextEdit::new(format!("{} ", t!("Busca una web con")));
}

/// Empieza a buscar. `marcada` es que en esta conversación ya se ha leído algo de otros: entonces lo que proponga el modelo
/// puede venir de ahí, y no se mira.
pub(super) fn empezar(
    s: &mut State,
    mut que: QueBusca,
    marcada: bool,
    di: Option<RespondeFuentes>,
) {
    if marcada {
        // Lo que se manda fuera es lo que ha dicho la persona, y nada que se haya podido leer por ahí.
        que.en_ingles = None;
    }
    let texto = super::hacer::dentro(&que.texto);
    let mensaje = crate::fuente_nueva::buscando(s, tf!("Busco webs que tengan «{texto}»."));
    webs::preparar_ojos(s);
    let ya = las_que_tiene(s);
    let caidas = caidas(s);
    let suyo = su_buscador(s);
    let buscador = suyo.buscar(&que.texto);
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let van = {
            let buzon = buzon.clone();
            move |hay, van| buzon.enviar(Evento::FuentesVan(mensaje, hay, van))
        };
        let halladas = buscar(&que, marcada, (&ya, &caidas), &buscador, infra, van).await;
        let halladas = Halladas {
            que: que.texto,
            mensaje,
            buscador: Some(para_buscar_ella(suyo, buscador)),
            ..halladas
        };
        buzon.enviar(Evento::FuentesHalladas(Box::new(halladas), di));
    });
}

/// Lo mismo en su buscador, para que mire ella.
fn para_buscar_ella(cual: direccion::Buscador, url: String) -> Propuesta {
    Propuesta {
        id: format!("web-{}-b", consultor::ahora()),
        nombre: cual.nombre().to_owned(),
        sitio: String::new(),
        que_tiene: String::new(),
        prueba: (url.clone(), String::new()),
        paso: Paso::EnSuWeb {
            donde: url,
            motivo: t!("Busca lo mismo en toda la web").to_owned(),
        },
        puesta: false,
        directa: false,
    }
}

/// La que pide entrar: con su cuenta se puede probar otra vez.
fn con_cuenta(n: usize, c: &Candidata) -> Propuesta {
    let sitio = c.servidor();
    let sitio = sitio.trim_start_matches("www.").to_owned();
    Propuesta {
        id: format!("web-{}-c{n}", consultor::ahora()),
        nombre: c.nombre.clone().unwrap_or_else(|| sitio.clone()),
        sitio,
        que_tiene: c.que_tiene.clone(),
        prueba: (
            c.direccion.clone(),
            c.palabras.first().cloned().unwrap_or_default(),
        ),
        paso: Paso::Entrar(c.direccion.clone()),
        puesta: false,
        directa: false,
    }
}

/// Junta a quién preguntar y pregunta.
async fn buscar(
    que: &QueBusca,
    marcada: bool,
    (ya, caidas): (&[String], &BTreeSet<String>),
    buscador: &str,
    infra: Arc<InfraRed>,
    van: impl Fn(usize, usize),
) -> Halladas {
    let hasta = Instant::now() + PLAZO;
    let mut h = Halladas::default();
    let mut todas: Vec<Candidata> = Vec::new();
    let mut poner = |c: Candidata| {
        let repetida = todas.iter().any(|t| t.es_la_misma(&c));
        if todas.len() < SE_PRUEBAN && !repetida && !c.no_sirve(ya) {
            todas.push(c);
        }
    };
    conocidas(que, caidas)
        .into_iter()
        .take(CONOCIDAS)
        .for_each(&mut poner);
    if !marcada {
        de_lo_que_sabe(que).into_iter().for_each(&mut poner);
    }
    match en_el_buscador(buscador, &infra).await {
        Ok(salen) => salen
            .into_iter()
            .map(|w| Candidata::que_sale(w, que))
            .for_each(&mut poner),
        Err(NoVale::PidePersona) => h.persona = true,
        Err(_) => {}
    }
    let hay = todas.len();
    van(hay, 0);
    let turno = Arc::new(Semaphore::new(JUNTAS));
    let mut tareas = tokio::task::JoinSet::new();
    for (n, c) in todas.iter().cloned().enumerate() {
        let (infra, turno) = (infra.clone(), turno.clone());
        tareas.spawn(async move {
            let _suyo = turno.acquire().await;
            let fin = tokio::time::timeout(PLAZO_DE_UNA, probar(n, &c, &infra)).await;
            (n, fin.unwrap_or(Err(No::Muda)))
        });
    }
    let mut valen: Vec<(bool, usize, Propuesta)> = Vec::new();
    while let Ok(Some(fin)) = tokio::time::timeout_at(hasta, tareas.join_next()).await {
        let Ok((n, fin)) = fin else { continue };
        h.probadas += 1;
        van(hay, h.probadas);
        if let Some(c) = todas.get(n).filter(|c| c.nombre.is_some()) {
            let va = !matches!(fin, Err(No::Muda | No::Cerrada));
            let donde = if va { &mut h.vivas } else { &mut h.caidas };
            donde.push(c.direccion.clone());
        }
        match fin {
            Ok((justa, p)) => valen.push((justa, n, p)),
            Err(No::PideCuenta) => h.cuentas.extend(todas.get(n).map(|c| con_cuenta(n, c))),
            Err(no) => h.contar(no),
        }
        if valen.iter().filter(|(justa, ..)| *justa).count() >= PROPUESTAS {
            break;
        }
    }
    h.justas = valen.iter().any(|(justa, ..)| *justa);
    if h.justas {
        valen.retain(|(justa, ..)| *justa);
    }
    valen.sort_by_key(|(_, n, _)| *n);
    h.suyas = valen
        .into_iter()
        .map(|(.., p)| p)
        .take(PROPUESTAS)
        .collect();
    h
}

/// Las webs que salen buscándolo donde busca la persona. Una consulta, leída sin sus cookies.
pub(crate) async fn en_el_buscador(
    url: &str,
    infra: &InfraRed,
) -> Result<Vec<undaload_sources::propio::EnLaWeb>, NoVale> {
    let ojos = infra.vivas().ojos().ok_or(NoVale::ConGuion)?;
    let (llega, _) = webs::ver_pintada(&ojos, url).await?;
    webs_que_salen(&llega, SE_PRUEBAN * 2)
}

/// ¿Lo que enseña habla de eso? Un buscador que no encuentra nada a veces enseña lo que le parece.
fn habla_de(h: &Hallazgo, palabras: &str) -> bool {
    let claves = rank::palabras_clave(palabras);
    h.muestra.iter().any(|(titulo, _)| {
        let suyas = rank::palabras_clave(titulo);
        claves.iter().any(|c| suyas.iter().any(|p| p == c))
    })
}

/// Averigua cómo se busca en una y le pregunta por lo pedido. Dice además si da justo eso.
pub(crate) async fn probar(
    n: usize,
    c: &Candidata,
    infra: &InfraRed,
) -> Result<(bool, Propuesta), No> {
    let primera = c.palabras.first().ok_or(No::SinNada)?;
    let mut fin = webs::reconocer(&c.direccion, Some(primera), None, false, infra).await;
    if let (Err(no), Some(pagina)) = (&fin, &c.pagina)
        && no.le_falta_la_lista()
    {
        fin = webs::reconocer(pagina, Some(primera), None, false, infra).await;
    }
    let mut h = match fin {
        Ok(Hallada::Web(h)) => h,
        // Un indexador pide una clave que aquí no hay.
        Ok(Hallada::Indexador(_))
        | Err(NoVale::PideEntrar | NoVale::PideUsuario | NoVale::PideClave) => {
            return Err(No::PideCuenta);
        }
        Err(no) if no.es_pasajero() => return Err(No::Muda),
        Err(_) => return Err(No::Cerrada),
    };
    // La que solo enseña lo último que publica no se sabe si lo tiene.
    if h.buscador.entera {
        return Err(No::SinNada);
    }
    let mut con = c
        .palabras
        .iter()
        .position(|p| h.buscador.palabra.as_deref() == Some(p));
    if con != Some(0) {
        for (i, p) in c.palabras.iter().enumerate() {
            if con.is_some_and(|ya| ya <= i) {
                break;
            }
            match webs::buscar_tambien(&mut h, p, infra).await {
                Ok(true) if habla_de(&h, p) => con = Some(i),
                Ok(_) => {}
                Err(_) => return Err(No::Cerrada),
            }
        }
    }
    let con = con.ok_or(No::SinNada)?;
    if let Some(nombre) = &c.nombre {
        h.buscador.nombre.clone_from(nombre);
    }
    let sitio = c.servidor();
    Ok((
        con < c.justas,
        Propuesta {
            id: format!("web-{}-{n}", consultor::ahora()),
            nombre: h.buscador.nombre.clone(),
            sitio: sitio.trim_start_matches("www.").to_owned(),
            que_tiene: c.que_tiene.clone(),
            prueba: (c.direccion.clone(), c.palabras[con].clone()),
            paso: Paso::Probada(h),
            puesta: false,
            directa: false,
        },
    ))
}

/// Lo que se le dice a la persona al acabar.
#[must_use]
pub(super) fn dicho(h: &Halladas) -> String {
    let que = super::hacer::dentro(&h.que);
    let n = h.suyas.len();
    match (n, h.justas) {
        (0, _) => {}
        (1, true) => {
            return t!("Una tiene lo que pides. La he probado con una búsqueda:").to_owned();
        }
        (_, true) => return tf!("{n} tienen lo que pides. Las he probado con una búsqueda:"),
        (1, false) => {
            return tf!("No he encontrado «{que}» exactamente. Esta tiene algo parecido:");
        }
        (_, false) => {
            return tf!("No he encontrado «{que}» exactamente. Estas tienen algo parecido:");
        }
    }
    let mut por_que = Vec::new();
    let mut poner = |n: usize, una: &str, varias: String| match n {
        0 => {}
        1 => por_que.push(una.to_owned()),
        _ => por_que.push(varias),
    };
    let (nada, cuenta, cerradas, mudas) = (h.sin_nada, h.cuentas.len(), h.no_se_dejan, h.mudas);
    poner(
        nada,
        t!("1 no da nada con eso"),
        tf!("{nada} no dan nada con eso"),
    );
    poner(cuenta, t!("1 pide cuenta"), tf!("{cuenta} piden cuenta"));
    poner(
        cerradas,
        t!("1 no deja buscar a un programa"),
        tf!("{cerradas} no dejan buscar a un programa"),
    );
    poner(
        h.tapadas,
        t!("1 es para adultos, y has elegido no verlo"),
        tf!("{} son para adultos, y has elegido no verlo", h.tapadas),
    );
    poner(mudas, t!("1 no contesta"), tf!("{mudas} no contestan"));
    let probadas = h.probadas;
    match (probadas, h.persona) {
        (0, true) => t!("El buscador quiere comprobar que eres una persona. Ábrelo tú y dime cuál de las webs que salgan quieres que pruebe.")
            .to_owned(),
        (0, false) => tf!("No he encontrado ninguna web donde buscar «{que}». Si conoces alguna, dame su dirección y la pruebo."),
        _ => {
            let motivos = por_que.join(", ");
            tf!("He probado {probadas} y ninguna lo tiene: {motivos}. Si conoces alguna, dame su dirección y la pruebo.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn que(texto: &str, ingles: Option<&str>, donde: &[&str]) -> QueBusca {
        QueBusca {
            texto: texto.to_owned(),
            en_ingles: ingles.map(str::to_owned),
            donde: donde.iter().map(|d| (*d).to_owned()).collect(),
        }
    }

    #[test]
    fn se_pregunta_por_lo_pedido_y_luego_sin_decir_de_que_clase_es() {
        let q = que("partituras de guitarra", Some("guitar sheet music"), &[]);
        assert_eq!(
            palabras_para(&q),
            ["partituras guitarra", "guitar sheet music", "guitarra"]
        );
        assert_eq!(palabras_para(&que("faros", None, &[])), ["faros"]);
    }

    /// Lo que se le ocurra al modelo no abre la red de casa ni lleva claves.
    #[test]
    fn del_modelo_solo_valen_webs_de_internet_y_su_portada() {
        let q = que(
            "faros",
            None,
            &[
                "http://faros.example",
                "https://192.168.1.1/",
                "https://ana:x@faros.example/",
                "localhost",
                "https://faros.example:8443/",
                "faros.example/borra?todo=1",
                "https://mapas.example/x",
            ],
        );
        let donde: Vec<String> = de_lo_que_sabe(&q)
            .into_iter()
            .map(|c| c.direccion)
            .collect();
        assert_eq!(donde, ["https://faros.example/", "https://mapas.example/"]);
    }

    #[test]
    fn la_clave_que_traiga_una_direccion_de_fuera_no_se_usa() {
        for clave in ["apikey", "authorization", "token"] {
            let salida = undaload_sources::propio::EnLaWeb {
                direccion: format!("https://a.example/?{clave}=secreto"),
                pagina: format!("https://a.example/buscar?{clave}=secreto&q=faros"),
                titulo: "Faros".into(),
            };
            let c = Candidata::que_sale(salida, &que("faros", None, &[]));
            assert_eq!(c.direccion, "https://a.example/");
            assert_eq!(
                c.pagina.as_deref(),
                Some("https://a.example/buscar?q=faros")
            );
        }
    }

    #[test]
    fn se_dice_que_ha_pasado_con_las_que_no() {
        let h = Halladas {
            que: "faros".into(),
            probadas: 7,
            sin_nada: 4,
            no_se_dejan: 1,
            mudas: 2,
            ..Halladas::default()
        };
        let dice = dicho(&h);
        for esta in [
            "7",
            "4 no dan nada con eso",
            "1 no deja buscar",
            "2 no contestan",
        ] {
            assert!(dice.contains(esta), "{dice}");
        }
        assert!(!dice.contains("cuenta"), "{dice}");
    }

    /// Con Internet de verdad: de cada encargo de la lista, qué webs se enseñarían y qué dan. `UNDALOAD_BLOOD` es el programa y
    /// `UNDALOAD_ENCARGOS`, la lista: lo pedido, en inglés y lo que tiene que salir, partido con «|».
    #[test]
    #[ignore = "usa la red y necesita UNDALOAD_BLOOD"]
    fn en_vivo_se_encuentran_webs_que_lo_tienen() {
        let blood = std::env::var_os("UNDALOAD_BLOOD").expect("falta UNDALOAD_BLOOD");
        let lista = std::env::var("UNDALOAD_ENCARGOS").expect("falta UNDALOAD_ENCARGOS");
        let lista = std::fs::read_to_string(lista).expect("se lee");
        let rt = tokio::runtime::Runtime::new().expect("reloj");
        let mut s = State::default();
        s.entorno = s.entorno.con_internet();
        let camino = undaload_engines::camino::Camino::abrir(s.entorno.salida.clone(), None);
        let camino = rt.block_on(camino).expect("camino");
        let trae = Arc::new(crate::agente::ojos::por(&camino));
        crate::agente::pruebas::con_blood(&mut s, blood.into(), trae);
        let infra = s.entorno.infra.clone();
        let (mut van, mut bien) = (0, 0);
        for l in lista.lines().filter(|l| !l.starts_with('#')) {
            let mut campos = l.split('\t');
            let (Some(texto), Some(ingles), Some(vale)) =
                (campos.next(), campos.next(), campos.next())
            else {
                continue;
            };
            infra.vivas().poner_ojos(
                super::super::ojos::EnLaJaula::con(&s, super::super::ojos::Abiertos::default())
                    .map(Arc::new),
            );
            let q = que(texto, Some(ingles).filter(|t| !t.is_empty()), &[]);
            let buscador = direccion::Buscador::default().buscar(texto);
            let antes = std::time::Instant::now();
            let nada = BTreeSet::new();
            let h = rt.block_on(buscar(
                &q,
                false,
                (&[], &nada),
                &buscador,
                infra.clone(),
                |_, _| {},
            ));
            let habla = |p: &Propuesta| {
                p.probada().is_some_and(|h| {
                    h.muestra.iter().any(|(t, _)| {
                        let t = t.to_lowercase();
                        vale.split('|').any(|v| t.contains(v))
                    })
                })
            };
            let acierta = h.suyas.iter().any(habla);
            van += 1;
            bien += usize::from(acierta);
            println!(
                "{}\t{texto}\t{:.0} s\tprobadas {} · nada {} · cuenta {} · cerradas {} · mudas {} · persona {} · justas {}",
                if acierta { "BIEN" } else { "NO" },
                antes.elapsed().as_secs_f32(),
                h.probadas,
                h.sin_nada,
                h.cuentas.len(),
                h.no_se_dejan,
                h.mudas,
                h.persona,
                h.justas
            );
            for p in &h.suyas {
                let muestra: Vec<_> = p
                    .probada()
                    .map(|h| h.muestra.iter().take(3).map(|(t, _)| t.as_str()).collect())
                    .unwrap_or_default();
                println!(
                    "  {}\t{}\t{}\t{muestra:?}",
                    if habla(p) { "sí" } else { "NO LO TIENE" },
                    p.sitio,
                    p.prueba.1
                );
            }
        }
        println!("TOTAL {bien} de {van}");
        infra.vivas().poner_ojos(None);
    }
}
