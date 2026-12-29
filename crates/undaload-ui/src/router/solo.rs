//! Los puertos, sin preguntar cada paso. Cuando el router no deja que las apps los abran, la app entra en su página, pone
//! las reglas y sale; y las quita cuando sobran. Aquí se decide cuándo, con qué clave y qué se le cuenta a la persona.
//!
//! Lo decide un solo sitio: un intento por cada cambio de red, de dirección o de puerto. Tras un rechazo no se insiste, que
//! muchos routers se cierran un rato, y cada motivo se dice una vez en cada router.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use undaload_navega::dicho::Parado;
use undaload_navega::router::{Puerto, Sobra};
use undaload_sistema::diario;

use super::{ReglaPuesta, las_de};
use crate::claves;
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::navegador::puente;
use crate::runtime::{self, Evento};
use crate::state::{Delante, State, Tono};

/// Lo que se deja entre un intento que ha fallado por el camino y el siguiente. Después, a esperar a que cambie algo.
const ESPERAS: [Duration; 3] = [
    Duration::from_secs(10 * 60),
    Duration::from_secs(60 * 60),
    Duration::from_secs(6 * 60 * 60),
];
/// Entrar, poner las reglas y mirar desde fuera no pasa de esto.
const TOPE: Duration = Duration::from_secs(6 * 60);
/// Lo que se espera a que ella elija cuál es este Mac.
const ELIGE: Duration = Duration::from_secs(10 * 60);
/// Al desinstalar hay alguien delante mirando.
const AL_IRSE: Duration = Duration::from_secs(90);
/// Los motivos que se recuerdan haber dicho.
const DICHOS: usize = 64;

/// Para qué se mira en qué red está este Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Para {
    /// Ha cambiado algo, y puede que haya que entrar.
    PorSiAcaso,
    /// Lo pide la persona: se le dice siempre qué pasa.
    Ella,
    /// Hay que quitar las reglas.
    Quitar,
    /// Lo mismo, y lo acaba de pedir la persona.
    QuitarElla,
    /// Lo mismo, antes de desinstalar. Si no se puede, no se le pide nada: se dice al final.
    AlIrse,
}

impl Para {
    fn quita(self) -> bool {
        matches!(self, Self::Quitar | Self::QuitarElla | Self::AlIrse)
    }

    fn ella(self) -> bool {
        matches!(self, Self::Ella | Self::QuitarElla)
    }
}

/// Lo que se intenta. Si nada de esto cambia, no se repite.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Que {
    ip: Ipv4Addr,
    huella: String,
    mac: Ipv4Addr,
    puertos: Vec<Puerto>,
    sobran: usize,
    /// Consta que no se llega desde fuera, aunque las reglas estén.
    no_llega: bool,
}

#[derive(Debug)]
struct Intento {
    que: Que,
    veces: usize,
    /// Cuándo se puede repetir. Nada: hasta que cambie algo o lo pida la persona.
    desde: Option<Instant>,
}

/// Lo que está haciendo.
#[derive(Debug)]
struct Ahora {
    que: Que,
    para: Para,
    /// Le toca a ella: elegir este Mac en la lista del router.
    le_toca: bool,
    puestas: Vec<Puerto>,
    quitadas: Vec<Puerto>,
}

/// El que decide.
#[derive(Debug, Default)]
pub struct Solo {
    /// El router de la red en la que está este Mac, mirado la última vez.
    aqui: Option<(Ipv4Addr, String)>,
    ultimo: Option<Intento>,
    ahora: Option<Ahora>,
    /// Lo que espera a que la persona ponga la clave.
    con_la_clave: Option<Para>,
    /// La persona acaba de decir que sí a que entre. Vale para el router en el que esté.
    acaba_de_dejar: bool,
    /// Se está mirando en qué red está este Mac.
    mirando: bool,
    vez: u64,
    #[cfg(test)]
    pub(crate) de_prueba: Option<(Ipv4Addr, String)>,
}

/// Está entrando o poniendo las reglas.
#[must_use]
pub fn en_marcha(s: &State) -> bool {
    s.router_solo.ahora.as_ref().is_some_and(|a| !a.le_toca) || s.router_solo.mirando
}

/// Está dentro, y se puede ver por dónde va.
#[must_use]
pub fn dentro(s: &State) -> bool {
    s.router_solo.ahora.is_some()
}

/// Tiene delante el cuadro en el que se le pide.
#[must_use]
pub fn espera_la_clave(s: &State) -> bool {
    matches!(&s.dialogo, Some(crate::state::Dialogo::Clave(c)) if c.ahora)
}

/// Está quitándolas.
#[must_use]
pub fn quitando(s: &State) -> bool {
    s.router_solo.ahora.as_ref().is_some_and(|a| a.para.quita())
}

/// Espera a que la persona elija este Mac en la página del router.
#[must_use]
pub fn le_toca_elegir(s: &State) -> bool {
    s.router_solo.ahora.as_ref().is_some_and(|a| a.le_toca)
}

/// Con qué se reconoce la red de ese router, si es el de ahora.
#[must_use]
pub(crate) fn red_de(s: &State, ip: Ipv4Addr) -> String {
    let suya = s.router_solo.aqui.as_ref().filter(|(i, _)| *i == ip);
    suya.map(|(_, huella)| huella.clone()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------- cuándo

/// Ya se sabe cómo están los puertos.
pub(crate) fn al_saber(s: &mut State, ella: bool) {
    let Some(p) = &s.puertos else { return };
    if p.bien {
        // Llegan: lo que fallara antes ya no cuenta.
        s.router_solo.ultimo = None;
        return;
    }
    if !(ella || s.preferencias.abrir_puerto) {
        return;
    }
    let delante = matches!(p.delante, Some(Delante::OtroRouter | Delante::IpCompartida));
    if p.guia.is_some() || delante {
        mirar(s, if ella { Para::Ella } else { Para::PorSiAcaso });
    }
}

/// Lo pide la persona, ella misma o a través de Undine. Dice si hay algo que hacer.
pub(crate) fn pedir(s: &mut State) -> bool {
    if puente::encargo_solo(s, "").is_none() {
        return false;
    }
    s.router_solo.acaba_de_dejar = true;
    mirar(s, Para::Ella);
    true
}

/// Se ha apagado el ajuste: también se quita lo que se puso en la página.
pub(crate) fn al_apagar(s: &mut State) {
    if !quitando(s) {
        dejarlo(s);
    }
    if !s.preferencias.reglas_del_router.is_empty() {
        mirar(s, Para::QuitarElla);
    }
}

/// Antes de desinstalar se quitan, que después no queda quien lo haga. Dice si hay que esperar: al acabar sigue
/// [`crate::despedida::sin_reglas`].
pub(crate) fn al_irse(s: &mut State) -> bool {
    dejarlo(s);
    if s.preferencias.reglas_del_router.is_empty() {
        return false;
    }
    mirar(s, Para::AlIrse);
    true
}

/// Con el ajuste apagado no puede quedar ninguna: si entonces no se pudo, en cuanto se esté en su red.
pub(crate) fn quitar_las_que_queden(s: &mut State) {
    if !s.preferencias.abrir_puerto && !s.preferencias.reglas_del_router.is_empty() {
        mirar(s, Para::Quitar);
    }
}

/// «Deshacer», y «Quitarlas» en Ajustes: quita las que ha puesto y no vuelve a ponerlas solo.
pub(crate) fn deshacer(s: &mut State) {
    if s.preferencias.abrir_puerto {
        // Con él encendido se volverían a abrir.
        super::alternar(s);
    } else {
        mirar(s, Para::QuitarElla);
    }
}

fn mirar(s: &mut State, para: Para) {
    #[cfg(test)]
    {
        let aqui = s.router_solo.de_prueba.clone();
        if aqui.is_some() || para == Para::AlIrse {
            sabido(s, para, aqui);
        }
    }
    #[cfg(not(test))]
    {
        s.router_solo.mirando = true;
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            let aqui = puente::router_de_ahora().await;
            buzon.enviar(Evento::RouterDeAhora(para, aqui));
        });
    }
}

/// Ya se sabe en qué red está este Mac.
pub(crate) fn sabido(s: &mut State, para: Para, aqui: Option<(Ipv4Addr, String)>) {
    decidir(s, para, aqui);
    if para == Para::AlIrse && !dentro(s) {
        crate::despedida::sin_reglas(s);
    }
}

fn decidir(s: &mut State, para: Para, aqui: Option<(Ipv4Addr, String)>) {
    s.router_solo.mirando = false;
    s.router_solo.aqui.clone_from(&aqui);
    if s.router_solo.ahora.is_some() || puente::va_ella_por_el_router(s) {
        return;
    }
    let ella = para.ella();
    let deja = ella && std::mem::take(&mut s.router_solo.acaba_de_dejar);
    let Some((ip, huella)) = aqui else {
        if ella {
            s.avisar(
                Tono::Mal(Sujeto::llamado(t!("Conexión"))),
                t!("Ahora no sé cuál es tu router. Conéctate a su red y prueba otra vez"),
            );
        }
        return;
    };
    let encargo = if para.quita() {
        puente::encargo_de_quitar(s, ip, &huella)
    } else {
        let delante = s.puertos.as_ref().and_then(|p| p.delante);
        if let Some(delante) = delante.filter(|_| !ella) {
            return contar_lo_de_delante(s, delante, &huella);
        }
        puente::encargo_solo(s, &huella).filter(|e| e.ip == ip)
    };
    let Some(encargo) = encargo else { return };
    let no_llega = s.puertos.as_ref().and_then(|p| p.id_alta) == Some(false);
    let que = Que {
        ip,
        huella,
        mac: encargo.mac,
        puertos: encargo.puertos.clone(),
        sobran: encargo.sobran.len(),
        no_llega,
    };
    if !ella {
        if para == Para::PorSiAcaso && !no_llega && ya_estan(s, &que) {
            return;
        }
        let ultimo = s.router_solo.ultimo.as_ref().filter(|u| u.que == que);
        if ultimo.is_some_and(|u| u.desde.is_none_or(|d| Instant::now() < d)) {
            return;
        }
    }
    let con_dedo = s.preferencias.claves_con_touch && !s.claves.hay_dicha();
    if para == Para::AlIrse && (con_dedo || !claves::hay_para_el_router(s, ip, &que.huella)) {
        return;
    }
    if !claves::hay_para_el_router(s, ip, &que.huella) {
        s.router_solo.con_la_clave = Some(para);
        return pedir_la_clave(s, ella, &que.huella, None);
    }
    if !para.quita() && !puede_entrar(s, &que.huella, deja) {
        contar_una_vez(
            s,
            ella,
            &que.huella,
            "permiso",
            t!(
                "Con la clave que guardaste, Undaload puede abrir los puertos en la página de tu router y mantenerlos al día. Solo toca las reglas que pone"
            ),
            Some(Lleva::EntrarEnElRouter),
        );
        return;
    }
    // Para usar la clave hace falta su dedo: solo no se entra.
    if con_dedo && !ella {
        s.router_solo.con_la_clave = Some(para);
        contar_una_vez(
            s,
            false,
            &que.huella,
            "dedo",
            t!("Para abrir los puertos en tu router hace falta tu dedo"),
            Some(Lleva::EntrarEnElRouter),
        );
        return;
    }
    empezar(s, que, encargo, para);
}

/// Un solo sí por router, y desde ahí va sola. Guardar la clave para otra cosa no lo es.
fn puede_entrar(s: &mut State, huella: &str, deja: bool) -> bool {
    let ya = s
        .preferencias
        .entra_en_el_router
        .iter()
        .any(|h| h == huella);
    if deja && !ya {
        runtime::preferir(s, |p| p.entra_en_el_router.push(huella.to_owned()));
    }
    ya || deja
}

/// Las reglas que harían falta ya las puso la app, en este router y hacia esta dirección.
fn ya_estan(s: &State, que: &Que) -> bool {
    let suyas: Vec<&ReglaPuesta> = las_de(s, que.ip, &que.huella).collect();
    que.sobran == 0
        && que.puertos.iter().all(|p| {
            let de = |vale: fn(&ReglaPuesta) -> bool| {
                suyas
                    .iter()
                    .any(|r| r.mac == que.mac && r.puerto == p.puerto && vale(r))
            };
            (!p.tcp || de(|r| r.tcp)) && (!p.udp || de(|r| r.udp))
        })
}

fn empezar(s: &mut State, que: Que, encargo: undaload_navega::router::Encargo, para: Para) {
    if !puente::entrar_callado(s, encargo) {
        return;
    }
    let veces = match &s.router_solo.ultimo {
        Some(u) if u.que == que => u.veces + 1,
        _ => 1,
    };
    s.router_solo.ultimo = Some(Intento {
        que: que.clone(),
        veces,
        desde: None,
    });
    s.router_solo.ahora = Some(Ahora {
        que,
        para,
        le_toca: false,
        puestas: Vec::new(),
        quitadas: Vec::new(),
    });
    dejarle(s, if para == Para::AlIrse { AL_IRSE } else { TOPE });
}

/// Lo que se le deja desde ahora. Lo que se le hubiera dejado antes ya no cuenta.
fn dejarle(s: &mut State, cuanto: Duration) {
    s.router_solo.vez += 1;
    let (vez, buzon) = (s.router_solo.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        tokio::time::sleep(cuanto).await;
        buzon.enviar(Evento::RouterTarda(vez));
    });
}

/// Ha pasado el tope. Si sigue en ello, se deja; a la persona que lo está mirando, no se le quita de delante.
pub(crate) fn tarda(s: &mut State, vez: u64) {
    if s.router_solo.vez != vez || !dentro(s) {
        return;
    }
    if le_toca_elegir(s) {
        // No la ha elegido: ya se le dijo, y se le puede volver a pedir.
        return dejarlo(s);
    }
    parado(s, Parado::NoAbre);
}

fn dejarlo(s: &mut State) {
    s.router_solo.ahora = None;
    puente::dejar_al_callado(s);
}

/// La persona ha cerrado la ventana cuando ya no podía seguir sola: lo que quedaba lo ha llevado ella.
pub(crate) fn dejado(s: &mut State) {
    let se_va = s
        .router_solo
        .ahora
        .take()
        .is_some_and(|a| a.para == Para::AlIrse);
    if se_va {
        crate::despedida::sin_reglas(s);
    }
}

// ---------------------------------------------------------------------------------------------- la clave

/// Se la pide en un cuadro si lo acaba de pedir ella. Si no, se le dice una vez en cada router, y la pone cuando quiera.
fn pedir_la_clave(s: &mut State, ella: bool, huella: &str, fallo: Option<&'static str>) {
    if ella {
        return claves::pedir_para_entrar(s, fallo);
    }
    let (causa, dice) = if fallo.is_some() {
        (
            "clave-mala",
            t!(
                "Tu router no acepta la clave que guardaste. No la pruebo más, para que no se bloquee"
            ),
        )
    } else {
        (
            "clave",
            t!(
                "Tu router solo deja abrir los puertos desde su página. Con su clave, los abre Undaload"
            ),
        )
    };
    contar_una_vez(s, false, huella, causa, dice, Some(Lleva::ClaveDelRouter));
}

/// Desde el aviso: pone la clave y sigue.
pub(crate) fn poner_la_clave(s: &mut State) {
    s.router_solo
        .con_la_clave
        .get_or_insert(if s.preferencias.abrir_puerto {
            Para::Ella
        } else {
            Para::QuitarElla
        });
    claves::pedir_para_entrar(s, None);
}

/// Ya hay clave: sigue con lo que esperaba.
pub(crate) fn con_clave(s: &mut State) {
    let para = match s.router_solo.con_la_clave.take() {
        Some(p) if p.quita() => Para::QuitarElla,
        _ => Para::Ella,
    };
    // Con otra clave es otro intento.
    s.router_solo.ultimo = None;
    s.router_solo.acaba_de_dejar = !para.quita();
    mirar(s, para);
}

// ---------------------------------------------------------------------------------------------- cómo acaba

pub(crate) fn puesta(s: &mut State, regla: &ReglaPuesta) {
    if let Some(a) = &mut s.router_solo.ahora {
        // Ya ha elegido: sigue sola.
        a.le_toca = false;
        a.puestas.push(regla.sobra().puerto);
    }
}

pub(crate) fn quitada(s: &mut State, cual: Sobra) {
    diario::anotar(
        "router",
        format!("quitada la regla del {}", cual.puerto.dicho()),
    );
    if let Some(a) = &mut s.router_solo.ahora {
        a.quitadas.push(cual.puerto);
    }
}

/// Las reglas están puestas, y se ha mirado si llegan.
pub(crate) fn acabado(s: &mut State, bien: bool) {
    let Some(a) = s.router_solo.ahora.take() else {
        return;
    };
    puente::soltar_al_callado(s);
    claves::ya_ha_entrado(s);
    if a.para == Para::AlIrse {
        return crate::despedida::sin_reglas(s);
    }
    if a.para.quita() {
        return se_han_quitado(s, &a);
    }
    for p in &a.puestas {
        diario::anotar("router", format!("puesta la regla del {}", p.dicho()));
    }
    if a.puestas.is_empty() {
        // Ya estaban: si llegan, no hay nada que contar.
        if !bien && a.que.no_llega {
            contar_una_vez(
                s,
                a.para.ella(),
                &a.que.huella,
                "no-llega",
                t!(
                    "Los puertos están abiertos en tu router y aun así no te encuentran desde fuera"
                ),
                Some(Lleva::Puertos),
            );
        }
        return;
    }
    let cuales = numeros(&a.puestas);
    let texto = if bien {
        tf!("He abierto {cuales} en tu router. Ya te encuentran desde fuera")
    } else {
        tf!("He abierto {cuales} en tu router. Aún no ha entrado nadie")
    };
    poner(s, Tono::Bien, texto, Some(Lleva::DeshacerPuertos));
}

fn se_han_quitado(s: &mut State, a: &Ahora) {
    let quedan: Vec<Puerto> = las_de(s, a.que.ip, &a.que.huella)
        .map(|r| r.sobra().puerto)
        .collect();
    if quedan.is_empty() {
        let texto = tf!("He quitado {} de tu router", numeros(&a.quitadas));
        return poner(s, Tono::Bien, texto, None);
    }
    // No salir en la lista puede ser que ya no esté o que el router la enseñe en otro sitio: no se da por quitada.
    let texto = tf!(
        "No encuentro en tu router lo que abrí: {}. Mira en su página si sigue; se llama Undaload",
        numeros(&quedan)
    );
    contar_una_vez(
        s,
        a.para.ella(),
        &a.que.huella,
        "sin-quitar",
        texto,
        Some(Lleva::Puertos),
    );
}

/// No ha podido seguir. La causa, una vez y en una frase.
pub(crate) fn parado(s: &mut State, por: Parado) {
    let Some(a) = s.router_solo.ahora.take() else {
        return;
    };
    diario::anotar("router", format!("no se ha podido: {por:?}"));
    if a.para == Para::AlIrse {
        puente::dejar_al_callado(s);
        return crate::despedida::sin_reglas(s);
    }
    if por == Parado::Elegir && que_elija(s, &a) {
        s.router_solo.ahora = Some(Ahora { le_toca: true, ..a });
        return dejarle(s, ELIGE);
    }
    puente::soltar_al_callado(s);
    claves::ya_ha_entrado(s);
    let huella = a.que.huella.clone();
    // Lo que puede ser del momento se vuelve a intentar solo, cada vez más tarde. Lo demás, cuando cambie algo.
    if matches!(por, Parado::NoAbre | Parado::SinGuardar | Parado::Caduca)
        && let Some(u) = &mut s.router_solo.ultimo
    {
        u.desde = ESPERAS.get(u.veces - 1).map(|e| Instant::now() + *e);
    }
    let (causa, dice) = match por {
        Parado::Clave => {
            s.router_solo.con_la_clave = Some(a.para);
            let fallo = t!("El router no ha aceptado esa clave");
            return pedir_la_clave(s, a.para.ella(), &huella, Some(fallo));
        }
        // Ya sigue ella.
        Parado::SigueElla => return,
        Parado::Ocupado(p) => (
            "ocupado",
            tf!("El puerto {} ya lo usa otro aparato de tu casa", p.puerto),
        ),
        // Ya se le dijo, y no lo eligió.
        Parado::Elegir => return,
        Parado::SinGuardar => (
            "sin-guardar",
            t!("Tu router no ha guardado las reglas").to_owned(),
        ),
        Parado::Pregunta => (
            "pregunta",
            t!("Tu router pregunta algo que tienes que contestar tú").to_owned(),
        ),
        Parado::Perdida => (
            "perdida",
            t!("No reconozco la página de tu router").to_owned(),
        ),
        Parado::Caduca => (
            "caduca",
            t!("Tu router cierra la sesión antes de que dé tiempo a acabar").to_owned(),
        ),
        Parado::NoAbre => (
            "no-abre",
            t!("La página de tu router no contesta").to_owned(),
        ),
    };
    contar_una_vez(s, a.para.ella(), &huella, causa, dice, Some(Lleva::Puertos));
}

/// En esa lista solo ella sabe cuál es este Mac. Se le dice una vez, con la página esperando donde está; al elegirlo se
/// recuerda, y sigue sola.
fn que_elija(s: &mut State, a: &Ahora) -> bool {
    contar_una_vez(
        s,
        a.para.ella(),
        &a.que.huella,
        "elegir",
        t!("En la lista de tu router no sé cuál es este Mac. Elígelo una vez y me acuerdo"),
        Some(Lleva::ElegirEnElRouter),
    )
}

/// Los puertos que se están poniendo.
pub(crate) fn puertos_de_ahora(s: &State) -> Option<Vec<Puerto>> {
    let a = s.router_solo.ahora.as_ref()?;
    (!a.para.quita()).then(|| a.que.puertos.clone())
}

/// Alguno lo tenía otro aparato, y aquí se usa otro: se sigue con el nuevo, y cuenta como el mismo intento.
pub(crate) fn cambian_de_puerto(s: &mut State, cambian: &[(u16, u16)]) {
    let solo = &mut s.router_solo;
    let suyos = [
        solo.ahora.as_mut().map(|a| &mut a.que),
        solo.ultimo.as_mut().map(|u| &mut u.que),
    ];
    for p in suyos.into_iter().flatten().flat_map(|q| &mut q.puertos) {
        if let Some((_, nuevo)) = cambian.iter().find(|(viejo, _)| *viejo == p.puerto) {
            p.puerto = *nuevo;
        }
    }
}

/// Más allá del router: entrar en él no lo arregla.
fn contar_lo_de_delante(s: &mut State, delante: Delante, huella: &str) {
    let (causa, dice) = match delante {
        Delante::IpCompartida => (
            "cgnat",
            t!(
                "Tu operador comparte tu dirección con otros clientes, y nadie puede llegar a este Mac desde fuera"
            ),
        ),
        Delante::OtroRouter => (
            "dos-routers",
            t!("Hay dos routers seguidos, y el primero no deja llegar a este Mac desde fuera"),
        ),
        Delante::SinRouter | Delante::PorOtroLado | Delante::SinPermiso => return,
    };
    contar_una_vez(s, false, huella, causa, dice, Some(Lleva::Puertos));
}

/// Se dice una vez en cada router. A quien lo acaba de pedir se le dice siempre. Dice si se ha dicho.
fn contar_una_vez(
    s: &mut State,
    ella: bool,
    huella: &str,
    causa: &str,
    dice: impl Into<String>,
    lleva: Option<Lleva>,
) -> bool {
    let clave = format!("{causa} {huella}");
    let ya = s.preferencias.dicho_del_router.contains(&clave);
    if !ya {
        runtime::preferir(s, |p| {
            p.dicho_del_router.push(clave);
            let sobran = p.dicho_del_router.len().saturating_sub(DICHOS);
            p.dicho_del_router.drain(..sobran);
        });
    }
    if ella || !ya {
        // «No se pudieron abrir», a secas, le taparía lo que sí dice por qué y cómo se arregla.
        let a_secas =
            |a: &Aviso| a.lleva.is_none() && a.texto == t!("No se pudieron abrir los puertos");
        if s.aviso.as_ref().is_some_and(a_secas) {
            s.aviso = None;
        }
        // No ha fallado nada: se sigue bajando y compartiendo.
        poner(s, Tono::Ojo, dice.into(), lleva);
    }
    ella || !ya
}

fn poner(s: &mut State, tono: Tono, texto: String, lleva: Option<Lleva>) {
    s.poner_aviso(Aviso {
        texto,
        detalle: String::new(),
        tono,
        hasta: None,
        lleva,
    });
}

/// «36940», «36940 y 24662».
#[must_use]
pub fn numeros(puertos: &[Puerto]) -> String {
    let mut suyos: Vec<u16> = puertos.iter().map(|p| p.puerto).collect();
    suyos.sort_unstable();
    suyos.dedup();
    let suyos: Vec<String> = suyos.iter().map(u16::to_string).collect();
    match suyos.split_last() {
        Some((ultimo, antes)) if !antes.is_empty() => {
            tf!("{} y {ultimo}", antes.join(", "))
        }
        Some((unico, _)) => unico.clone(),
        None => String::new(),
    }
}

/// Las reglas de la app en la página del router de esta red. Nada si no se sabe en cuál se está.
#[must_use]
pub fn puestas_aqui(s: &State) -> Vec<Puerto> {
    let Some((ip, huella)) = &s.router_solo.aqui else {
        return Vec::new();
    };
    las_de(s, *ip, huella).map(|r| r.sobra().puerto).collect()
}

// ------------------------------------------------------------------------------------- de ejemplo, para las escenas

fn casa() -> (Ipv4Addr, String) {
    (Ipv4Addr::new(192, 168, 1, 1), "casa".to_owned())
}

/// Entrando a abrirlos, o a quitarlos.
pub(crate) fn de_ejemplo(s: &mut State, quitar: bool) {
    let (ip, huella) = casa();
    s.router_solo.ahora = Some(Ahora {
        que: Que {
            ip,
            huella,
            mac: Ipv4Addr::new(192, 168, 1, 50),
            puertos: Vec::new(),
            sobran: 0,
            no_llega: false,
        },
        para: if quitar { Para::QuitarElla } else { Para::Ella },
        le_toca: false,
        puestas: Vec::new(),
        quitadas: Vec::new(),
    });
}

/// Las reglas ya están en la página del router.
pub(crate) fn puestas_de_ejemplo(s: &mut State) {
    let (router, huella) = casa();
    s.router_solo.aqui = Some((router, huella.clone()));
    s.preferencias.reglas_del_router = vec![ReglaPuesta {
        router,
        huella,
        mac: Ipv4Addr::new(192, 168, 1, 50),
        puerto: 36_940,
        tcp: true,
        udp: true,
    }];
}

/// Lo que se cuenta al acabar.
pub(crate) fn acaba_de_ejemplo(s: &mut State) {
    de_ejemplo(s, false);
    if let Some(a) = &mut s.router_solo.ahora {
        a.puestas = vec![Puerto {
            puerto: 36_940,
            tcp: true,
            udp: true,
        }];
    }
    acabado(s, true);
}

/// No ha reconocido la página.
pub(crate) fn falla_de_ejemplo(s: &mut State) {
    de_ejemplo(s, false);
    parado(s, Parado::Perdida);
}

/// Espera a que elija este Mac.
pub(crate) fn elige_de_ejemplo(s: &mut State) {
    de_ejemplo(s, false);
    parado(s, Parado::Elegir);
}

#[cfg(test)]
mod tests;
