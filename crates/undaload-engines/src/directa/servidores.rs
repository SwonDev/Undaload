//! Cuántas descargas pequeñas van a la vez en cada servidor.
//!
//! Cada servidor admite las que admite, y no lo dice hasta que se pasa. Se empieza con pocas, se prueba
//! con más mientras así se baje bastante más deprisa y, en cuanto rechaza una, se queda en las que tenía
//! abiertas. La rechazada vuelve a su sitio en la cola: el que iba demasiado rápido era Undaload.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::MAX_CON_PEQUENAS;

/// Con más, ni aunque se deje: es lo que abre como mucho un gestor de descargas educado.
const TOPE: usize = 16;
/// Con HTTP/2 van todas por la misma conexión y al servidor le cuestan mucho menos: se empieza con lo que
/// en HTTP/1 es el máximo. Los servidores suelen admitir cien.
const TOPE_JUNTAS: usize = 48;
/// Lo que se mide antes de decidir si hacen falta más: varias respuestas suyas, con estos límites.
const MEDIDA_MIN: Duration = Duration::from_millis(200);
const MEDIDA_MAX: Duration = Duration::from_millis(1_500);
/// Lo que tiene que mejorar para quedarse con las nuevas.
const MEJORA: f64 = 1.1;
/// Lo que se tarda en volver a probar con más a quien rechazó o no iba mejor.
const OTRA_VEZ: Duration = Duration::from_secs(60);
/// Lo primero que se espera tras un rechazo que no dice cuánto; se dobla si sigue.
const RESPIRO: Duration = Duration::from_millis(250);
const RESPIRO_MAX: Duration = Duration::from_secs(30);
/// Lo que se recuerda de un servidor sin usarlo.
const OLVIDO: Duration = Duration::from_secs(600);

#[derive(Debug)]
struct Servidor {
    caben: usize,
    /// Las que cabían antes de la última prueba, y a cuánto se bajaba.
    antes: Option<(usize, f64)>,
    midiendo: Option<(Instant, u64)>,
    bajado: u64,
    /// No se prueba con más hasta entonces.
    quieto_hasta: Option<Instant>,
    /// No se le pide nada hasta entonces.
    callado_hasta: Option<Instant>,
    rechazos: u32,
    /// Lo último que dio era pequeño: lo siguiente, que aún no se sabe, lo será también.
    pequenas: bool,
    tope: usize,
    /// Lo que tarda en contestar.
    respuesta: Duration,
    visto: Instant,
}

impl Servidor {
    fn nuevo(ahora: Instant) -> Self {
        Self {
            caben: MAX_CON_PEQUENAS,
            antes: None,
            midiendo: None,
            bajado: 0,
            quieto_hasta: None,
            callado_hasta: None,
            rechazos: 0,
            pequenas: false,
            tope: TOPE,
            respuesta: MEDIDA_MIN,
            visto: ahora,
        }
    }

    fn medida(&self) -> Duration {
        (self.respuesta * 3).clamp(MEDIDA_MIN, MEDIDA_MAX)
    }
}

/// Lo que se sabe de cada servidor desde que se abrió la app.
#[derive(Debug, Default)]
pub(super) struct Servidores(HashMap<String, Servidor>);

impl Servidores {
    fn de(&mut self, servidor: &str, ahora: Instant) -> &mut Servidor {
        if !self.0.contains_key(servidor) {
            // De quien ha pedido calma hay que acordarse hasta que se acabe.
            self.0.retain(|_, s| {
                ahora.duration_since(s.visto) < OLVIDO || s.callado_hasta.is_some_and(|h| h > ahora)
            });
        }
        let suyo = self
            .0
            .entry(servidor.to_owned())
            .or_insert_with(|| Servidor::nuevo(ahora));
        suyo.visto = ahora;
        suyo
    }

    /// Han llegado `bytes` suyos.
    pub(super) fn bajado(&mut self, servidor: &str, bytes: u64, ahora: Instant) {
        self.de(servidor, ahora).bajado += bytes;
    }

    /// Ha tardado `respuesta` en contestar.
    pub(super) fn contesta(&mut self, servidor: &str, respuesta: Duration, ahora: Instant) {
        self.de(servidor, ahora).respuesta = respuesta;
    }

    /// Ha dicho lo que mide un archivo.
    pub(super) fn mide(&mut self, servidor: &str, pequeno: bool, ahora: Instant) {
        let suyo = self.de(servidor, ahora);
        suyo.pequenas = pequeno;
        suyo.rechazos = 0;
    }

    /// Contesta por HTTP/2.
    pub(super) fn van_juntas(&mut self, servidor: &str, ahora: Instant) {
        let suyo = self.de(servidor, ahora);
        // Si ya se ha medido o ha rechazado alguna, eso manda.
        if suyo.tope == TOPE && suyo.antes.is_none() && suyo.quieto_hasta.is_none() {
            suyo.caben = TOPE;
        }
        suyo.tope = TOPE_JUNTAS;
    }

    /// Lo que se supone de un archivo del que aún no se sabe lo que mide.
    pub(super) fn suelen_ser_pequenas(&self, servidor: &str) -> bool {
        self.0.get(servidor).is_some_and(|s| s.pequenas)
    }

    /// ¿Se le puede pedir otra, con `abiertas` en marcha? Si no caben más, mira si conviene ampliarlo;
    /// `crecer` es falso donde se sabe que cuentan las conexiones.
    pub(super) fn cabe(
        &mut self,
        servidor: &str,
        abiertas: usize,
        crecer: bool,
        ahora: Instant,
    ) -> bool {
        let suyo = self.de(servidor, ahora);
        if suyo.callado_hasta.is_some_and(|hasta| ahora < hasta) {
            return false;
        }
        if abiertas < suyo.caben {
            return true;
        }
        if !crecer || suyo.quieto_hasta.is_some_and(|hasta| ahora < hasta) {
            return false;
        }
        let Some((desde, habia)) = suyo.midiendo else {
            suyo.midiendo = Some((ahora, suyo.bajado));
            return false;
        };
        let segundos = ahora.duration_since(desde);
        if segundos < suyo.medida() {
            return false;
        }
        let ritmo = (suyo.bajado - habia) as f64 / segundos.as_secs_f64();
        suyo.midiendo = None;
        if suyo.bajado == habia {
            // Ni con las que hay contesta.
            return false;
        }
        if let Some((caben, antes)) = suyo.antes
            && ritmo < antes * MEJORA
        {
            // No ha servido: las de antes, que molestan menos.
            suyo.caben = caben;
            suyo.antes = None;
            suyo.quieto_hasta = Some(ahora + OTRA_VEZ);
            return false;
        }
        if suyo.caben >= suyo.tope {
            suyo.quieto_hasta = Some(ahora + OTRA_VEZ);
            return false;
        }
        suyo.antes = Some((suyo.caben, ritmo));
        suyo.caben = (suyo.caben * 2).min(suyo.tope);
        true
    }

    /// Ha pedido que se espere a la única que había: a las que vengan detrás les toca igual.
    pub(super) fn calla(&mut self, servidor: &str, espera: Duration, ahora: Instant) {
        let suyo = self.de(servidor, ahora);
        let hasta = ahora + espera.min(super::ESPERA_PEDIDA_MAX);
        suyo.callado_hasta = Some(suyo.callado_hasta.map_or(hasta, |antes| antes.max(hasta)));
    }

    /// Ha rechazado una con `otras` en marcha, y quizá ha dicho cuánto esperar. Devuelve cuándo se le
    /// puede volver a pedir.
    pub(super) fn rechaza(
        &mut self,
        servidor: &str,
        otras: usize,
        espera: Option<Duration>,
        ahora: Instant,
    ) -> Instant {
        let suyo = self.de(servidor, ahora);
        suyo.caben = suyo.caben.min(otras.max(1));
        suyo.antes = None;
        suyo.midiendo = None;
        suyo.quieto_hasta = Some(ahora + OTRA_VEZ);
        // Las que se pidieron a la vez y rechaza a la vez son un solo aviso; pero si entre ellas ha aceptado
        // alguna, la cuenta está a cero.
        if suyo.rechazos == 0 || suyo.callado_hasta.is_none_or(|hasta| hasta <= ahora) {
            suyo.rechazos += 1;
        }
        // Lo que pide el servidor va entero; lo que se supone, con tope.
        let respiro = espera.map_or_else(
            || (RESPIRO * (1 << (suyo.rechazos - 1).min(8))).min(RESPIRO_MAX),
            |e| e.min(super::ESPERA_PEDIDA_MAX),
        );
        let hasta = suyo
            .callado_hasta
            .map_or(ahora + respiro, |antes| antes.max(ahora + respiro));
        suyo.callado_hasta = Some(hasta);
        hasta
    }

    /// Cuándo hay que volver a preguntar: a alguno que ahora está callado, o por lo que se está midiendo.
    pub(super) fn proximo(&self, ahora: Instant) -> Option<Instant> {
        self.0
            .values()
            .flat_map(|s| {
                [
                    s.callado_hasta,
                    s.midiendo.map(|(desde, _)| desde + s.medida()),
                ]
            })
            .flatten()
            .filter(|hasta| *hasta > ahora)
            .min()
    }
}

/// El servidor de una dirección, con su puerto.
pub(super) fn servidor_de(url: &str) -> &str {
    let resto = url.split_once("://").map_or(url, |(_, resto)| resto);
    let fin = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let sitio = &resto[..fin];
    sitio.rsplit_once('@').map_or(sitio, |(_, sitio)| sitio)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "a.example";

    /// Pregunta cada 100 ms con todas ocupadas, bajando a `por_una` bytes por segundo cada una y sin
    /// pasar de `linea` entre todas. Devuelve con cuántas se queda.
    fn llenar(s: &mut Servidores, por_una: u64, linea: u64, inicio: Instant) -> usize {
        let mut abiertas = 0;
        for paso in 0..100 {
            let ahora = inicio + Duration::from_millis(100) * paso;
            while s.cabe(A, abiertas, true, ahora) {
                abiertas += 1;
            }
            let caben = s.0[A].caben;
            abiertas = abiertas.min(caben);
            s.bajado(A, (por_una * abiertas as u64).min(linea) / 10, ahora);
        }
        abiertas
    }

    #[test]
    fn se_abren_mas_mientras_compense_y_ni_una_mas() {
        let ahora = Instant::now();
        // Cada conexión tiene su límite: cuantas más, mejor.
        let mut s = Servidores::default();
        assert_eq!(llenar(&mut s, 1_000_000, u64::MAX, ahora), TOPE);
        // El límite es la línea y ya la llenan seis: se vuelve a seis.
        let mut s = Servidores::default();
        assert_eq!(
            llenar(&mut s, 1_000_000, 6_000_000, ahora),
            MAX_CON_PEQUENAS
        );
    }

    #[test]
    fn al_rechazar_se_queda_con_las_que_habia_y_espera_lo_que_diga() {
        let ahora = Instant::now();
        let mut s = Servidores::default();
        assert!(s.cabe(A, 5, true, ahora));
        // Seis pedidas y dos rechazadas a la vez: caben cuatro, y es un aviso, no dos.
        s.rechaza(A, 5, None, ahora);
        let hasta = s.rechaza(A, 4, None, ahora);
        assert_eq!(hasta, ahora + RESPIRO);
        assert!(!s.cabe(A, 0, true, ahora), "callado");
        assert_eq!(s.proximo(ahora), Some(hasta));
        assert!(s.cabe(A, 3, true, hasta));
        assert!(
            !s.cabe(A, 4, true, hasta + MEDIDA_MAX),
            "sin volver a probar"
        );
        // Si insiste, se espera cada vez más; y si dice cuánto, eso.
        assert_eq!(s.rechaza(A, 3, None, hasta), hasta + RESPIRO * 2);
        let dicho = Duration::from_secs(7);
        assert_eq!(s.rechaza(A, 0, Some(dicho), hasta), hasta + dicho);
        // Aunque sea mucho, y también si era la única que había.
        let largo = Duration::from_secs(900);
        assert_eq!(s.rechaza(A, 0, Some(largo), hasta), hasta + largo);
        const C: &str = "c.example";
        s.calla(C, largo, ahora);
        assert!(!s.cabe(C, 0, true, ahora + OLVIDO));
        s.de("d.example", ahora + OLVIDO);
        assert!(!s.cabe(C, 0, true, ahora + OLVIDO), "no se olvida antes");
        assert!(s.cabe(C, 0, true, ahora + largo));
        assert_eq!(s.0[A].caben, 1, "una siempre");
        // A los demás no les afecta.
        assert!(s.cabe("b.example", 5, true, hasta));
    }

    #[test]
    fn si_acepta_una_entre_dos_rechazos_no_se_espera_de_mas() {
        let ahora = Instant::now();
        let mut s = Servidores::default();
        s.rechaza(A, 5, None, ahora);
        s.mide(A, true, ahora);
        assert_eq!(s.rechaza(A, 4, None, ahora), ahora + RESPIRO);
    }

    #[test]
    fn por_http2_caben_mas_salvo_que_ya_haya_rechazado() {
        let ahora = Instant::now();
        let mut s = Servidores::default();
        s.van_juntas(A, ahora);
        assert!(s.cabe(A, TOPE - 1, true, ahora));
        assert_eq!(llenar(&mut s, 1_000_000, u64::MAX, ahora), TOPE_JUNTAS);
        let mut s = Servidores::default();
        let hasta = s.rechaza(A, 4, None, ahora);
        s.van_juntas(A, ahora);
        assert!(!s.cabe(A, 4, true, hasta));
    }

    #[test]
    fn el_servidor_sale_de_la_direccion() {
        for (url, suyo) in [
            ("https://a.example/x/y.bin?z=1", "a.example"),
            ("https://yo:clave@a.example:8443", "a.example:8443"),
            ("http://[::1]:80/a@b", "[::1]:80"),
        ] {
            assert_eq!(servidor_de(url), suyo);
        }
    }
}
