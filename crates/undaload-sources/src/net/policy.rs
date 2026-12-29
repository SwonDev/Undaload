//! Política de retries por clase de fuente (capa 4 de anti-bloqueo): backoff con jitter y
//! `Retry-After` como suelo (paridad de `fetchResilient` de torlink), abort sin retry en 503
//! de ddos-guard/cloudflare, y one-shot para fuentes que ya bloquearon a sus clientes.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::transport::Response;

/// Lo que se espera a quien dice que no quedan preguntas y no cuándo vuelve a haberlas.
const MINUTO: Duration = Duration::from_secs(60);

/// Lo primero que se espera a quien pide calma y no dice cuánta.
const SIN_DECIR_CUANTO: Duration = Duration::from_secs(5);

/// Mayor espera que se conserva de un servidor externo: mantiene el host cerrado y evita que una
/// cabecera malformada deje tareas con temporizadores de décadas.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60 * 60 * 24 * 7);

/// Política de retries de una fuente.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RetryPolicy {
    /// Intentos totales (1 = one-shot).
    pub attempts: u32,
    /// Delay base del backoff exponencial.
    pub base: Duration,
    /// Techo del backoff (Retry-After mayor que el techo → fail sin esperar).
    pub max: Duration,
}

impl RetryPolicy {
    /// Política de una API (retries 5, 500 ms → 20 s).
    pub fn api() -> Self {
        Self {
            attempts: 5,
            base: Duration::from_millis(500),
            max: Duration::from_secs(20),
        }
    }

    /// Política one-shot (sin retry).
    pub fn one_shot() -> Self {
        Self {
            attempts: 1,
            base: Duration::ZERO,
            max: Duration::ZERO,
        }
    }
}

/// Statuses reintentables (paridad de torlink: 408, 425, 429 y 5xx).
pub fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500..=599)
}

/// Convierte los dos formatos admitidos por `Retry-After` a una espera desde ahora.
pub fn retry_after_delay(header: &str) -> Option<Duration> {
    let header = header.trim();
    if let Ok(seconds) = header.parse::<u64>() {
        return Some(Duration::from_secs(seconds).min(MAX_RETRY_AFTER));
    }
    let fecha = httpdate::parse_http_date(header).ok()?;
    Some(
        fecha
            .duration_since(SystemTime::now())
            .unwrap_or(Duration::ZERO)
            .min(MAX_RETRY_AFTER),
    )
}

/// Lo que la respuesta pide esperar: su `Retry-After` o, si dice que ya no quedan preguntas, hasta que vuelva a haberlas.
/// GitHub lo dice con un 403 y sin `Retry-After`.
pub fn espera_pedida(respuesta: &Response) -> Option<Duration> {
    if let Some(dicha) = respuesta.header("retry-after").and_then(retry_after_delay)
        && (is_retryable_status(respuesta.status) || pide_calma(respuesta))
    {
        return Some(dicha);
    }
    if agotada(respuesta) {
        return Some(hasta_que_vuelva(respuesta).unwrap_or(MINUTO));
    }
    if va_deprisa(respuesta) {
        return Some(MINUTO);
    }
    (respuesta.status == 429).then_some(SIN_DECIR_CUANTO)
}

/// ¿Pide calma sin decir cuánta? Cada vez que lo repite hay que esperarle más.
pub(super) fn no_dice_cuanto(respuesta: &Response) -> bool {
    respuesta.status == 429
        && espera_pedida(respuesta) == Some(SIN_DECIR_CUANTO)
        && respuesta.header("retry-after").is_none()
}

/// GitHub, además de por cuántas, corta por ir deprisa. Lo dice con un 403 o un 429 aunque queden preguntas, a veces sin
/// `Retry-After`, y entonces pide esperar un minuto por lo menos.
fn va_deprisa(respuesta: &Response) -> bool {
    /// Lo dice al principio: no hay que mirar un cuerpo entero.
    const MIRADO: usize = 2_000;
    matches!(respuesta.status, 403 | 429) && {
        let cuerpo = &respuesta.body[..respuesta.body.len().min(MIRADO)];
        String::from_utf8_lossy(cuerpo).contains("secondary rate limit")
    }
}

/// ¿Ha dicho que no porque se han gastado las preguntas?
pub fn agotada(respuesta: &Response) -> bool {
    matches!(respuesta.status, 403 | 429) && quedan(respuesta) == Some(0)
}

/// ¿Es un «ahora no», y no un «no»?
pub(super) fn pide_calma(respuesta: &Response) -> bool {
    agotada(respuesta) || va_deprisa(respuesta)
}

/// Cuántas preguntas quedan, si lo dice.
pub fn quedan(respuesta: &Response) -> Option<u64> {
    ["x-ratelimit-remaining", "ratelimit-remaining"]
        .into_iter()
        .find_map(|c| respuesta.header(c)?.trim().parse().ok())
        .or_else(|| en_una_linea(respuesta, "r="))
}

/// Hugging Face lo dice todo junto: `RateLimit: "api";r=489;t=189`, lo que queda y en cuántos segundos se repone.
fn en_una_linea(respuesta: &Response, que: &str) -> Option<u64> {
    respuesta
        .header("ratelimit")?
        .split(';')
        .find_map(|parte| parte.trim().strip_prefix(que)?.parse().ok())
}

/// Cuánto falta para que vuelva a haber preguntas. Unos dicen la hora y otros los segundos que faltan.
pub fn hasta_que_vuelva(respuesta: &Response) -> Option<Duration> {
    /// Por encima de esto es una hora, contada desde 1970, y no un rato.
    const UNA_HORA_DEL_RELOJ: u64 = 1_000_000_000;
    let dicho: u64 = ["x-ratelimit-reset", "ratelimit-reset"]
        .into_iter()
        .find_map(|c| respuesta.header(c)?.trim().parse().ok())
        .or_else(|| en_una_linea(respuesta, "t="))?;
    let falta = if dicho > UNA_HORA_DEL_RELOJ {
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        dicho.saturating_sub(ahora.as_secs())
    } else {
        dicho
    };
    Some(Duration::from_secs(falta).min(MAX_RETRY_AFTER))
}

/// 503 de ddos-guard/cloudflare aborta sin retry (torlink `net.ts:145-151`: header `server`).
pub fn aborts_on_503(server: &str) -> bool {
    let server = server.to_ascii_lowercase();
    server.contains("ddos-guard") || server.contains("cloudflare")
}

/// Backoff full-jitter: `min(base·2^attempt, max) · jitter`, con jitter ∈ [0, 1).
pub fn backoff(policy: &RetryPolicy, attempt: u32, jitter: f64) -> Duration {
    let exp = policy.base.mul_f64(2f64.powi(attempt.min(30) as i32));
    let capped = exp.min(policy.max);
    capped.mul_f64(jitter.clamp(0.0, 1.0))
}

/// PRNG xorshift64 para el jitter (sin dep de rand; semilla inyectable en tests).
#[derive(Clone)]
pub struct Jitter(u64);

impl Jitter {
    /// Semilla (no cero).
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// Próximo valor en [0, 1).
    pub fn next_unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / f64::MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryable_statuses() {
        for status in [408, 425, 429, 500, 503, 599] {
            assert!(is_retryable_status(status), "{status}");
        }
        for status in [200, 301, 400, 403, 404, 499] {
            assert!(!is_retryable_status(status), "{status}");
        }
    }

    #[test]
    fn se_entiende_cuanto_pide_esperar_cada_uno() {
        let con = |status, cabeceras: &[(&str, String)]| {
            espera_pedida(&Response {
                status,
                headers: cabeceras
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), v.clone()))
                    .collect(),
                body: Vec::new(),
            })
        };
        let segundos = |n| Some(Duration::from_secs(n));
        assert_eq!(con(429, &[]), segundos(5));
        assert_eq!(con(429, &[("Retry-After", "34".to_owned())]), segundos(34));
        // GitHub: un 403, sin `Retry-After` y con la hora a la que vuelve.
        let ahora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let gastada = ("X-RateLimit-Remaining", "0".to_owned());
        let vuelve = ("X-RateLimit-Reset", (ahora + 900).to_string());
        let falta = con(403, &[gastada.clone(), vuelve]).expect("lo dice");
        assert!((895..=900).contains(&falta.as_secs()), "{falta:?}");
        assert_eq!(con(403, std::slice::from_ref(&gastada)), segundos(60));
        // Va deprisa: le quedan preguntas, y la hora a la que vuelven no tiene que ver.
        let deprisa = |status, cabeceras: Vec<(String, String)>| {
            espera_pedida(&Response {
                status,
                headers: cabeceras,
                body: br#"{"message":"You have exceeded a secondary rate limit. Please wait"}"#
                    .to_vec(),
            })
        };
        let quedan_unas = ("X-RateLimit-Remaining".to_owned(), "41".to_owned());
        assert_eq!(deprisa(403, vec![quedan_unas]), segundos(60));
        assert_eq!(deprisa(429, vec![]), segundos(60));
        let dicho = ("Retry-After".to_owned(), "90".to_owned());
        assert_eq!(deprisa(403, vec![dicho]), segundos(90));
        // Un 403 corriente es que no deja, y no que haya que esperar.
        assert_eq!(con(403, &[]), None);
        assert_eq!(con(200, &[gastada]), None);
        assert_eq!(con(500, &[]), None);
    }

    #[test]
    fn retry_after_acepta_segundos_y_fecha_http() {
        let segundos = |s| Some(Duration::from_secs(s));
        assert_eq!(retry_after_delay("120"), segundos(120));
        assert_eq!(retry_after_delay("  86400 "), segundos(86400));
        assert_eq!(
            retry_after_delay("Sun, 06 Nov 1994 08:22:24 GMT"),
            segundos(0)
        );
        assert_eq!(retry_after_delay("abc"), None);
        assert_eq!(retry_after_delay("999999999"), Some(MAX_RETRY_AFTER));
        assert!(retry_after_delay("Sat, 06 Nov 2094 08:22:24 GMT").unwrap() > Duration::ZERO);
    }

    #[test]
    fn hugging_face_lo_dice_en_una_sola_cabecera() {
        let dice = |status, valor: &str| Response {
            status,
            headers: vec![("RateLimit".to_owned(), valor.to_owned())],
            body: Vec::new(),
        };
        let gastada = dice(429, r#""api";r=0;t=189"#);
        assert_eq!(quedan(&gastada), Some(0));
        assert_eq!(espera_pedida(&gastada), Some(Duration::from_secs(189)));
        let sobra = dice(200, r#""api"; r=489; t=189"#);
        assert_eq!((quedan(&sobra), espera_pedida(&sobra)), (Some(489), None));
        assert_eq!(quedan(&dice(200, "raro")), None);
    }

    #[test]
    fn abort_503_ddos_guard_o_cloudflare() {
        assert!(aborts_on_503("ddos-guard"));
        assert!(aborts_on_503("DDoS-Guard"));
        assert!(aborts_on_503("cloudflare"));
        assert!(!aborts_on_503("nginx"));
        assert!(!aborts_on_503(""));
    }

    #[test]
    fn backoff_full_jitter_acotado() {
        let policy = RetryPolicy::api();
        // Jitter 1.0: exp crece hasta el techo de 20 s.
        assert_eq!(backoff(&policy, 0, 1.0), Duration::from_millis(500));
        assert_eq!(backoff(&policy, 1, 1.0), Duration::from_secs(1));
        // attempt 5: base·2^5 = 16 s, por debajo del techo de 20 s (no se topa todavía).
        assert_eq!(backoff(&policy, 5, 1.0), Duration::from_secs(16));
        // Jitter 0.5: la mitad.
        assert_eq!(backoff(&policy, 1, 0.5), Duration::from_millis(500));
        // Jitter 0: sin espera (full jitter puede caer a 0).
        assert_eq!(backoff(&policy, 3, 0.0), Duration::ZERO);
    }

    #[test]
    fn jitter_en_rango() {
        let mut jitter = Jitter::new(12345);
        for _ in 0..100 {
            let value = jitter.next_unit();
            assert!((0.0..1.0).contains(&value));
        }
    }
}
