//! Lo que se le hace a una fuente que ya está: entrar en ella y salir, arreglarla, cambiarle el nombre, quitarla y volver a
//! ponerla. Vale lo mismo pedido en Fuentes que hablando con el asistente.

use std::time::Duration;

use undaload_cuenta::Sesion;
use undaload_engines::directa::{Credencial, Pega, Puerta};
use undaload_navega::dicho::{EnFuente, Fuente, Para};
use undaload_sources::propio::{self, Arreglo, Buscador, Mudanza, NoVale, Reconocida};
use undaload_sources::torznab::TorznabConfig;
use undaload_sources::veto;

use super::vivas::{Acceso, Secreto, en_el_llavero};
use super::{Casa, DeLaPersona, Estado, solas};
use crate::errores::Sujeto;
use crate::navegador::puente;
use crate::preferencias::Indexador;
use crate::runtime::{self, Evento, LLAVERO, preferir};
use crate::state::{Dialogo, State, Tono};

/// Lo que se puede deshacer quitar una. Después se borran su sesión y su clave.
const SE_DESHACE: Duration = Duration::from_secs(5 * 60);
/// Letras de un nombre.
const MAX_NOMBRE: usize = 60;

/// Una que se ha quitado, por si se vuelve a poner donde estaba.
#[derive(Clone, Debug)]
pub enum Quitada {
    Web(usize, Buscador),
    Indexador(usize, Indexador, Option<TorznabConfig>),
}

impl Quitada {
    fn id(&self) -> &str {
        match self {
            Self::Web(_, b) => &b.id,
            Self::Indexador(_, i, _) => &i.id,
        }
    }
}

/// Cómo va, sin salir a la red. Vale para una web y para un buscador de los de Jackett.
#[must_use]
pub fn estado(s: &State, id: &str) -> Estado {
    let vivas = s.entorno.infra.vivas();
    let web = s.preferencias.webs.iter().find(|b| b.id == id);
    match vivas.estado(id) {
        Estado::Arreglandose => Estado::Arreglandose,
        suyo => web
            .and_then(|w| solas::espera_a_la_persona(w, vivas))
            .map_or(suyo, Estado::SeMuda),
    }
}

/// La página en la que se entra.
fn portada(web: &Buscador) -> String {
    web.dicha.clone().unwrap_or_else(|| {
        web.revisar()
            .map_or_else(|_| web.plantilla.clone(), |p| p.servidor())
    })
}

/// Deja a mano los motores, y el permiso de las que están en la red de la persona o no van cifradas.
pub(crate) fn al_arrancar(s: &State) {
    let vivas = s.entorno.infra.vivas();
    vivas.con_motores(s.entorno.motores());
    for web in &s.preferencias.webs {
        if let Some(casa) = Casa::de_guardada(web) {
            vivas.poner_casa(&web.id, &casa);
        }
    }
}

/// Pide el usuario y la contraseña de un servidor que los pide él, y no una página. No pasan por la conversación.
pub(crate) fn pedir_usuario(s: &mut State, id: &str, url: &str, nombre: String) -> bool {
    if s.preferencias.privada {
        s.avisar(
            Tono::Mal(Sujeto::llamado(nombre)),
            *crate::cuentas::CALLADAS,
        );
        return false;
    }
    let Some(origen) = origen_de_verdad(url) else {
        return false;
    };
    s.abrir(Dialogo::Acceso {
        id: format!("{DE_FUENTE}{id}"),
        nombre,
        usuario: rune::TextEdit::new(""),
        clave: rune::TextEdit::new("").secure(),
        recordar: true,
        probando: false,
        fallo: None,
        puerta: Puerta {
            origen,
            que: Pega::Faltan,
        },
    });
    true
}

/// Delante del identificador, en el cuadro que se comparte con las descargas.
pub(crate) const DE_FUENTE: &str = "fuente:";

/// Lo que ha escrito la persona en ese cuadro. Se prueba ya, buscando.
pub(crate) fn con_usuario(
    s: &mut State,
    id: &str,
    origen: &str,
    suya: &Credencial,
    recordar: bool,
) {
    s.dialogo = None;
    let acceso = Acceso::nuevo(origen, Secreto::Usuario(suya.para_guardar()));
    s.entorno.infra.vivas().poner_acceso(id, acceso.clone());
    if s.preferencias.webs.iter().any(|b| b.id == id) {
        if recordar {
            guardar_acceso(s, id, acceso);
        } else {
            acceso.para_bajar(&s.entorno.motores().accesos());
        }
        arreglar(s, id);
    } else {
        crate::fuente_nueva::ya_se_ha_entrado(s, id);
    }
}

/// El origen al que se conecta, también si se habla por WebDAV.
pub(crate) fn origen_de_verdad(url: &str) -> Option<String> {
    if let Ok(Some((casa, _))) = Casa::de(url) {
        return Some(casa.origen());
    }
    let origen = reqwest::Url::parse(url).ok()?.origin();
    origen.is_tuple().then(|| origen.ascii_serialization())
}

/// Abre su web dentro de Undaload para que entre la persona, o el cuadro de su usuario y contraseña si los pide el
/// servidor. Lo que se escriba no lo ven ni el asistente ni la conversación.
pub fn entrar(s: &mut State, id: &str) {
    let _ = se_entra(s, id);
}

/// Lo mismo, y dice si se le ha abierto. Si no, ya se ha avisado.
pub(crate) fn se_entra(s: &mut State, id: &str) -> bool {
    let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id) else {
        return false;
    };
    let nombre = web.nombre.clone();
    if let Some(casa) = Casa::de_guardada(web) {
        return pedir_usuario(s, id, &casa.origen(), nombre);
    }
    let url = portada(web);
    entrar_en(s, id, url, nombre, Para::Entrar)
}

/// Con qué número la conoce el navegador. No cambia: con otro se perdería su sesión.
fn en_el_navegador(id: &str) -> Fuente {
    let huella = undaload_engines::hash::sha256_bytes(id.as_bytes());
    let mut suyo = [0; 16];
    for (n, b) in suyo.iter_mut().enumerate() {
        *b = u8::from_str_radix(&huella[n * 2..n * 2 + 2], 16).unwrap_or_default();
    }
    Fuente(suyo)
}

/// Lo mismo, en una que todavía no se ha añadido. Dice si se le ha abierto.
pub(crate) fn entrar_en(s: &mut State, id: &str, url: String, nombre: String, para: Para) -> bool {
    if s.preferencias.privada {
        s.avisar(
            Tono::Mal(Sujeto::llamado(nombre)),
            *crate::cuentas::CALLADAS,
        );
        return false;
    }
    let Some(origen) = origen_de_verdad(&url).filter(|o| o.starts_with("https://")) else {
        s.avisar(
            Tono::Mal(Sujeto::llamado(nombre)),
            t!("Esa página no va cifrada: ahí no se usa tu cuenta"),
        );
        return false;
    };
    let se_llama = nombre.clone();
    let que = EnFuente {
        fuente: en_el_navegador(id),
        url: url.clone(),
        origen,
        nombre,
        para,
    };
    let id = id.to_owned();
    puente::entrar_en_fuente(s, que, move |s, trae| {
        // Si ha cerrado la página sin decir que ya está, no hay nada que mirar.
        let Some(galletas) = trae else { return };
        let servidor = undaload_cuenta::servidor_de(&url).unwrap_or_default();
        if s.preferencias.privada {
            return;
        }
        match Sesion::de(&servidor, galletas) {
            Some(sesion) => dentro(s, &id, &url, sesion),
            // Hay webs que solo querían ver a una persona y no dejan nada.
            None if para == Para::Comprobar => probar_ya(s, &id),
            None => s.avisar(
                Tono::Mal(Sujeto::llamado(&se_llama)),
                t!("Esa web no ha dejado ninguna sesión: parece que no se ha entrado"),
            ),
        }
    });
    puente::abierto(s)
}

/// Ha acabado lo que se hacía en su web: se mira si ha servido.
fn probar_ya(s: &mut State, id: &str) {
    if s.preferencias.webs.iter().any(|b| b.id == id) {
        arreglar(s, id);
    } else {
        crate::fuente_nueva::ya_se_ha_entrado(s, id);
    }
}

/// Se ha entrado. La sesión es de esta fuente: no se usa con los vídeos ni con ninguna otra.
fn dentro(s: &mut State, id: &str, url: &str, sesion: Sesion) {
    let suyo = Acceso::nuevo(url, Secreto::Sesion(sesion));
    s.entorno.infra.vivas().poner_acceso(id, suyo.clone());
    if s.preferencias.webs.iter().any(|b| b.id == id) {
        guardar_acceso(s, id, suyo);
        s.entorno.infra.vivas().poner_estado(id, Estado::Bien);
    }
    // Con la cuenta puede contestar de otra manera: se mira ya, y así se sabe si ha servido.
    probar_ya(s, id);
}

/// Lo deja en el Llavero y listo para bajar de ahí.
pub(crate) fn guardar_acceso(s: &mut State, id: &str, suyo: Acceso) {
    let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() else {
        return;
    };
    let suyo = suyo.tambien(&web.plantilla);
    suyo.para_bajar(&s.entorno.motores().accesos());
    s.entorno.infra.vivas().poner_acceso(id, suyo.clone());
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
            b.con_cuenta = true;
        }
    });
    let Ok(texto) = serde_json::to_vec(&suyo) else {
        return;
    };
    let (buzon, llavero, cuenta) = (s.entorno.buzon(), s.entorno.llavero(), en_el_llavero(id));
    let nombre = web.nombre;
    s.entorno.lanzar(async move {
        // Puede preguntar algo a la persona: nunca en el hilo de la interfaz.
        let guardada = tokio::task::spawn_blocking(move || {
            llavero.write_account(LLAVERO, &cuenta, &texto)
        })
        .await;
        if runtime::sin_guardar(guardada) {
            buzon.enviar(Evento::NoSePudo(
                Sujeto::llamado(nombre),
                t!("No se pudo guardar en el Llavero cómo entras en esa fuente: al cerrar Undaload habrá que entrar otra vez").to_owned(),
            ));
        }
    });
}

/// Deja de entrar en ella: su sesión se borra de este Mac.
pub fn salir(s: &mut State, id: &str) {
    let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() else {
        return;
    };
    olvidar_acceso(s, id);
    s.entorno.infra.vivas().poner_estado(id, Estado::Bien);
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
            b.con_cuenta = false;
        }
    });
    s.avisar_de(Tono::Bien, t!("Sesión borrada de este Mac"), &web.nombre);
}

fn olvidar_acceso(s: &mut State, id: &str) {
    if let Some(suyo) = s.entorno.infra.vivas().quitar_acceso(id) {
        suyo.dejar_de_bajar(&s.entorno.motores().accesos());
    }
    runtime::olvidar_del_llavero(s, &en_el_llavero(id), t!("Su clave"));
    puente::olvidar_fuente(s, en_el_navegador(id));
}

/// La reconoce otra vez, con la dirección con la que se añadió.
pub fn arreglar(s: &mut State, id: &str) {
    if let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() {
        reconocerla(s, web, None);
    }
}

/// Pasa a buscar en otra parte de la misma web, como su catálogo. Si ahí no da nada, se queda como estaba. Dice si hay
/// alguna que se llame así.
pub(crate) fn buscar_en_otra_parte(s: &mut State, id: &str, dicho: &str) -> bool {
    let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() else {
        return false;
    };
    let Some(donde) = web.otra_parte(dicho) else {
        return false;
    };
    let como_estaba = web.clone();
    reconocerla(
        s,
        Buscador {
            dicha: Some(donde),
            ..web
        },
        Some(como_estaba),
    );
    true
}

fn reconocerla(s: &mut State, web: Buscador, como_estaba: Option<Buscador>) {
    super::preparar_ojos(s);
    let id = &web.id;
    let infra = s.entorno.infra.clone();
    if infra.vivas().estado(id) == Estado::Arreglandose {
        return;
    }
    let buzon = s.entorno.buzon();
    if let Some(nueva) = solas::espera_a_la_persona(&web, infra.vivas()) {
        buzon.enviar(Evento::WebArreglada(web.id, Err(NoVale::SeMuda(nueva))));
        return;
    }
    infra.vivas().poner_estado(id, Estado::Arreglandose);
    s.entorno.lanzar(async move {
        let red = DeLaPersona::con_lo_suyo(&infra, &web);
        let fin = reconocer_otra_vez(&web, &red, None).await;
        let fin = match (fin, como_estaba) {
            (Ok(nueva), Some(antes)) => Ok(sin_perder_la_de_antes(nueva, antes)),
            (Err(_), Some(antes)) => Ok(antes),
            (fin, None) => fin,
        };
        buzon.enviar(Evento::WebArreglada(web.id, fin.map(Box::new)));
    });
}

/// La persona ha dicho que sí: se busca donde dice que está ahora. Ni su cuenta, ni su sesión, ni su clave van con ella.
pub fn mudarla(s: &mut State, id: &str) {
    let infra = s.entorno.infra.clone();
    let Estado::SeMuda(nueva) = estado(s, id) else {
        return;
    };
    let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id).cloned() else {
        return;
    };
    super::preparar_ojos(s);
    infra.vivas().poner_estado(id, Estado::Arreglandose);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let red = DeLaPersona {
            a_mano: true,
            ..DeLaPersona::con(&infra, None)
        };
        let palabra = web.palabra.as_deref();
        let mut fin = propio::reconocer(&nueva, palabra, &red).await;
        if fin.as_ref().is_err_and(NoVale::le_falta_la_lista)
            && let Some(pintada) = super::pintadas::reconocer(&nueva, palabra, &red).await
        {
            fin = pintada;
        }
        let fin = la_misma(&web, fin, (false, Some(nueva)), Arreglo::SeMudo);
        buzon.enviar(Evento::WebArreglada(web.id, fin.map(Box::new)));
    });
}

/// Ha dicho que no: se queda donde está, y no se le vuelve a preguntar.
pub fn dejarla(s: &mut State, id: &str) {
    let Estado::SeMuda(a) = estado(s, id) else {
        return;
    };
    s.entorno.infra.vivas().poner_estado(id, Estado::Bien);
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
            b.mudanza = Some(Mudanza { a, no: true });
        }
    });
}

/// Lo que ha salido buscando se guarda: si se cierra la app, la pregunta sigue en pie al abrirla.
fn guardar_las_que_se_mudan(s: &mut State) {
    let vivas = s.entorno.infra.vivas();
    let nuevas: Vec<(String, String)> = s
        .preferencias
        .webs
        .iter()
        .filter(|w| w.mudanza.is_none())
        .filter_map(|w| Some((w.id.clone(), solas::espera_a_la_persona(w, vivas)?)))
        .collect();
    if nuevas.is_empty() {
        return;
    }
    preferir(s, |p| {
        for (id, a) in nuevas {
            if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
                b.mudanza = Some(Mudanza { a, no: false });
            }
        }
    });
}

/// Se puede volver a la parte en la que se buscaba.
fn sin_perder_la_de_antes(mut nueva: Buscador, antes: Buscador) -> Buscador {
    let mut otras = antes.otras;
    if antes.cuerpo.is_none() && !antes.entera {
        otras.insert(0, antes.plantilla);
    }
    otras.retain(|o| *o != nueva.plantilla);
    otras.truncate(propio::MAX_OTRAS);
    nueva.otras = otras;
    // Lo ha pedido la persona: no es un arreglo.
    nueva.cambio = antes.cambio;
    nueva
}

/// La misma fuente, como contesta ahora o donde esté ahora. Lo que puso la persona se queda. `motivo` es por lo que ha dejado
/// de ir, si se sabe.
pub(super) async fn reconocer_otra_vez(
    web: &Buscador,
    red: &DeLaPersona<'_>,
    motivo: Option<&NoVale>,
) -> Result<Buscador, NoVale> {
    let (donde, palabra) = (portada(web), web.palabra.as_deref());
    let mut fin = propio::reconocer(&donde, palabra, red).await;
    let que = solas::que_le_pasa(motivo.or(fin.as_ref().err()));
    if fin.as_ref().is_err_and(|no| *no != NoVale::Vetada)
        && red.casa.is_none()
        // Si ya ha dicho que se quede, no se mira más.
        && web.mudanza.is_none()
        && let Some(nueva) = solas::mudanza(&donde, &web.nombre, red.infra).await
    {
        // Dentro de su dominio ya se la ha seguido. A otro no va sola.
        return Err(NoVale::SeMuda(nueva));
    }
    if fin.as_ref().is_err_and(NoVale::le_falta_la_lista)
        && let Some(pintada) = super::pintadas::reconocer(&donde, palabra, red).await
    {
        fin = pintada;
    }
    let como_era = (web.con_cuenta, web.dicha.clone());
    la_misma(web, fin, como_era, que)
}

/// Lo reconocido, con lo que la persona le puso y lo que ha pasado. `con` es si tiene cuenta y la dirección que se dijo.
fn la_misma(
    web: &Buscador,
    fin: Result<Reconocida, NoVale>,
    (con_cuenta, dicha): (bool, Option<String>),
    que: Arreglo,
) -> Result<Buscador, NoVale> {
    match fin? {
        Reconocida::Buscador(h) => {
            let nueva = Buscador {
                id: web.id.clone(),
                nombre: web.nombre.clone(),
                categoria: web.categoria.clone(),
                apagado: web.apagado,
                con_cuenta,
                servidor: web.servidor.clone(),
                dicha,
                ..h.buscador
            };
            Ok(solas::con_su_historia(nueva, web, que))
        }
        Reconocida::Indexador { .. } => Err(NoVale::Cambiada),
    }
}

pub(crate) fn arreglada(s: &mut State, id: &str, fin: Result<Box<Buscador>, NoVale>) {
    let infra = s.entorno.infra.clone();
    match fin {
        Ok(web) => {
            infra.vivas().poner_estado(id, Estado::Bien);
            apuntar(s, *web);
        }
        Err(no) => {
            infra.vivas().no_va(id, &no);
            let web = s.preferencias.webs.iter().find(|b| b.id == id);
            let nombre = web
                .filter(|w| w.mudanza.is_some())
                .map(|w| w.nombre.clone());
            // Ha dicho que sí y allí no se ha podido: la pregunta vuelve, y se cuenta por qué.
            if let Some(nombre) = nombre.filter(|_| !matches!(no, NoVale::SeMuda(_))) {
                let dicho = crate::formato::mayuscula(&no.frase());
                s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), dicho);
            }
        }
    }
    guardar_las_que_se_mudan(s);
    crate::agente::fuente_arreglada(s, id);
}

fn apuntar(s: &mut State, web: Buscador) {
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == web.id) {
            // Se le ha podido cambiar el nombre mientras tanto.
            *b = Buscador {
                nombre: b.nombre.clone(),
                apagado: b.apagado,
                ..web
            };
        }
    });
}

/// Las que se han arreglado solas mientras se buscaba en ellas.
pub(crate) fn recoger_arregladas(s: &mut State) {
    for web in s.entorno.infra.vivas().recoger_arregladas() {
        apuntar(s, web);
    }
    guardar_las_que_se_mudan(s);
}

/// Le cambia el nombre.
///
/// # Errors
/// Si ese no puede ser.
pub fn renombrar(s: &mut State, id: &str, nombre: &str) -> Result<(), String> {
    let limpio: String = undaload_sources::texto::al_derecho(nombre)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NOMBRE)
        .collect();
    let limpio = limpio.trim().to_owned();
    if limpio.is_empty() || veto::fuente_vetada(&limpio, "") {
        return Err(t!("Ese nombre no puede ser").to_owned());
    }
    if let Some(c) = s.entorno.indexadores_mut().iter_mut().find(|c| c.id == id) {
        c.nombre.clone_from(&limpio);
    }
    preferir(s, |p| {
        if let Some(b) = p.webs.iter_mut().find(|b| b.id == id) {
            b.nombre.clone_from(&limpio);
        } else if let Some(i) = p.indexadores.iter_mut().find(|i| i.id == id) {
            i.nombre = limpio;
        }
    });
    Ok(())
}

/// La quita. Durante un rato se puede volver a poner como estaba, con su cuenta; después se borra lo que hubiera de ella en
/// el Llavero. Si la app se cierra antes, se borra al abrirla.
pub fn quitar(s: &mut State, id: &str) {
    let p = &s.preferencias;
    let quitada = if let Some(i) = p.webs.iter().position(|b| b.id == id) {
        Quitada::Web(i, p.webs[i].clone())
    } else if let Some(i) = p.indexadores.iter().position(|b| b.id == id) {
        let config = s.entorno.indexadores().iter().find(|c| c.id == id).cloned();
        Quitada::Indexador(i, p.indexadores[i].clone(), config)
    } else {
        return;
    };
    let nombre = match &quitada {
        Quitada::Web(_, b) => b.nombre.clone(),
        Quitada::Indexador(_, i, _) => i.nombre.clone(),
    };
    s.entorno.indexadores_mut().retain(|c| c.id != id);
    preferir(s, |p| {
        p.webs.retain(|b| b.id != id);
        p.indexadores.retain(|i| i.id != id);
        p.por_olvidar.insert(id.to_owned());
    });
    // La misma se puede quitar, reponer y quitar otra vez: cada una tiene su plazo.
    let vez = s.entorno.numero();
    s.fuentes_quitadas.push((vez, quitada));
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        tokio::time::sleep(SE_DESHACE).await;
        buzon.enviar(Evento::OlvidarFuente(vez));
    });
    s.poner_aviso(crate::errores::Aviso {
        texto: t!("Fuente quitada").to_owned(),
        detalle: nombre,
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(crate::errores::Lleva::ReponerFuente),
    });
}

/// Vuelve a ponerla donde estaba, con su cuenta. Dice si se ha podido.
pub fn deshacer_quitar(s: &mut State, id: &str) -> bool {
    let Some(i) = s.fuentes_quitadas.iter().rposition(|(_, q)| q.id() == id) else {
        return false;
    };
    match s.fuentes_quitadas.remove(i).1 {
        Quitada::Web(i, web) => preferir(s, |p| {
            p.webs.insert(i.min(p.webs.len()), web);
            p.por_olvidar.remove(id);
        }),
        Quitada::Indexador(i, suyo, config) => {
            s.entorno.indexadores_mut().extend(config);
            preferir(s, |p| {
                p.indexadores.insert(i.min(p.indexadores.len()), suyo);
                p.por_olvidar.remove(id);
            });
        }
    }
    true
}

/// La del aviso, que es la última que se ha quitado.
pub(crate) fn deshacer_la_ultima(s: &mut State) {
    if let Some(id) = s.fuentes_quitadas.last().map(|(_, q)| q.id().to_owned()) {
        deshacer_quitar(s, &id);
    }
}

/// Ya no se puede deshacer esa vez: fuera su sesión y su clave.
pub(crate) fn olvidar(s: &mut State, vez: u64) {
    let Some(i) = s.fuentes_quitadas.iter().position(|(v, _)| *v == vez) else {
        return;
    };
    let quitada = s.fuentes_quitadas.remove(i).1;
    let id = quitada.id();
    if let Quitada::Web(..) = quitada {
        olvidar_lo_suyo(s, id);
    } else {
        runtime::olvidar_del_llavero(s, id, t!("Su clave"));
        s.entorno.infra.vivas().olvidar(id);
    }
    preferir(s, |p| {
        p.por_olvidar.remove(id);
    });
}

/// No queda nada de una que ya no está: ni en la memoria ni en el Llavero.
pub(crate) fn olvidar_lo_suyo(s: &mut State, id: &str) {
    olvidar_acceso(s, id);
    s.entorno.infra.vivas().olvidar(id);
}

/// Al abrir: las que se quitaron y no dio tiempo a borrar.
pub(crate) fn olvidar_las_de_antes(s: &mut State) {
    for id in s.preferencias.por_olvidar.clone() {
        // Los buscadores de Jackett guardan su clave con su identificador a secas.
        let cuenta = if id.starts_with("indexador-") {
            id.clone()
        } else {
            en_el_llavero(&id)
        };
        runtime::olvidar_del_llavero(s, &cuenta, t!("Su clave"));
        if cuenta != id {
            puente::olvidar_fuente(s, en_el_navegador(&id));
        }
    }
    if !s.preferencias.por_olvidar.is_empty() {
        preferir(s, |p| p.por_olvidar.clear());
    }
}

/// Lo leído del Llavero al abrir.
pub(crate) fn poner_leido(
    infra: &crate::consultor::InfraRed,
    accesos: &undaload_engines::directa::Accesos,
    id: &str,
    guardado: &str,
) {
    if let Ok(suyo) = serde_json::from_str::<Acceso>(guardado) {
        suyo.para_bajar(accesos);
        infra.vivas().poner_acceso(id, suyo);
    }
}
