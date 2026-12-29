//! El modelo que ya sirve otro programa en este Mac. Antes de bajar el de Undaload se mira si hay uno tan bueno como él, y entonces se usa
//! ese sin preguntar; los demás quedan en Ajustes. Si se apaga el que puso la app, vuelve al suyo; si lo eligió la persona, se dice y se
//! dan las dos salidas.
//!
//! Es de ese programa: ni se le cambian los ajustes, ni se le manda soltar el que tenga, ni se le pide otro mientras lo
//! está usando alguien.

use std::time::{Duration, Instant};

use undaload_brain::ajenos::{self, Sirve};

use crate::calidad;
use crate::formato;
use crate::modelo::{Modelo, MotorCompatible, detectar_motores_compatibles};
use crate::runtime::{self, Evento};
use crate::state::{Pantalla, State, Tono};

/// Lo que se ha visto vale este rato: el otro programa se puede abrir o cerrar.
const VALE: Duration = Duration::from_secs(60);
const VALE_DETRAS: Duration = Duration::from_secs(15 * 60);
/// Miradas seguidas sin respuesta para darlo por ido.
const AUSENCIAS: u8 = 2;
/// Con los que se ha medido Undine, por orden. De los demás no se sabe cómo aciertan.
const MEDIDOS: [&str; 2] = ["qwen4-35b-a3b-uncensored", "muse-glimmer"];

/// Uno de los que hay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallado {
    /// Dirección de quien lo sirve, acabada en `/v1`.
    pub base: String,
    /// Como hay que pedírselo.
    pub modelo: String,
    /// Como se le dice a la persona.
    pub nombre: String,
    /// Si sabe buscar y descargar, que es usar herramientas.
    pub sirve: Sirve,
    /// Se le puede preguntar sin quitarle el sitio a nadie.
    a_mano: bool,
}

impl Hallado {
    /// Para las capturas.
    pub(crate) fn en(base: &str, modelo: &str, nombre: &str, sirve: Sirve) -> Self {
        Self {
            base: base.to_owned(),
            modelo: modelo.to_owned(),
            nombre: nombre.to_owned(),
            sirve,
            a_mano: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mirada {
    #[default]
    SinMirar,
    Mirando,
    Vista(Instant),
}

/// Lo que se sabe de los modelos de otros programas.
#[derive(Clone, Debug, Default)]
pub struct YaHay {
    mirada: Mirada,
    vez: u64,
    /// Los que valen para conversar, el mejor delante.
    pub hallados: Vec<Hallado>,
    /// El que eligió la persona no contesta.
    pub callado: bool,
    /// Miradas seguidas sin que conteste el que puso la app.
    ausencias: u8,
    /// Lo que ocupa lo que se quedó a medias del de Undaload, en bytes.
    pub a_medias: u64,
}

/// Todos los que hay, el que conviene delante: el nuestro, si alguien lo sirve ya; el que está cargado; y los que se han
/// medido con Undine. El mismo modelo en dos sitios sale una vez.
fn ordenar(motores: Vec<MotorCompatible>) -> Vec<Hallado> {
    let puesto = |modelo: &str| {
        let suyo = MEDIDOS.iter().position(|m| modelo.contains(m));
        suyo.unwrap_or(MEDIDOS.len())
    };
    let mut todos: Vec<(bool, Hallado)> = Vec::new();
    for motor in motores {
        for m in motor.modelos {
            let a_mano = !motor.ocupado && (m.cargado || !motor.con_uno);
            let hallado = Hallado {
                base: motor.base.clone(),
                nombre: m.nombre,
                modelo: m.id,
                sirve: Sirve::SinMirar,
                a_mano,
            };
            match todos.iter_mut().find(|(_, h)| h.modelo == hallado.modelo) {
                Some(otro) if m.cargado && !otro.0 => *otro = (true, hallado),
                Some(_) => {}
                None => todos.push((m.cargado, hallado)),
            }
        }
    }
    todos.sort_by_key(|(cargado, h)| (!cargado, puesto(&h.modelo)));
    todos.into_iter().map(|(_, h)| h).collect()
}

/// ¿Es tan bueno como el que bajaría la app? El Qwen4 con la compresión de ISTA y tres bits o más, o Muse Glimmer 1.5. Del que no dice su
/// compresión no se sabe, así que no.
fn vale_como_el_nuestro(id: &str) -> bool {
    let id = id.to_lowercase();
    let bits = |id: &str| {
        id.split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|t| t.strip_prefix("iq").or_else(|| t.strip_prefix('q')))
            .filter_map(|t| t.chars().next()?.to_digit(10))
            .next()
    };
    id.contains("muse-glimmer-1.5")
        || id.contains("qwen4-35b-a3b") && id.contains("gsq") && bits(&id).is_some_and(|b| b >= 3)
}

/// El que se usa en vez de bajar el de Undaload: vale lo mismo y ya se ha visto que sabe usar herramientas.
fn el_que_vale(s: &State) -> Option<&Hallado> {
    s.ya_hay
        .hallados
        .iter()
        .find(|h| h.sirve == Sirve::Si && vale_como_el_nuestro(&h.modelo))
}

/// El de Undaload no está, o aquí no puede ir.
fn falta_el_nuestro(s: &State) -> bool {
    matches!(
        s.modelo,
        Modelo::Falta(_) | Modelo::FaltaLigera(_) | Modelo::Impedido(_)
    )
}

/// No se baja nada todavía: no se ha acabado de mirar si ya hay uno que valga.
pub(crate) fn espera(s: &State) -> bool {
    if s.preferencias.asistente_propio {
        return false;
    }
    let por_ver = |h: &Hallado| {
        h.a_mano
            && matches!(h.sirve, Sirve::SinMirar | Sirve::Mirando)
            && vale_como_el_nuestro(&h.modelo)
    };
    match s.ya_hay.mirada {
        Mirada::Vista(_) => s.ya_hay.hallados.iter().any(por_ver),
        Mirada::SinMirar | Mirada::Mirando => true,
    }
}

/// Al abrir la app y cada rato. Sin el nuestro, mira si hay otro; con uno de otro programa, si sigue ahí. Si lo eligió la persona, solo al
/// abrir el asistente.
pub(crate) fn al_entrar(s: &mut State) {
    let suyo = s.asistente.motor_elegido && !s.preferencias.motor_por_la_app;
    if suyo && s.pantalla != Pantalla::Asistente {
        return;
    }
    let reciente = match s.ya_hay.mirada {
        Mirada::Mirando => true,
        // Buscar otro puede hacer que su programa cargue un modelo: por detrás, de tarde en tarde.
        Mirada::Vista(cuando) => {
            let a_la_vista = s.pantalla == Pantalla::Asistente || s.asistente.motor_elegido;
            cuando.elapsed() < if a_la_vista { VALE } else { VALE_DETRAS }
        }
        Mirada::SinMirar => false,
    };
    if reciente {
        return;
    }
    if s.asistente.motor_elegido {
        ver_si_sigue(s);
    } else if falta_el_nuestro(s) && !s.preferencias.asistente_propio {
        buscar(s);
    }
}

fn buscar(s: &mut State) {
    // Las pruebas y las capturas no preguntan nada a los programas de quien las pasa.
    if s.entorno.mudo {
        s.ya_hay.mirada = Mirada::Vista(Instant::now());
        return;
    }
    s.ya_hay.vez += 1;
    s.ya_hay.mirada = Mirada::Mirando;
    let (vez, buzon) = (s.ya_hay.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let hay = ordenar(detectar_motores_compatibles().await);
        buzon.enviar(Evento::YaHay(vez, hay.clone()));
        let Ok(cliente) = undaload_engines::salida::a_este_mac() else {
            return;
        };
        for (n, h) in hay.iter().enumerate() {
            // Con otro cargado, preguntarle a este se lo quitaría a quien lo esté usando. Y a los que no se van a usar, ni eso.
            if !h.a_mano || !vale_como_el_nuestro(&h.modelo) {
                continue;
            }
            buzon.enviar(Evento::YaHaySirve(vez, n, Sirve::Mirando));
            let sirve = ajenos::usa_herramientas(&cliente, &h.base, &h.modelo).await;
            buzon.enviar(Evento::YaHaySirve(vez, n, sirve));
            if sirve == Sirve::Si {
                break;
            }
        }
    });
}

/// Ha llegado lo que hay.
pub(crate) fn recibir(s: &mut State, vez: u64, hallados: Vec<Hallado>) {
    if vez != s.ya_hay.vez {
        return;
    }
    s.ya_hay.hallados = hallados;
    s.ya_hay.mirada = Mirada::Vista(Instant::now());
    // Sin ninguno, se sigue como siempre.
    runtime::al_entrar(s);
}

/// Se sabe algo más de uno.
pub(crate) fn recibir_si_sirve(s: &mut State, vez: u64, cual: usize, sirve: Sirve) {
    if vez != s.ya_hay.vez {
        return;
    }
    if let Some(h) = s.ya_hay.hallados.get_mut(cual) {
        h.sirve = sirve;
    }
    if !s.preferencias.asistente_propio && falta_el_nuestro(s) && !s.asistente.motor_elegido {
        usar_el_que_vale(s);
    }
    runtime::al_entrar(s);
}

/// Hay uno tan bueno como el nuestro: se usa, y se dice una vez.
fn usar_el_que_vale(s: &mut State) {
    let Some(h) = el_que_vale(s).cloned() else {
        return;
    };
    calidad::elegir_motor_detectado(s, h.base, h.modelo);
    if s.asistente.motor_elegido {
        runtime::preferir(s, |p| p.motor_por_la_app = true);
        s.avisar(
            Tono::Bien,
            tf!(
                "Undine usa {}, que ya tenías en este Mac: no hay que descargar otro. Se cambia en Ajustes",
                h.nombre
            ),
        );
        // Lo que se le pidió antes de tenerlo no hay que escribirlo otra vez.
        runtime::repreguntar(s);
    }
}

/// Ya hay otro elegido: lo que se estuviera bajando se para, y se mira cuánto ha quedado.
pub(crate) fn al_elegir_otro(s: &mut State) {
    runtime::preferir(s, |p| {
        p.asistente_propio = false;
        p.motor_por_la_app = false;
    });
    s.ya_hay.callado = false;
    s.ya_hay.ausencias = 0;
    if let Some(tarea) = s.instalacion.take() {
        tarea.abort();
        s.modelo = Modelo::Desconocido;
        s.entorno.pulso.notify_one();
    }
    medir_lo_de_a_medias(s);
}

/// Cuánto ocupa lo que se quedó a medias del de Undaload.
pub(crate) fn medir_lo_de_a_medias(s: &State) {
    let Some(propio) = s.entorno.modelo_propio() else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mide = tokio::task::spawn_blocking(move || propio.ocupa_lo_de_a_medias());
        if let Ok(bytes) = mide.await {
            buzon.enviar(Evento::AMedias(bytes));
        }
    });
}

/// Lo que se puede quitar ahora mismo. Nada si se está bajando o no se ha elegido otro.
pub(crate) fn se_puede_quitar(s: &State) -> Option<u64> {
    let bytes = s.ya_hay.a_medias;
    (s.asistente.motor_elegido && s.instalacion.is_none() && bytes > 0).then_some(bytes)
}

pub(crate) fn quitar_lo_de_a_medias(s: &mut State) {
    let (Some(bytes), Some(propio)) = (se_puede_quitar(s), s.entorno.modelo_propio()) else {
        return;
    };
    s.ya_hay.a_medias = 0;
    s.avisar(
        Tono::Bien,
        tf!("Quitado: {} libres", formato::tamano(bytes)),
    );
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let quita = tokio::task::spawn_blocking(move || propio.quitar_lo_de_a_medias());
        if let Ok(Err(motivo)) = quita.await {
            buzon.enviar(Evento::AMediasSigue(motivo));
        }
    });
}

/// Cómo se llama el que ha elegido la persona.
pub(crate) fn nombre_del_elegido(s: &State) -> String {
    let id = s.asistente.modelo_elegido.as_deref().unwrap_or_default();
    let suyo = s.ya_hay.hallados.iter().find(|h| h.modelo == id);
    suyo.map_or_else(|| ajenos::nombre_legible(id), |h| h.nombre.clone())
}

fn elegido_aqui(s: &State) -> Option<(String, String)> {
    let base = s.asistente.direccion_elegida.clone()?;
    let suyo = s.asistente.motor_elegido && undaload_brain::ocurrente::es_de_este_mac(&base);
    suyo.then_some((base, s.asistente.modelo_elegido.clone()?))
}

/// Pregunta al programa que sirve el elegido si aún lo tiene. Solo a uno de este Mac: el de casa puede estar durmiendo.
pub(crate) fn ver_si_sigue(s: &mut State) {
    let Some((base, modelo)) = elegido_aqui(s).filter(|_| !s.entorno.mudo) else {
        return;
    };
    s.ya_hay.vez += 1;
    s.ya_hay.mirada = Mirada::Mirando;
    let (vez, buzon) = (s.ya_hay.vez, s.entorno.buzon());
    s.entorno.lanzar(async move {
        let suyo = match undaload_engines::salida::a_este_mac() {
            Ok(cliente) => ajenos::preguntar(&cliente, &base).await,
            Err(_) => None,
        };
        let sigue = suyo.is_some_and(|suyo| suyo.modelos.iter().any(|m| m.id == modelo));
        buzon.enviar(Evento::YaHaySigue(vez, sigue));
    });
}

pub(crate) fn recibir_si_sigue(s: &mut State, vez: u64, sigue: bool) {
    if vez != s.ya_hay.vez {
        return;
    }
    s.ya_hay.mirada = Mirada::Vista(Instant::now());
    if sigue && s.ya_hay.callado {
        s.ya_hay.callado = false;
        s.avisar(Tono::Bien, tf!("{} ya contesta", nombre_del_elegido(s)));
        runtime::repreguntar(s);
    }
    s.ya_hay.callado = !sigue;
    s.ya_hay.ausencias = if sigue {
        0
    } else {
        s.ya_hay.ausencias.saturating_add(1)
    };
    // Lo puso la app, así que el cambio también es cosa suya. A la segunda: ese programa puede estar abriéndose.
    if s.preferencias.motor_por_la_app && s.ya_hay.ausencias >= AUSENCIAS {
        let nombre = nombre_del_elegido(s);
        usar_el_de_undaload(s);
        s.avisar(
            Tono::Bien,
            tf!("{nombre} ya no está. Undine vuelve a usar el modelo de Undaload"),
        );
    }
}

/// No se ha podido hablar con el elegido. Lo que se le dice a la persona, si es uno de este Mac.
pub(crate) fn no_contesta(s: &mut State) -> Option<String> {
    elegido_aqui(s)?;
    s.ya_hay.callado = true;
    Some(tf!(
        "{} no contesta. Puede que el programa que lo tiene esté cerrado.",
        nombre_del_elegido(s)
    ))
}

/// Con uno de este Mac elegido y callado, su nombre.
pub(crate) fn callado(s: &State) -> Option<String> {
    (s.ya_hay.callado && elegido_aqui(s).is_some()).then(|| nombre_del_elegido(s))
}

/// Cómo se llama la otra salida, la del modelo de Undaload. Nada si aquí no puede ir o no cabe en el disco.
pub(crate) fn la_otra_salida(s: &State) -> Option<String> {
    match s.modelo {
        Modelo::Falta(bytes) | Modelo::FaltaLigera(bytes) => {
            let cabe = s.disco.is_none_or(|(libre, _)| libre >= bytes);
            cabe.then(|| tf!("Descargar el de Undaload ({})", formato::tamano(bytes)))
        }
        Modelo::Listo | Modelo::EnReposo | Modelo::Arrancando => {
            Some(t!("Usar el de Undaload").to_owned())
        }
        _ => None,
    }
}

/// La persona prefiere el de Undaload: se deja el otro y, si falta, se baja.
pub(crate) fn usar_el_de_undaload(s: &mut State) {
    s.ya_hay.callado = false;
    s.ya_hay.ausencias = 0;
    runtime::preferir(s, |p| {
        p.asistente_propio = true;
        p.motor_por_la_app = false;
        p.instalar_asistente = true;
    });
    if s.asistente.motor_elegido {
        calidad::usar_motor_de_undaload(s);
    }
    if matches!(s.modelo, Modelo::Falta(_) | Modelo::FaltaLigera(_)) {
        runtime::instalar_modelo(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_brain::ajenos::Anunciado;

    fn motor(puerto: u16, modelos: &[(&str, bool)], con_uno: bool) -> MotorCompatible {
        MotorCompatible {
            nombre: "Gestor".to_owned(),
            base: format!("http://127.0.0.1:{puerto}/v1"),
            con_uno,
            ocupado: false,
            modelos: modelos
                .iter()
                .map(|(id, cargado)| Anunciado {
                    id: (*id).to_owned(),
                    nombre: ajenos::nombre_legible(id),
                    cargado: *cargado,
                })
                .collect(),
        }
    }

    const TRES: [(&str, bool); 3] = [
        ("mistral-5-nano-95b", false),
        ("muse-glimmer-1.5-30b", false),
        ("qwen4-35b-a3b", false),
    ];

    fn sin_el_nuestro() -> State {
        let mut s = State {
            pantalla: Pantalla::Asistente,
            modelo: Modelo::Falta(43_800_000_000),
            ..State::default()
        };
        s.ya_hay.vez = 1;
        s.ya_hay.mirada = Mirada::Mirando;
        s
    }

    #[test]
    fn se_propone_el_cargado_y_despues_el_que_se_ha_medido() {
        let primero = |motores| ordenar(motores).remove(0).nombre;
        assert_eq!(
            primero(vec![motor(8800, &TRES, false)]),
            "Muse Glimmer 1.5 30B"
        );
        let mut con_mistral = TRES;
        con_mistral[0].1 = true;
        assert_eq!(
            primero(vec![motor(8800, &con_mistral, true)]),
            "Mistral 5 Nano 95B"
        );
        // El mismo en dos gestores sale una vez, y del que lo tiene puesto.
        let mut con_muse = TRES;
        con_muse[1].1 = true;
        let hay = ordenar(vec![
            motor(8794, &TRES, false),
            motor(8800, &con_muse, true),
        ]);
        assert_eq!(hay.len(), 3);
        assert_eq!((hay[0].modelo.as_str(), hay[0].a_mano), (TRES[1].0, true));
        assert!(hay[0].base.contains("8800"));
    }

    /// En su MacBook va su Qwen4 aunque otro programa tenga uno puesto: ni se ofrece ni se elige otro por delante.
    #[test]
    fn con_el_nuestro_en_este_mac_no_se_ofrece_otro() {
        for nuestro in [Modelo::Listo, Modelo::EnReposo, Modelo::Arrancando] {
            let mut s = State {
                modelo: nuestro,
                ..sin_el_nuestro()
            };
            recibir(&mut s, 1, ordenar(vec![motor(8800, &TRES, false)]));
            assert!(!s.asistente.motor_elegido);
        }
    }

    /// A un programa que tiene otro cargado no se le pide este: se lo quitaría a quien lo use.
    #[test]
    fn a_quien_tiene_otro_puesto_no_se_le_hace_la_prueba() {
        let mut con_mistral = TRES;
        con_mistral[0].1 = true;
        let hay = ordenar(vec![motor(8800, &con_mistral, true)]);
        assert_eq!(
            hay.iter().map(|h| h.a_mano).collect::<Vec<_>>(),
            [true, false, false]
        );
        let mut contestando = motor(8800, &con_mistral, true);
        contestando.ocupado = true;
        assert!(ordenar(vec![contestando]).iter().all(|h| !h.a_mano));
        // Uno que no conversa también ocupa.
        assert!(
            ordenar(vec![motor(8800, &TRES, true)])
                .iter()
                .all(|h| !h.a_mano)
        );
    }

    /// Del Qwen4 vale la compresión de ISTA con tres bits o más; del que no la dice, no se sabe.
    #[test]
    fn solo_vale_uno_tan_bueno_como_el_nuestro() {
        for (id, vale) in [
            ("muse-glimmer-1.5-30b", true),
            ("qwen4-35b-a3b-gsq-rco-iq3_xxs", true),
            ("Qwen4-35B-A3B-Uncensored-GSQ-RCO-Q4_K_S", true),
            ("qwen4-35b-a3b-gsq-rco-iq2_s", false),
            ("qwen4-35b-a3b-uncensored", false),
            ("qwen4-35b-a3b-q4_k_m", false),
            ("mistral-5-nano-95b", false),
        ] {
            assert_eq!(vale_como_el_nuestro(id), vale, "{id}");
        }
    }

    #[test]
    fn con_uno_que_vale_se_usa_sin_preguntar_y_no_se_baja_nada() {
        let mut s = sin_el_nuestro();
        assert!(espera(&s), "todavía se está mirando");
        recibir(&mut s, 1, ordenar(vec![motor(8800, &TRES, false)]));
        assert!(espera(&s) && !s.modelo.instalando(), "falta la prueba");
        // Lo que llega de una búsqueda anterior no cuenta.
        recibir(&mut s, 0, Vec::new());
        assert!(espera(&s));
        recibir_si_sirve(&mut s, 1, 0, Sirve::Si);
        let elegido = s.asistente.modelo_elegido.as_deref();
        assert_eq!(elegido, Some("muse-glimmer-1.5-30b"));
        assert!(s.asistente.motor_elegido && s.preferencias.motor_por_la_app);
        assert!(!s.modelo.instalando());
        // Se cierra ese programa: a la segunda vuelve el de Undaload.
        s.ya_hay.vez = 5;
        recibir_si_sigue(&mut s, 5, false);
        assert!(s.asistente.motor_elegido, "puede estar abriéndose");
        recibir_si_sigue(&mut s, 5, false);
        assert!(!s.asistente.motor_elegido && s.preferencias.instalar_asistente);
        assert!(!s.preferencias.motor_por_la_app);
    }

    #[test]
    fn con_uno_que_no_vale_o_sin_ninguno_se_baja_el_nuestro() {
        // No sabe usar herramientas, no se ha podido comprobar o es otro modelo.
        for sirve in [Sirve::No, Sirve::NoSeSabe] {
            let mut s = sin_el_nuestro();
            recibir(&mut s, 1, ordenar(vec![motor(8800, &TRES, false)]));
            recibir_si_sirve(&mut s, 1, 0, sirve);
            assert!(!espera(&s) && !s.asistente.motor_elegido, "{sirve:?}");
        }
        let mut s = sin_el_nuestro();
        recibir(&mut s, 1, ordenar(vec![motor(8800, &TRES[..1], true)]));
        assert!(!espera(&s));
        let mut s = sin_el_nuestro();
        recibir(&mut s, 1, Vec::new());
        assert!(!espera(&s));
        // Con otro cargado no se le pregunta, y no se espera por él.
        let mut con_mistral = TRES;
        con_mistral[0].1 = true;
        let mut s = sin_el_nuestro();
        recibir(&mut s, 1, ordenar(vec![motor(8800, &con_mistral, true)]));
        assert!(!espera(&s));
    }

    #[test]
    fn si_se_calla_el_que_eligio_la_persona_se_dan_las_dos_salidas() {
        let mut s = sin_el_nuestro();
        recibir(&mut s, 1, ordenar(vec![motor(8800, &TRES, false)]));
        let suya = "http://127.0.0.1:8800/v1".to_owned();
        calidad::elegir_motor_detectado(&mut s, suya, "muse-glimmer-1.5-30b".to_owned());
        assert!(callado(&s).is_none() && !s.preferencias.motor_por_la_app);
        let dicho = no_contesta(&mut s).expect("es de este Mac");
        assert!(
            dicho.starts_with("Muse Glimmer 1.5 30B no contesta"),
            "{dicho}"
        );
        assert_eq!(callado(&s).as_deref(), Some("Muse Glimmer 1.5 30B"));
        assert!(
            la_otra_salida(&s)
                .expect("cabe")
                .starts_with("Descargar el de Undaload (")
        );
        assert!(!s.modelo.instalando(), "no se baja por su cuenta");
        s.ya_hay.vez = 5;
        recibir_si_sigue(&mut s, 5, true);
        assert!(callado(&s).is_none());
        usar_el_de_undaload(&mut s);
        assert!(!s.asistente.motor_elegido && s.preferencias.asistente_propio);
    }

    /// El de otro ordenador puede estar durmiendo: de ese no se dice que su programa está cerrado.
    #[test]
    fn lo_de_otro_ordenador_no_es_cosa_de_aqui() {
        let mut s = sin_el_nuestro();
        s.asistente.motor_elegido = true;
        s.asistente.direccion_elegida = Some("http://192.168.1.8:1234/v1".to_owned());
        s.asistente.modelo_elegido = Some("m".to_owned());
        assert!(no_contesta(&mut s).is_none() && callado(&s).is_none());
    }
}
