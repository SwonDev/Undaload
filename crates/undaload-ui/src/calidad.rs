//! Elegir con qué calidad y cuánta memoria de la conversación trabaja el asistente.

use std::net::IpAddr;

use undaload_brain::eleccion::{self, Ajuste, Calidad, Motor, Opcion};
use undaload_brain::instalador::{self, Eleccion};

use crate::errores::Sujeto;
use crate::modelo::{Fila, Modelo, Panorama};
use crate::preferencias::Preferencias;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, State, Tono};

/// Una página de unas 300 palabras, a 0,7 palabras por token en español.
const TOKENS_POR_PAGINA: u32 = 430;

impl Preferencias {
    /// Lo elegido para el asistente.
    pub fn eleccion(&self) -> Eleccion {
        Eleccion {
            calidad: Calidad::de(&self.calidad_asistente),
            contexto: Some(self.contexto_asistente).filter(|c| *c > 0),
        }
    }
}

/// Con qué va el asistente en este Mac, según lo que tiene y lo que haya elegido la persona. Nada, si aún no se ha mirado.
pub(crate) fn el_que_toca(s: &State) -> Option<Ajuste> {
    instalador::deseado(s.equipo.as_ref()?, s.preferencias.eleccion()).ok()
}

/// Si aquí va el pequeño: por qué, y con qué iría el grande.
pub(crate) fn por_que_el_pequeno(s: &State) -> Option<String> {
    let equipo = s.equipo.as_ref()?;
    if eleccion::quiza(equipo).is_some() && s.preferencias.eleccion().calidad.is_none() {
        return Some(t!("Antes de descargar se mide este Mac unos segundos: si el modelo grande va a ir bien, lleva ese; si no, uno más pequeño.").to_owned());
    }
    if el_que_toca(s)?.calidad != Calidad::PEQUENA {
        return None;
    }
    Some(match eleccion::con_otro_macos(equipo) {
        Some(macos) => tf!("Con macOS {macos} o posterior, este Mac podría llevar el modelo grande."),
        None => t!("Es el modelo que va bien en este Mac. Si en casa tienes otro ordenador con más memoria, en Ajustes puedes usar el suyo.").to_owned(),
    })
}

/// Algo impide tener el modelo, y la persona no ha elegido otro servidor.
pub(crate) fn impedido(s: &State) -> bool {
    !s.asistente.motor_elegido && matches!(s.modelo, Modelo::Impedido(_))
}

/// ¿Hay quien atienda lo que se escriba?
pub(crate) fn se_puede_escribir(s: &State) -> bool {
    s.asistente.motor_elegido || s.modelo.disponible() || crate::mientras::viene(s)
}

/// Abre los ajustes del asistente y mira qué puede este Mac.
pub fn abrir(s: &mut State) {
    s.motores_asistente.clear();
    crate::ya_hay::medir_lo_de_a_medias(s);
    s.buscando_motores_asistente = true;
    s.abrir(Dialogo::Asistente {
        panorama: None,
        todo: false,
        borrar: None,
    });
    mirar(s);
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn(async move {
        let motores = crate::modelo::detectar_motores_compatibles().await;
        buzon.enviar(Evento::MotoresCompatibles(motores));
    });
}

/// Valida y aplica la dirección y el modelo elegidos explícitamente.
pub fn usar_motor_elegido(s: &mut State) {
    let base = s.direccion_asistente.text.trim().trim_end_matches('/');
    let modelo = s.modelo_asistente.text.trim().to_owned();
    let Ok(url) = reqwest::Url::parse(base) else {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Escribe la dirección completa del servidor, por ejemplo http://127.0.0.1:1234/v1"),
        );
        return;
    };
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || modelo.is_empty()
        || modelo.len() > 256
        || modelo.chars().any(char::is_control)
    {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("La dirección o el nombre del modelo no están bien escritos"),
        );
        return;
    }
    if url.scheme() == "http" && !de_este_mac_o_privada(&url) {
        s.avisar(Tono::Mal(Sujeto::LaApp), t!("Para un servidor fuera de este Mac o de una dirección privada de casa, usa https://"));
        return;
    }
    if !url.path().trim_end_matches('/').ends_with("/v1") {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("La dirección debe terminar en /v1, como http://127.0.0.1:1234/v1"),
        );
        return;
    }
    let base = url.to_string().trim_end_matches('/').to_owned();
    dejar_el_de_antes(s);
    s.direccion_asistente = rune::TextEdit::new(&base);
    s.modelo_asistente = rune::TextEdit::new(&modelo);
    runtime::preferir(s, |p| {
        p.motor_asistente_elegido = true;
        p.direccion_asistente = base.clone();
        p.modelo_asistente = modelo.clone();
    });
    s.asistente.motor_elegido = true;
    s.asistente.direccion_elegida = Some(base);
    s.asistente.modelo_elegido = Some(modelo);
    crate::ya_hay::al_elegir_otro(s);
    if let (Some(propio), _) = s.entorno.modelos() {
        let propio = propio.clone();
        s.entorno.asa().spawn(async move { propio.soltar().await });
    }
    s.avisar(
        Tono::Bien,
        t!("Undine usará el servidor elegido cuando le escribas"),
    );
}

/// Su dirección, si no va por nombre. En la URL, las de IPv6 van entre corchetes.
fn ip_de(url: &reqwest::Url) -> Option<IpAddr> {
    let host = url.host_str()?;
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

fn se_llama_localhost(url: &reqwest::Url) -> bool {
    url.host_str()
        .is_some_and(|host| host.eq_ignore_ascii_case("localhost"))
}

/// ¿Es de este Mac o de la red de casa? De un nombre no se sabe, y cuenta como de fuera.
pub(crate) fn es_de_casa(direccion: &str) -> bool {
    reqwest::Url::parse(direccion).is_ok_and(|url| de_este_mac_o_privada(&url))
}

fn de_este_mac_o_privada(url: &reqwest::Url) -> bool {
    if se_llama_localhost(url) {
        return true;
    }
    match ip_de(url) {
        Some(IpAddr::V4(ip)) => {
            let octetos = ip.octets();
            ip.is_private() || ip.is_loopback() || (octetos[0] == 169 && octetos[1] == 254)
        }
        Some(IpAddr::V6(ip)) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00,
        None => false,
    }
}

fn es_de_este_mac(url: &reqwest::Url) -> bool {
    se_llama_localhost(url) || ip_de(url).is_some_and(|ip| ip.is_loopback())
}

/// Dirección del servidor al que se mandará el texto leído, si no está en este Mac.
pub(crate) fn servidor_fuera_del_mac(s: &State) -> Option<String> {
    if !s.asistente.motor_elegido {
        return None;
    }
    let url = reqwest::Url::parse(s.asistente.direccion_elegida.as_deref()?).ok()?;
    if es_de_este_mac(&url) {
        return None;
    }
    let host = url.host_str()?;
    let puerto = url.port().map_or_else(String::new, |p| format!(":{p}"));
    Some(format!("{}://{host}{puerto}", url.scheme()))
}

/// Dónde corre el modelo, para que quien pregunte a Undine qué es no oiga algo que no es verdad.
pub(crate) fn donde_corre(s: &State) -> &'static str {
    if !s.asistente.motor_elegido {
        return "on this Mac";
    }
    match servidor_fuera_del_mac(s) {
        None => "on a server that they have set up, reached through this Mac",
        Some(url) if es_de_casa(&url) => {
            "on another computer in their home network, which they have chosen"
        }
        Some(_) => "on an internet service that they have chosen, and not on this Mac",
    }
}

/// Restaura únicamente la elección explícita, sin cambiar el modelo predeterminado de Undaload.
pub(crate) fn restaurar_motor(s: &mut State) {
    if !s.preferencias.motor_asistente_elegido {
        return;
    }
    let base = s.preferencias.direccion_asistente.trim();
    let modelo = s.preferencias.modelo_asistente.trim();
    if base.is_empty() || modelo.is_empty() {
        return;
    }
    s.direccion_asistente = rune::TextEdit::new(base);
    s.modelo_asistente = rune::TextEdit::new(modelo);
    s.asistente.motor_elegido = true;
    s.asistente.direccion_elegida = Some(base.to_owned());
    s.asistente.modelo_elegido = Some(modelo.to_owned());
}

/// Una tarea a medias sigue hablando con el servidor con el que empezó, y los permisos miran el de ahora: al cambiar, se
/// para.
fn dejar_el_de_antes(s: &mut State) {
    crate::agente::parar_la_de_ahora(s);
}

/// Vuelve al motor de Undaload sin cambiar la calidad elegida para él.
pub fn usar_motor_de_undaload(s: &mut State) {
    dejar_el_de_antes(s);
    runtime::preferir(s, |p| p.motor_asistente_elegido = false);
    s.asistente.motor_elegido = false;
    s.asistente.direccion_elegida = None;
    s.asistente.modelo_elegido = None;
    s.avisar(Tono::Bien, t!("Undine vuelve al motor elegido en Undaload"));
    mirar(s);
}

/// Completa los campos con un servidor local detectado.
pub fn elegir_motor_detectado(s: &mut State, base: String, modelo: String) {
    s.direccion_asistente = rune::TextEdit::new(base);
    s.modelo_asistente = rune::TextEdit::new(modelo);
    usar_motor_elegido(s);
}

/// Vuelve a mirar, si los ajustes del asistente están abiertos.
pub fn mirar(s: &State) {
    if !matches!(s.dialogo, Some(Dialogo::Asistente { .. })) {
        return;
    }
    if s.asistente.motor_elegido {
        return;
    }
    let (Some(propio), _) = s.entorno.modelos() else {
        return;
    };
    let (buzon, modelo) = (s.entorno.buzon(), s.asistente.chat_model.clone());
    s.entorno.asa().spawn(async move {
        buzon.enviar(Evento::Calidades(propio.panorama(&modelo).await));
    });
}

/// Ha llegado lo que puede este Mac.
pub fn recibir(s: &mut State, nuevo: Option<Panorama>) {
    if let Some(Dialogo::Asistente { panorama, .. }) = &mut s.dialogo {
        *panorama = nuevo;
    }
}

/// Recibe el resultado de preguntar solo a los puertos locales conocidos.
pub fn recibir_motores(s: &mut State, motores: Vec<crate::modelo::MotorCompatible>) {
    s.motores_asistente = motores;
    s.buscando_motores_asistente = false;
}

/// Cambia lo elegido, y baja lo que falte para servirlo.
fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Preferencias), por_bajar: Option<u64>) {
    runtime::preferir(s, cambio);
    let (Some(propio), _) = s.entorno.modelos() else {
        return;
    };
    // Lo que se estuviera bajando para otra calidad se conserva, pero ya no corre prisa.
    if let Some(tarea) = s.instalacion.take() {
        tarea.abort();
        s.modelo = Modelo::Desconocido;
    }
    propio.elegir(s.preferencias.eleccion());
    s.entorno.asa().spawn(async move { propio.soltar().await });
    if let Some(bytes) = por_bajar {
        s.modelo = Modelo::Falta(bytes);
        runtime::instalar_modelo(s);
    }
    mirar(s);
}

/// Lo elegido se marca en el acto. Lo que de verdad puede este Mac se vuelve a mirar, y llega después.
fn a_la_vista(s: &mut State, cambio: impl FnOnce(&mut Panorama)) {
    let propia = s.preferencias.eleccion().propia();
    if let Some(Dialogo::Asistente {
        panorama: Some(p), ..
    }) = &mut s.dialogo
    {
        cambio(p);
        p.automatico = !propia;
    }
}

/// La persona quiere esa calidad.
pub fn elegir(s: &mut State, fila: &Fila) {
    let sigla = fila.opcion.ajuste.calidad.datos().sigla.clone();
    let falta = (!fila.en_disco || fila.por_bajar > 0).then_some(fila.por_bajar);
    cambiar(s, |p| p.calidad_asistente = sigla, falta);
    let ajuste = fila.opcion.ajuste;
    a_la_vista(s, |p| p.vigente = ajuste);
}

/// La persona quiere que recuerde más o menos.
pub fn elegir_contexto(s: &mut State, contexto: u32) {
    cambiar(s, |p| p.contexto_asistente = contexto, None);
    a_la_vista(s, |p| p.vigente.contexto = contexto);
}

/// Cuánto piensa antes de contestar: lo que ha elegido la persona o, si no, lo que recomienda quien hizo el modelo. Nada, si con el que hay no
/// se sabe cómo pedírselo.
pub fn cuanto_piensa(s: &State) -> Option<&str> {
    use undaload_brain::agente::a_su_manera::{CUANTO, de_serie};
    let elegido = s.asistente.modelo_elegido.as_ref();
    let modelo = elegido.filter(|_| s.asistente.motor_elegido);
    let serie = de_serie(modelo.unwrap_or(&s.asistente.chat_model))?;
    let suyo = s.preferencias.razona_asistente.as_str();
    Some(if CUANTO.contains(&suyo) { suyo } else { serie })
}

/// La persona quiere que piense más o menos. Vale desde lo siguiente que le diga.
pub fn elegir_cuanto_piensa(s: &mut State, cuanto: &str) {
    crate::runtime::preferir(s, |p| cuanto.clone_into(&mut p.razona_asistente));
}

/// Cuándo resume lo hablado, si lo elige la persona: en tokens, y cero si lo decide la app.
pub const CUANDO_RESUME: [u32; 3] = [0, 100_000, 400_000];

/// La persona quiere que resuma antes o después. Vale desde lo siguiente que le diga.
pub fn elegir_cuando_resume(s: &mut State, tokens: u32) {
    crate::runtime::preferir(s, |p| p.resume_asistente = tokens);
}

/// Que vuelva a decidir la app.
pub fn automatico(s: &mut State) {
    cambiar(
        s,
        |p| {
            p.calidad_asistente.clear();
            p.contexto_asistente = 0;
        },
        None,
    );
    a_la_vista(s, |_| {});
}

/// Borra del disco una calidad que ya no se usa, con la persona avisada.
pub fn borrar(s: &mut State, calidad: Calidad) {
    if let Some(Dialogo::Asistente { borrar, .. }) = &mut s.dialogo {
        *borrar = None;
    }
    if let (Some(propio), _) = s.entorno.modelos()
        && let Err(motivo) = propio.borrar(calidad)
    {
        s.avisar(Tono::Mal(Sujeto::llamado(t!("Asistente"))), motivo);
    }
    mirar(s);
}

/// Lo que cabe en ese contexto, en páginas y redondeando.
pub fn paginas(contexto: u32) -> u32 {
    let paginas = contexto / TOKENS_POR_PAGINA;
    let paso = if paginas < 200 { 10 } else { 100 };
    (paginas + paso / 2) / paso * paso
}

/// En los Mac donde no va bien la conversación larga, por qué se recomienda menos y qué pasa con lo demás.
pub fn lo_que_lee_este_mac(p: &Panorama) -> Option<String> {
    const LARGA: u32 = 256 * 1024;
    let serie = p.contextos.iter().find(|o| o.recomendada)?.ajuste.contexto;
    (serie < LARGA).then(|| {
        tf!(
            "Este Mac va bien con unas {} páginas de conversación. De lo anterior, Undine guarda un resumen.",
            paginas(serie)
        )
    })
}

/// Lo rápido que contesta, sin cifras.
pub fn ritmo(tokens_por_segundo: f64) -> &'static str {
    match tokens_por_segundo {
        v if v >= 60.0 => t!("muy rápido"),
        v if v >= 30.0 => t!("rápido"),
        v if v >= 15.0 => t!("tranquilo"),
        _ => t!("lento"),
    }
}

/// Lo que se dice de una calidad: memoria, velocidad y si es una cuenta o está probado. Con `todo`,
/// en cifras.
pub fn que_esperar(fila: &Fila, todo: bool) -> String {
    let e = &fila.opcion.estimacion;
    let memoria = f64::from(e.memoria) / 1024.0;
    let velocidad = fila.medida.unwrap_or(e.velocidad);
    if !todo {
        let duda = if e.medido || fila.medida.is_some() {
            ""
        } else {
            t!(" (estimado)")
        };
        return tf!("{memoria:.0} GB de memoria, {}{duda}", ritmo(velocidad));
    }
    let origen = match (fila.medida, e.medido) {
        (Some(_), _) => t!("medido en este Mac"),
        (None, true) => t!("medido en uno igual"),
        (None, false) => t!("estimado"),
    };
    let decimal = crate::formato::decimal((memoria * 10.0).round() / 10.0);
    let mut dicho = tf!("{decimal} GB de memoria · {velocidad:.0} tokens/s, {origen}");
    if fila.opcion.ajuste.motor == Motor::Splash && e.en_memoria < 0.995 {
        let parte = e.en_memoria * 100.0;
        dicho.push_str(&tf!(" · {parte:.0} % de los expertos en memoria"));
    }
    dicho
}

/// Diferencia de memoria que no se nota, en MiB, y de expertos en memoria, de 0 a 1.
const MIB_INAPRECIABLES: u32 = 300;
const PARTE_INAPRECIABLE: f64 = 0.03;

/// Lo que cuesta un contexto frente al que se recomienda.
pub fn coste_del_contexto(o: &Opcion, serie: &Opcion) -> &'static str {
    let (este, base) = (&o.estimacion, &serie.estimacion);
    if este.memoria + MIB_INAPRECIABLES < base.memoria {
        t!("Deja más memoria a lo demás")
    } else if este.memoria > base.memoria + MIB_INAPRECIABLES {
        t!("Ocupa más memoria")
    } else if este.en_memoria + PARTE_INAPRECIABLE < base.en_memoria {
        t!("No ocupa más, pero contesta algo más despacio")
    } else {
        t!("Ocupa casi lo mismo")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_brain::eleccion;

    #[test]
    fn se_dice_donde_corre_de_verdad() {
        let con = |url: Option<&str>| {
            let mut s = State::default();
            s.asistente.motor_elegido = url.is_some();
            s.asistente.direccion_elegida = url.map(str::to_owned);
            donde_corre(&s)
        };
        assert_eq!(con(None), "on this Mac");
        assert!(con(Some("http://127.0.0.1:18790/v1")).contains("a server that they have set up"));
        assert!(con(Some("http://192.168.1.8:1234/v1")).contains("home network"));
        assert!(con(Some("https://api.example.com/v1")).contains("not on this Mac"));
    }

    #[test]
    fn el_motor_externo_necesita_una_eleccion_valida_y_no_cambia_el_motor_por_defecto() {
        let mut s = State {
            direccion_asistente: rune::TextEdit::new("http://192.168.1.8:1234/v1"),
            modelo_asistente: rune::TextEdit::new("modelo-casa"),
            ..State::default()
        };
        usar_motor_elegido(&mut s);
        assert!(s.asistente.motor_elegido);
        assert_eq!(
            s.asistente.direccion_elegida.as_deref(),
            Some("http://192.168.1.8:1234/v1")
        );
        assert_eq!(s.asistente.modelo_elegido.as_deref(), Some("modelo-casa"));
        assert_eq!(
            s.asistente.chat_model,
            undaload_brain::AssistantConfig::default().chat_model
        );
    }

    #[test]
    fn una_direccion_con_credenciales_o_sin_v1_no_se_guarda() {
        for direccion in [
            "http://usuario:clave@127.0.0.1:1234/v1",
            "http://127.0.0.1:1234",
        ] {
            let mut s = State {
                direccion_asistente: rune::TextEdit::new(direccion),
                modelo_asistente: rune::TextEdit::new("modelo"),
                ..State::default()
            };
            usar_motor_elegido(&mut s);
            assert!(!s.asistente.motor_elegido, "{direccion}");
            assert!(!s.preferencias.motor_asistente_elegido, "{direccion}");
        }
    }

    #[test]
    fn http_solo_acepta_este_mac_o_direcciones_privadas() {
        for (direccion, admitida) in [
            ("http://localhost:1234/v1", true),
            ("http://127.0.0.1:1234/v1", true),
            ("http://192.168.1.8:1234/v1", true),
            ("http://10.0.0.8:1234/v1", true),
            ("http://172.31.0.8:1234/v1", true),
            ("http://169.254.1.8:1234/v1", true),
            ("http://[fc00::8]:1234/v1", true),
            ("http://modelo.local:1234/v1", false),
            ("http://203.0.113.8:1234/v1", false),
            ("https://modelos.example/v1", true),
        ] {
            let mut s = State {
                direccion_asistente: rune::TextEdit::new(direccion),
                modelo_asistente: rune::TextEdit::new("modelo"),
                ..State::default()
            };
            usar_motor_elegido(&mut s);
            assert_eq!(s.asistente.motor_elegido, admitida, "{direccion}");
        }
    }

    #[test]
    fn al_reabrir_se_restauran_el_servidor_y_el_modelo_elegidos() {
        let motor_de_la_app = undaload_brain::AssistantConfig::default().chat_model;
        let mut s = State::default();
        s.preferencias.motor_asistente_elegido = true;
        s.preferencias.direccion_asistente = "https://casa.example:1234/v1".to_owned();
        s.preferencias.modelo_asistente = "modelo-elegido".to_owned();
        restaurar_motor(&mut s);
        assert!(s.asistente.motor_elegido);
        assert_eq!(
            s.asistente.direccion_elegida.as_deref(),
            Some("https://casa.example:1234/v1")
        );
        assert_eq!(
            s.asistente.modelo_elegido.as_deref(),
            Some("modelo-elegido")
        );
        assert_eq!(s.asistente.chat_model, motor_de_la_app);
        assert_eq!(s.direccion_asistente.text, "https://casa.example:1234/v1");
        assert_eq!(s.modelo_asistente.text, "modelo-elegido");
    }

    #[test]
    fn solo_las_direcciones_que_no_son_de_este_mac_se_nombran_como_destino() {
        let mut s = State::default();
        s.asistente.motor_elegido = true;
        for (direccion, destino) in [
            ("http://127.0.0.1:1234/v1", None),
            ("http://[::1]:1234/v1", None),
            (
                "http://192.168.1.8:1234/v1",
                Some("http://192.168.1.8:1234"),
            ),
            (
                "https://modelos.example:443/v1",
                Some("https://modelos.example"),
            ),
            ("http://[fd00::8]:1234/v1", Some("http://[fd00::8]:1234")),
        ] {
            s.asistente.direccion_elegida = Some(direccion.to_owned());
            assert_eq!(
                servidor_fuera_del_mac(&s).as_deref(),
                destino,
                "{direccion}"
            );
        }
    }

    #[test]
    fn se_cuenta_sin_siglas_ni_cifras_raras() {
        assert_eq!(paginas(16 * 1024), 40);
        assert_eq!(paginas(128 * 1024), 300);
        assert_eq!(paginas(256 * 1024), 600);
        assert_eq!(ritmo(93.0), "muy rápido");
        assert_eq!(ritmo(16.0), "tranquilo");
        assert_eq!(ritmo(9.0), "lento");
    }

    #[test]
    fn de_cada_contexto_se_dice_lo_que_cuesta_de_verdad() {
        let dicho = |chip: &str, ram_gib| -> Vec<&'static str> {
            let mac = undaload_brain::assistant::MachineFacts {
                ram_gib,
                arm64: true,
                chip: Some(chip.to_owned()),
                disk_free_gib: None,
                gpu_cores: Some(10),
                macos: None,
            };
            let motor = eleccion::motor(&mac).unwrap();
            let serie = eleccion::recomendado(&mac, motor);
            let todos = eleccion::contextos(&mac, motor, serie.calidad);
            let base = todos.iter().find(|o| o.recomendada).unwrap();
            todos.iter().map(|o| coste_del_contexto(o, base)).collect()
        };
        let mismo = "Ocupa casi lo mismo";
        assert_eq!(
            dicho("Apple M5", 24.0)[1..],
            ["Deja más memoria a lo demás", mismo, mismo, mismo, mismo]
        );
        // En uno de 16 GB no hay sitio para que recuerde mucho más.
        let despacio = "No ocupa más, pero contesta algo más despacio";
        assert_eq!(dicho("Apple M4", 16.0)[1..4], [mismo, despacio, despacio]);
        assert_eq!(dicho("Apple M1", 24.0)[4], "Ocupa más memoria");
    }

    #[test]
    fn lo_elegido_se_entiende_aunque_sea_de_otra_version() {
        let mut p = Preferencias::default();
        assert!(!p.eleccion().propia());
        p.calidad_asistente = "AD-IQ3_S".to_owned();
        p.contexto_asistente = 32 * 1024;
        let e = p.eleccion();
        assert_eq!(e.calidad, Calidad::de("AD-IQ3_S"));
        assert_eq!(e.contexto, Some(32 * 1024));
        p.calidad_asistente = "Q9_Z".to_owned();
        assert_eq!(p.eleccion().calidad, None);
    }
}
