//! Lo que lleva hablado: cuánto ocupa, cuándo se resume y qué se le cuenta de cómo está la app.
//!
//! Lo que ya ha leído el servidor no se cambia: solo se añade detrás. Aligerar o resumir obliga a leer otra vez lo que queda, y por eso se
//! hace pocas veces, con la charla quieta, y se le hace leer en ese momento: lo siguiente que ella escriba no lo espera.

use std::time::Duration;

use undaload_brain::agente::aprender::Abierta;
use undaload_brain::agente::cerebro::{Cerebro, Dicho};
use undaload_brain::agente::compactar;
use undaload_brain::eleccion::LIGERA;

use super::{Noticia, manos, recuerdos};
use crate::agente;
use crate::runtime::Evento;
use crate::state::State;

/// Una tarea que lee mucho puede pasar de donde conviene resumir, y llegar hasta esta parte de lo que admite el modelo.
const TOPE: f32 = 0.92;
/// Y como mucho hasta aquí: más allá no se ha probado que encuentre lo del principio.
const A_MITAD: usize = 400_000;
/// Por debajo de esto, que escriba despacio no es por la charla.
const PESA: usize = 60_000;
/// Lo que ocupan las respuestas viejas de las herramientas para que quitarlas compense, en tokens.
const SOBRAN: usize = 6_000;
/// Las últimas preguntas que se quedan con todo lo que se leyó para contestarlas.
const ENTERAS: usize = 2;
/// Lo que lleva callada cuando se aligera.
const CALLADA: Duration = Duration::from_secs(20);
/// Si el modelo está con otro, cada cuánto se mira y cuántas veces.
const LUEGO: Duration = Duration::from_secs(5);
const VECES: usize = 24;
/// Letras de cada token mientras no se ha medido con el modelo que hay.
const LETRAS: f32 = 3.0;
/// En una sola petición muy larga, lo último que no se aligera.
const RECIENTES: usize = 12;

/// Antes de lo que dice va lo que haya cambiado sin que ella lo diga: lo de Descargas, lo que se está haciendo y si han pasado horas. Si
/// nada ha cambiado no va nada, que delante de su frase parece parte de ella.
pub(super) fn anotar_lo_que_hay(s: &mut State) {
    /// Desde aquí la hora del principio ya no sirve.
    const HAN_PASADO: i64 = 3;
    let (dia, hora) = que_dia_es();
    let mut notas = Vec::new();
    if s.directo.empezo.0.is_empty() {
        s.directo.empezo = (dia, hora);
    } else if hora - s.directo.empezo.1 >= HAN_PASADO {
        // Las órdenes no se tocan: se le cuenta detrás.
        notas.push(format!("It is now {dia}."));
        s.directo.empezo.1 = hora;
    }
    let mut hay = manos::lo_que_hay_en_descargas(s);
    if agente::espera_permiso(s) {
        hay.push_str("\nThe app's other tools are waiting for a yes or a no on their screen.");
    } else if agente::ocupada(s).is_some() {
        hay.push_str("\nThe app's other tools are working on something they asked before.");
    }
    for (id, _) in &s.directo.haciendo {
        hay.push_str(&format!("\n{id} is still going."));
    }
    let nada = s.directo.anotado.is_empty() && hay == manos::NADA_EN_DESCARGAS;
    if !nada && s.directo.anotado != hay {
        s.directo.anotado.clone_from(&hay);
        notas.push(hay);
    }
    if !notas.is_empty() {
        s.directo.dichos.push(Dicho::App(notas.join("\n")));
    }
}

/// «Friday, 2026-12-25, 21:00 or so», y las horas que han pasado desde 1970.
pub(super) fn que_dia_es() -> (String, i64) {
    que_dia_era(crate::consultor::ahora())
}

/// Lo mismo, de unos segundos Unix.
pub(super) fn que_dia_era(unix: i64) -> (String, i64) {
    const DIAS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const UN_DIA: i64 = 86_400;
    let aqui = undaload_sistema::calendario::en_la_hora_de_aqui(unix);
    let dias = aqui.div_euclid(UN_DIA);
    let (año, mes, dia) = undaload_sistema::calendario::fecha(dias);
    let hora = aqui.rem_euclid(UN_DIA) / 3_600;
    let semana = DIAS[usize::try_from(dias.rem_euclid(7)).unwrap_or_default()];
    let dice = format!("{semana}, {año}-{mes:02}-{dia:02}, {hora:02}:00 or so");
    (dice, aqui.div_euclid(3_600))
}

/// Tokens que ocupa lo hablado, con las órdenes y las herramientas si el servidor los ha contado.
fn ocupa(s: &State) -> usize {
    let letras = compactar::letras(&s.directo.dichos) as f32;
    let tokens = match s.directo.mandado {
        // Desde lo último que contó, lo que se ha añadido o quitado.
        (antes, Some(contados)) => contados as f32 + (letras - antes as f32) / LETRAS,
        _ => letras / LETRAS,
    };
    tokens.max(0.0) as usize
}

pub(super) fn pasa_de(s: &State, tope: Option<usize>) -> bool {
    // Sin saber cuánto admite no se resume antes de tiempo: se hace sitio cuando lo dice él.
    tope.is_some_and(|t| ocupa(s) > t)
}

/// ¿Es momento de resumir? Cuando ya ocupa lo que conviene en este Mac o, si no lo ha elegido ella, cuando escribe despacio y es por lo
/// larga que va.
fn toca_resumir(s: &State) -> bool {
    let Some(tope) = agente::resumir_en(s) else {
        return false;
    };
    let ocupa = ocupa(s);
    let despacio = s.directo.por_segundo.is_some_and(|v| f64::from(v) < LIGERA);
    let pesa = s.preferencias.resume_asistente == 0 && despacio && ocupa > PESA.max(tope / 2);
    ocupa > tope || pesa
}

/// Letras que se dejan enteras al resumir: la cuarta parte de donde conviene hacerlo.
fn se_queda(s: &State) -> usize {
    agente::resumir_en(s).map_or_else(
        || compactar::letras(&s.directo.dichos) / 3,
        |t| (t as f32 * LETRAS / 4.0) as usize,
    )
}

/// Ya no cabe: se aligera lo que contestaron las herramientas y, si no basta, de lo más viejo quedan solo las palabras de ella. Si lo ha
/// dicho el modelo, se hace todo de una vez.
pub(super) fn hacer_sitio(s: &mut State, lo_dice_el: bool) {
    let conviene = agente::resumir_en(s);
    let dichos = &mut s.directo.dichos;
    let ultima = dichos.iter().rposition(|d| matches!(d, Dicho::Persona(_)));
    compactar::aligerar(dichos, ultima.unwrap_or(0));
    if (lo_dice_el || pasa_de(s, conviene))
        && let Some(n) = compactar::corte(&s.directo.dichos, se_queda(s))
    {
        let dice = compactar::con_sus_palabras("(not summed up)", &s.directo.dichos[..n]);
        poner_resumen(s, n, dice);
        s.directo.repasa = true;
    }
    // De una sola petición muy larga, lo primero que leyó.
    if lo_dice_el || pasa_de(s, conviene) {
        let recientes = s.directo.dichos.len().saturating_sub(RECIENTES);
        compactar::aligerar(&mut s.directo.dichos, recientes);
    }
}

pub(super) fn poner_resumen(s: &mut State, hasta: usize, resumen: String) {
    s.directo.dichos.splice(..hasta, [Dicho::App(resumen)]);
    if let Some((_, hilo)) = s.directo.resume.take() {
        hilo.abort();
    }
}

/// Vuelve a escribir: lo que se estuviera adelantando se deja, que el modelo es para ella. Lo que no se ha resumido se resume luego. El
/// resumen de una de otro día es corto, y sigue.
pub(super) fn dejar(s: &mut State) {
    if let Some(hilo) = s.directo.adelanta.take() {
        hilo.abort();
    }
    s.directo.cambiada = false;
    if let Some((_, hilo)) = s.directo.resume.take_if(|(n, _)| *n > 1) {
        hilo.abort();
    }
}

/// La charla tal como la tiene leída el servidor.
fn lo_leido(s: &mut State) -> Vec<Dicho> {
    let mut dichos = s.directo.dichos.clone();
    let sabe = crate::apuntes::en_esta_charla(s).and_then(|_| recuerdos::ya_se_sabe(s));
    if let Some(sabe) = sabe.filter(|t| !t.is_empty()) {
        dichos.insert(0, Dicho::App(sabe));
    }
    dichos
}

/// La que el modelo tiene leída, para pedirle algo al final sin que lea nada más. Nada, si aún no ha contestado o si lo que tiene leído ya
/// no vale.
pub(super) fn abierta(s: &mut State) -> Option<Abierta> {
    if s.directo.otra_vez || !super::ha_contestado_ya(s) {
        return None;
    }
    let dichos = lo_leido(s);
    let (ordenes, con) = super::como_se_le_habla(s);
    Some(Abierta {
        ordenes,
        con,
        dichos,
    })
}

/// Que lea ya lo que ha cambiado, en cuanto esté libre.
pub(super) fn leer_ya(s: &mut State) {
    if s.pensando || s.directo.va.is_some() {
        return;
    }
    let Some(cerebro) = agente::cerebro(s) else {
        return;
    };
    s.directo.cambiada = true;
    let (propio, dichos) = (s.entorno.modelos().0, lo_leido(s));
    let (ordenes, con) = super::como_se_le_habla(s);
    let hilo = s.entorno.lanzar_cortable(async move {
        if let Some(propio) = propio {
            let mut veces = 0;
            while !propio.libre().await {
                veces += 1;
                if veces == VECES {
                    return;
                }
                tokio::time::sleep(LUEGO).await;
            }
        }
        // Si no puede, lo leerá al preguntarle.
        let _ = cerebro.leer(&ordenes, &dichos, con).await;
    });
    if let Some(antes) = s.directo.adelanta.replace(hilo) {
        antes.abort();
    }
}

/// Lo que se puede quitar de lo que contestaron las herramientas: hasta qué puesto. Nada, si no compensa leer otra vez lo demás.
fn lo_viejo(s: &State) -> Option<usize> {
    let dichos = &s.directo.dichos;
    let suyas = dichos.iter().enumerate().rev();
    let mut suyas = suyas.filter(|(_, d)| matches!(d, Dicho::Persona(_)));
    let (hasta, _) = suyas.nth(ENTERAS - 1)?;
    let sobran = (compactar::sobra(dichos, hasta) as f32 / LETRAS) as usize;
    (sobran >= SOBRAN.max(ocupa(s) / 5)).then_some(hasta)
}

/// Ha acabado de contestar: si se queda callada un rato, se aligera lo viejo.
pub(super) fn al_quedarse_quieta(s: &mut State) {
    if s.directo.resume.is_some() || lo_viejo(s).is_none() {
        return;
    }
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    s.directo.adelanta = Some(s.entorno.lanzar_cortable(async move {
        tokio::time::sleep(CALLADA).await;
        buzon.enviar(Evento::Directo(vez, Box::new(Noticia::Aligera)));
    }));
}

/// Lo primero que se quita, y pronto, es lo que contestaron las herramientas hace rato: se puede volver a pedir.
pub(super) fn aligerar_lo_viejo(s: &mut State) {
    if s.pensando || s.directo.va.is_some() || s.directo.resume.is_some() {
        return;
    }
    if !s.borrador.text.trim().is_empty() {
        // Está escribiendo: no es momento de que el modelo lea otra cosa.
        return al_quedarse_quieta(s);
    }
    if let Some(hasta) = lo_viejo(s)
        && compactar::aligerar(&mut s.directo.dichos, hasta)
    {
        leer_ya(s);
    }
}

/// Con la charla quieta y mucho leído, resume lo viejo, al acabar una tarea y no a mitad. Si se escribe entretanto, se deja para luego.
pub(super) fn resumir_si_conviene(s: &mut State) {
    if s.directo.resume.is_some() {
        return;
    }
    // Al volver a abrir una de otro día, lo viejo entró solo con las palabras de ella.
    let de_otro_dia = std::mem::take(&mut s.directo.de_otro_dia);
    let (n, viejos, leido) = if !de_otro_dia.is_empty() {
        (1, de_otro_dia, None)
    } else if toca_resumir(s) {
        let Some(n) = compactar::corte(&s.directo.dichos, se_queda(s)) else {
            return;
        };
        let suya = s.directo.dichos[n..].iter().find_map(|d| match d {
            Dicho::Persona(t) => Some(t.clone()),
            _ => None,
        });
        let (ordenes, con) = super::como_se_le_habla(s);
        let leido = (ordenes, con, lo_leido(s), suya.unwrap_or_default());
        (n, s.directo.dichos[..n].to_vec(), Some(leido))
    } else {
        return;
    };
    let Some(cerebro) = agente::cerebro(s) else {
        return;
    };
    let buzon = s.entorno.buzon();
    let hilo = s.entorno.lanzar_cortable(async move {
        let resumen = match leido {
            Some((ordenes, con, leido, hasta)) => {
                compactar::resumir_en_la_charla(&cerebro, &ordenes, con, leido, &viejos, &hasta)
                    .await
            }
            None => compactar::resumir(&cerebro, &viejos).await,
        };
        buzon.enviar(Evento::Directo(0, Box::new(Noticia::Resumen(n, resumen))));
    });
    s.directo.resume = Some((n, hilo));
}

/// Antes de preguntar: si se acerca a lo que admite el modelo, se hace sitio.
pub(super) fn si_no_cabe(s: &mut State) {
    let tope = agente::contexto(s).map(|n| ((n as f32 * TOPE) as usize).min(A_MITAD));
    if pasa_de(s, tope) {
        hacer_sitio(s, false);
    }
}

#[cfg(test)]
mod pruebas {
    use std::sync::{Arc, Mutex};

    use undaload_brain::agente::cerebro::{Con, Contesta};

    use super::*;

    fn vuelta(letras: usize) -> Dicho {
        Dicho::Vuelta {
            id: "x".to_owned(),
            texto: format!("Filas:\n{}", "x".repeat(letras)),
        }
    }

    /// Una charla de tantas preguntas, con lo que se leyó para cada una.
    fn charla(preguntas: usize, letras: usize) -> State {
        let mut s = State {
            va_directo: true,
            ..State::default()
        };
        for n in 0..preguntas {
            s.directo.dichos.extend([
                Dicho::Persona(format!("pregunta {n}")),
                vuelta(letras),
                Dicho::Asistente {
                    texto: format!("respuesta {n}"),
                    llamadas: Vec::new(),
                },
            ]);
        }
        s
    }

    /// Lo decide lo que ocupa o lo despacio que escribe, lo que llegue antes. Si ella ha elegido, lo que ha elegido.
    #[test]
    fn se_resume_por_larga_o_por_lenta() {
        let mut s = charla(1, 10);
        s.agente.contexto = Some(300_000);
        let mut con = |ocupa: u32, por_segundo, elegido| {
            s.directo.mandado = (compactar::letras(&s.directo.dichos), Some(ocupa));
            s.directo.por_segundo = por_segundo;
            s.preferencias.resume_asistente = elegido;
            toca_resumir(&s)
        };
        assert!(!con(150_000, Some(70), 0));
        assert!(con(211_000, Some(70), 0), "pasa de 210.000");
        assert!(con(150_000, Some(33), 0), "va lenta por larga");
        assert!(!con(50_000, Some(33), 0), "así de corta no es por eso");
        assert!(!con(150_000, None, 0), "no se sabe");
        assert!(!con(150_000, Some(33), 400_000), "la quiere entera");
    }

    /// Lo primero que se quita es lo que contestaron las herramientas hace rato, y solo si compensa. Lo dicho no se toca, y el modelo lee
    /// en el momento lo que queda.
    #[test]
    fn lo_viejo_de_las_herramientas_se_quita_pronto_y_se_lee_ya() {
        let mut s = charla(6, 200);
        assert_eq!(lo_viejo(&s), None, "por tan poco no");
        s = charla(6, 9_000);
        assert_eq!(lo_viejo(&s), Some(12), "las dos últimas se quedan");
        aligerar_lo_viejo(&mut s);
        let largas = s.directo.dichos.iter().filter(|d| d.largo() > 9_000);
        assert_eq!(largas.count(), 2);
        assert!(
            s.directo
                .dichos
                .contains(&Dicho::Persona("pregunta 0".to_owned()))
        );
        assert_eq!(lo_viejo(&s), None, "ya no queda nada que quitar");
        // Mientras escribe, se espera.
        let mut s = charla(6, 9_000);
        s.borrador = rune::TextEdit::new("y otra co");
        aligerar_lo_viejo(&mut s);
        assert_eq!(lo_viejo(&s), Some(12));
    }

    /// Se le pide al final de la charla, con sus órdenes y sus herramientas: es lo que ya tiene leído.
    #[test]
    fn el_resumen_se_pide_en_la_misma_charla_y_escribir_lo_deja() {
        let oido: Arc<Mutex<Vec<(usize, bool)>>> = Arc::default();
        let suyo = oido.clone();
        let mut s = charla(8, 3_000);
        s.agente.contexto = Some(6_000);
        crate::agente::pruebas::poner_a(&mut s, move |_, dichos, con| {
            let directo = matches!(con, Con::Directo(_));
            suyo.lock().expect("oído").push((dichos.len(), directo));
            Contesta {
                texto: "Quiere una comedia.".to_owned(),
                ..Contesta::default()
            }
        });
        let son = s.directo.dichos.len();
        resumir_si_conviene(&mut s);
        assert!(s.directo.resume.is_some());
        let fin = std::time::Instant::now() + Duration::from_secs(10);
        while s.directo.resume.is_some() && std::time::Instant::now() < fin {
            crate::runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            compactar::resumida(&s.directo.dichos),
            "{:?}",
            s.directo.dichos.first()
        );
        assert_eq!(oido.lock().expect("oído")[0], (son + 1, true));

        let mut s = charla(8, 3_000);
        s.agente.contexto = Some(6_000);
        crate::agente::pruebas::poner_a(&mut s, |_, _, _| Contesta::default());
        resumir_si_conviene(&mut s);
        dejar(&mut s);
        assert!(s.directo.resume.is_none() && s.directo.dichos.len() == son);
    }
}
