//! Lo que un navegador se iba a bajar y ofrece aquí, si la persona lo ha encendido en la extensión.
//!
//! El navegador sigue bajándolo mientras tanto y solo lo deja cuando se le dice que aquí ya está llegando. Por eso
//! cualquier otra cosa es un «no»: que no conteste nadie, que se cierre el cuadro, que haya otro delante o que
//! sin la sesión del navegador su dirección no dé lo mismo. Así no se pierde nada, y no hace falta pedirle ninguna.

use std::time::{Duration, Instant};

use tokio::sync::oneshot;
use undaload_engines::EstadoDescarga;
use undaload_engines::directa::Sondeo;
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::video::Calidad;

use super::{Noticia, Respuesta, despertar_en, leer};
use crate::enlace::Enlace;
use crate::runtime;
use crate::state::State;

/// Lo que tiene la persona para decidir. Algo menos de lo que espera el canal.
pub(super) const PLAZO: Duration = Duration::from_secs(120);
const PARA_DECIDIR: Duration = Duration::from_secs(115);
/// Lo que se espera a su servidor.
const PARA_MIRAR: Duration = Duration::from_secs(12);

/// La que hay entre manos: una cada vez, que es lo que cabe en la ventana.
#[derive(Debug)]
pub(super) struct Oferta {
    enlace: Enlace,
    numero: u64,
    hasta: Instant,
    /// Ya se ha enseñado.
    preguntada: bool,
    /// La descarga que es ahora, si se ha dicho que sí.
    descarga: Option<String>,
    vuelta: oneshot::Sender<Respuesta>,
}

fn no(vuelta: oneshot::Sender<Respuesta>) {
    let _ = vuelta.send(Respuesta::no(t!("Lo sigue descargando el navegador")));
}

/// Llega una. Antes de enseñarla se mira que aquí se pueda bajar lo mismo.
pub(super) fn llega(
    s: &mut State,
    enlace: String,
    tamano: Option<u64>,
    vuelta: oneshot::Sender<Respuesta>,
) {
    let cifrado = enlace
        .get(..8)
        .is_some_and(|e| e.eq_ignore_ascii_case("https://"));
    // Uno con rangos serían varios, y el navegador baja uno.
    let suyo = leer(&[enlace])
        .ok()
        .filter(|e| e.len() == 1)
        .and_then(|mut e| e.pop());
    let ocupada = s.fuera.oferta.is_some()
        || s.dialogo.is_some()
        || s.preferencias.interfaz == RED_POR_ELEGIR;
    let Some(enlace) = suyo.filter(|_| cifrado && !ocupada) else {
        return no(vuelta);
    };
    // Quien lo baja otra vez sabrá por qué: no se le quita.
    if runtime::ya_esta(s, &enlace, Calidad::default()) {
        return no(vuelta);
    }
    let numero = s.entorno.numero();
    let (motores, buzon, url) = (
        s.entorno.motores(),
        s.entorno.buzon(),
        enlace.texto().to_owned(),
    );
    s.fuera.oferta = Some(Oferta {
        enlace,
        numero,
        hasta: Instant::now() + PARA_DECIDIR,
        preguntada: false,
        descarga: None,
        vuelta,
    });
    despertar_en(s, PARA_DECIDIR);
    s.entorno.lanzar(async move {
        let hay = tokio::time::timeout(PARA_MIRAR, motores.mirar_archivo(&url)).await;
        let vale = matches!(hay, Ok(Ok(ref hay)) if es_lo_mismo(hay, tamano));
        buzon.enviar(Noticia::Mirada(numero, vale).into());
    });
}

/// ¿Da el servidor, sin la sesión del navegador, lo que él está bajando? Con otro tamaño es otra cosa: la página de
/// entrar, o un aviso.
fn es_lo_mismo(hay: &Sondeo, tamano: Option<u64>) -> bool {
    matches!(hay, Sondeo::Archivo(a) if a.tamano.is_some() && a.tamano == tamano)
}

/// Ya se sabe si se puede bajar aquí.
pub(super) fn mirada(s: &mut State, numero: u64, vale: bool) {
    let Some(o) = s.fuera.oferta.take_if(|o| o.numero == numero) else {
        return;
    };
    if !vale || s.dialogo.is_some() || o.vuelta.is_closed() {
        return no(o.vuelta);
    }
    runtime::pegar_pedido(s, o.enlace.texto());
    if s.dialogo.is_none() {
        return no(o.vuelta);
    }
    crate::sistema::abrir_ventana();
    s.fuera.oferta = Some(Oferta {
        preguntada: true,
        ..o
    });
}

/// El motor ha aceptado lo que se pidió con `clave`.
pub(super) fn aceptada(s: &mut State, clave: &str, id: &str) {
    if let Some(o) = s
        .fuera
        .oferta
        .as_mut()
        .filter(|o| o.enlace.texto() == clave)
    {
        o.descarga = Some(id.to_owned());
    }
}

/// ¿Está llegando? Aceptada no basta: el servidor puede no dárselo a quien lo pide otra vez.
fn llegando(s: &State, id: &str) -> bool {
    s.fila_por_id(id).is_some_and(|f| {
        f.terminada() || f.estado == EstadoDescarga::Descargando && f.progreso > 0.0
    })
}

/// Contesta a la que ya está decidida, para bien o para mal. Dice si lo ha hecho.
pub(super) fn latir(s: &mut State) -> bool {
    let Some(o) = &s.fuera.oferta else {
        return false;
    };
    if o.descarga.as_deref().is_some_and(|id| llegando(s, id)) {
        if let Some(o) = s.fuera.oferta.take() {
            let _ = o.vuelta.send(Respuesta {
                cogida: true,
                ..Respuesta::si("")
            });
        }
        return true;
    }
    let entrando = s
        .altas
        .get(o.enlace.texto())
        .is_some_and(|a| a.fallo.is_none());
    let cerrado = s.dialogo.is_none() && s.cuadros_detras.is_empty();
    let parada = o
        .descarga
        .as_ref()
        .is_some_and(|id| s.motivos.contains_key(id));
    let dejada = o.preguntada && cerrado && !entrando && o.descarga.is_none();
    if !(dejada || parada || o.vuelta.is_closed() || Instant::now() >= o.hasta) {
        return false;
    }
    if let Some(o) = s.fuera.oferta.take() {
        no(o.vuelta);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Dialogo;
    use undaload_engines::directa::Archivo;
    use undaload_engines::{EngineKind, Transferencia};

    const URL: &str = "https://a.example/linux.iso";

    fn ofrecer(s: &mut State, enlace: &str) -> oneshot::Receiver<Respuesta> {
        let (vuelta, espera) = oneshot::channel();
        llega(s, enlace.to_owned(), Some(5_000), vuelta);
        espera
    }

    fn preguntada() -> (State, oneshot::Receiver<Respuesta>) {
        let mut s = State::default();
        let espera = ofrecer(&mut s, URL);
        let numero = s.fuera.oferta.as_ref().expect("se mira").numero;
        assert!(s.dialogo.is_none(), "antes de mirarla no se enseña");
        mirada(&mut s, numero, true);
        assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == URL));
        assert!(!latir(&mut s));
        (s, espera)
    }

    fn bajando(progreso: f64) -> Transferencia {
        Transferencia {
            infohash: "directa:a".into(),
            nombre: "linux.iso".into(),
            progreso,
            estado: EstadoDescarga::Descargando,
            tamano: Some(5_000),
            motor: EngineKind::Directa,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn cogida(espera: &mut oneshot::Receiver<Respuesta>) -> bool {
        espera.try_recv().expect("contestada").cogida
    }

    /// Lo único que hace que el navegador lo deje es que aquí ya esté entrando.
    #[test]
    fn solo_se_queda_con_ella_cuando_ya_esta_llegando() {
        let (mut s, mut espera) = preguntada();
        super::super::aceptada(&mut s, "https://a.example/otra", "directa:x");
        assert!(espera.try_recv().is_err(), "esa era otra");
        s.dialogo = None;
        super::super::aceptada(&mut s, URL, "directa:a");
        assert!(!latir(&mut s) && espera.try_recv().is_err(), "aún no llega");
        s.transferencias = vec![bajando(0.0)];
        assert!(!latir(&mut s));
        s.transferencias = vec![bajando(0.2)];
        assert!(latir(&mut s));
        assert!(cogida(&mut espera));
        assert!(s.fuera.oferta.is_none());

        // Aceptada, pero su servidor no la da dos veces.
        let (mut s, mut espera) = preguntada();
        s.dialogo = None;
        super::super::aceptada(&mut s, URL, "directa:a");
        s.transferencias = vec![bajando(0.0)];
        s.motivos
            .insert("directa:a".into(), "El enlace ya no vale".into());
        assert!(latir(&mut s));
        assert!(!cogida(&mut espera));
    }

    /// Lo mismo aceptándola en el cuadro, como la persona: el alta entra con la dirección que se ofreció.
    #[test]
    fn aceptarla_en_el_cuadro_es_lo_que_la_entrega() {
        use crate::paginas::{Pagina, QueHay};
        let (mut s, mut espera) = preguntada();
        let hay = QueHay::Archivo {
            nombre: Some("linux.iso".into()),
            tamano: Some(5_000),
            sha256: None,
            google_sin_analizar: false,
        };
        s.pagina = Some(Pagina::nueva(URL.to_owned(), Some(Ok(hay))));
        runtime::anadir(&mut s);
        assert!(s.dialogo.is_none());
        assert_eq!(s.altas.keys().collect::<Vec<_>>(), [URL]);
        assert!(!latir(&mut s), "está entrando");
        let resultado = Ok("directa:a".to_owned());
        runtime::aplicar(
            &mut s,
            runtime::Evento::Alta {
                clave: URL.to_owned(),
                resultado,
            },
        );
        assert!(!latir(&mut s) && espera.try_recv().is_err());
        s.transferencias = vec![bajando(0.2)];
        assert!(latir(&mut s) && cogida(&mut espera));
    }

    #[test]
    fn si_se_cierra_el_cuadro_o_no_hay_nadie_sigue_el_navegador() {
        let (mut s, mut espera) = preguntada();
        s.dialogo = None;
        assert!(latir(&mut s));
        assert!(!cogida(&mut espera));

        let (mut s, mut espera) = preguntada();
        s.fuera.oferta.as_mut().unwrap().hasta = Instant::now();
        assert!(latir(&mut s));
        assert!(!cogida(&mut espera));
        assert!(s.dialogo.is_some(), "el cuadro sigue ahí por si vuelve");

        // El navegador la ha dejado antes.
        let (mut s, espera) = preguntada();
        drop(espera);
        assert!(latir(&mut s));
    }

    #[test]
    fn lo_que_aqui_no_se_puede_bajar_igual_no_se_ensena() {
        let mut s = State::default();
        let mut espera = ofrecer(&mut s, URL);
        let numero = s.fuera.oferta.as_ref().unwrap().numero;
        mirada(&mut s, numero + 1, true);
        assert!(s.dialogo.is_none(), "esa era de otra");
        mirada(&mut s, numero, false);
        assert!(!cogida(&mut espera) && s.dialogo.is_none());
        for no in [
            "http://a.example/linux.iso",
            "https://yo:secreta@a.example/linux.iso",
            "/Users/yo/linux.iso",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "nada",
        ] {
            assert!(!cogida(&mut ofrecer(&mut s, no)), "{no}");
            assert!(s.fuera.oferta.is_none());
        }
        let archivo = |tamano| {
            Sondeo::Archivo(Archivo {
                nombre: None,
                tamano,
            })
        };
        assert!(es_lo_mismo(&archivo(Some(5)), Some(5)));
        for (hay, tamano) in [
            (archivo(Some(4)), Some(5)),
            (archivo(None), Some(5)),
            (archivo(None), None),
            (Sondeo::Pagina, Some(5)),
            (Sondeo::ConPuerta, Some(5)),
            (Sondeo::Rechazo(403), Some(5)),
        ] {
            assert!(!es_lo_mismo(&hay, tamano), "{hay:?}");
        }
    }

    /// Una cada vez, y nunca encima de otro cuadro.
    #[test]
    fn no_se_pone_encima_de_nada() {
        let (mut s, _espera) = preguntada();
        assert!(!cogida(&mut ofrecer(&mut s, "https://a.example/otro.iso")));
        let mut s = State::default();
        s.abrir(Dialogo::Ayuda);
        assert!(!cogida(&mut ofrecer(&mut s, URL)));
        assert!(matches!(s.dialogo, Some(Dialogo::Ayuda)));
    }
}
