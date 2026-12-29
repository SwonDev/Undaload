//! Cómo está la conexión, dicho una sola vez: lo que pone el pie de la barra lateral y, al pulsarlo,
//! por qué y cómo se arregla. Solo cuenta lo primero que de verdad frena.

use undaload_brain::acciones::Panel;
use undaload_engines::linea::Respiro;
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia, salud};
use undaload_sources::net::proxy::SIN_LISTO;

use crate::errores::Sujeto;
use crate::formato;
use crate::preferencias::{Cuando, Horas};
use crate::runtime;
use crate::state::{Delante, Dialogo, Llegan, Pantalla, State, Tono};
use crate::vista::ajustes;

/// Por debajo de esto, una descarga de una web va despacio.
pub(crate) const SERVIDOR_LENTO: u64 = 100_000;

/// Lo que resuelve cada causa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arreglo {
    AjustesDeRed,
    ElegirRed,
    CambiarProxy,
    QuitarLimite,
    QuitarTranquilo,
    QuitarHorario,
    BajarAhora,
    AbrirPuerto,
    /// El de ahora es de otro aparato.
    OtroPuerto,
    VerDescargas,
    Comprobar,
    QueHacer,
}

impl Arreglo {
    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::AjustesDeRed => t!("Abrir los ajustes de red"),
            Self::ElegirRed => t!("Elegir"),
            Self::CambiarProxy => t!("Ver el proxy"),
            Self::QuitarLimite => t!("Quitar el límite"),
            Self::QuitarTranquilo => t!("Quitar el modo tranquilo"),
            Self::QuitarHorario => t!("Quitar el horario"),
            Self::BajarAhora => t!("Descargar a cualquier hora"),
            Self::AbrirPuerto => t!("Abrir el puerto"),
            Self::OtroPuerto => t!("Usar otro puerto"),
            Self::VerDescargas => t!("Ver las descargas"),
            Self::Comprobar => t!("Comprobar otra vez"),
            Self::QueHacer => t!("Ver qué hacer"),
        }
    }
}

/// Cuánto pesa lo que pasa, para el color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gravedad {
    Bien,
    Normal,
    Aviso,
}

/// Lo que se enseña de la conexión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conexion {
    /// Lo que dice el pie, en pocas palabras. Con dos partes que van distinto, una frase cada una ([`renglones`]).
    pub texto: &'static str,
    pub gravedad: Gravedad,
    /// La frase con la causa.
    pub causa: String,
    /// Por qué no llegan de fuera, si es eso: lo que dijo el router y lo que se puede hacer.
    pub motivo: Option<String>,
    pub arreglo: Option<Arreglo>,
}

/// Cada parte, en su renglón: «Torrents, abiertos» y «eD2k, limitado».
#[must_use]
pub fn renglones(texto: &'static str) -> Vec<&'static str> {
    let punto = ['.', '。'];
    texto
        .split(punto)
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .collect()
}

/// Cómo están los torrents y eD2k, sin dar por bueno ni por malo lo que nadie ha comprobado.
fn por_partes(torrents: Llegan, ed2k: Option<Llegan>) -> (&'static str, Gravedad) {
    use Llegan::{No, NoConsta, Si};
    let texto = match (torrents, ed2k) {
        (Si, None | Some(Si)) => return (t!("Conexión completa"), Gravedad::Bien),
        (Si, Some(No)) => t!("Torrents, abiertos. eD2k, limitado"),
        (Si, Some(NoConsta)) => t!("Torrents, abiertos. eD2k, sin comprobar"),
        (No, None) => t!("Torrents, limitados"),
        (No, Some(Si)) => t!("Torrents, limitados. eD2k, abierto"),
        (No, Some(No)) => t!("Torrents y eD2k, limitados"),
        (No, Some(NoConsta)) => t!("Torrents, limitados. eD2k, sin comprobar"),
        (NoConsta, None) => t!("Torrents, sin comprobar"),
        (NoConsta, Some(Si)) => t!("Torrents, sin comprobar. eD2k, abierto"),
        (NoConsta, Some(No)) => t!("Torrents, sin comprobar. eD2k, limitado"),
        (NoConsta, Some(NoConsta)) => t!("Torrents y eD2k, sin comprobar"),
    };
    let cerrado = torrents == No || ed2k == Some(No);
    let gravedad = if cerrado {
        Gravedad::Aviso
    } else {
        Gravedad::Normal
    };
    (texto, gravedad)
}

/// Qué se nota de que no lleguen. Lo primero, que se puede descargar.
fn que_se_nota(torrents: Llegan, ed2k: Option<Llegan>) -> &'static str {
    use Llegan::{No, NoConsta};
    match (torrents, ed2k) {
        (No, Some(No) | None) => t!(
            "Puedes descargar igual. Como otros no llegan a tu Mac, algunas descargas irán más despacio."
        ),
        (No, _) => t!(
            "Puedes descargar igual. A los torrents no les llega gente de fuera, y algunos irán más despacio."
        ),
        (_, Some(No)) => t!(
            "Puedes descargar igual. En eD2k otros no llegan a tu Mac, y algunas descargas irán más despacio."
        ),
        (NoConsta, Some(NoConsta)) => {
            t!("Puedes descargar igual. Aún no se sabe si otros llegan a tu Mac.")
        }
        (NoConsta, _) => {
            t!("Puedes descargar igual. Falta saber si otros llegan a tus torrents.")
        }
        _ => t!("Puedes descargar igual. Aún no se sabe si en eD2k otros llegan a tu Mac."),
    }
}

pub(crate) fn activas(s: &State) -> impl Iterator<Item = &Transferencia> {
    s.transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Descargando && !t.comprobando)
}

/// Lo que limita ahora la bajada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Freno {
    Limite,
    Horario,
    Tranquilo,
}

/// De lo que haya puesto, lo más bajo: quitar otra cosa no la haría ir más deprisa. Con su cifra, si consta.
pub(crate) fn freno(s: &State) -> Option<(Option<u64>, Freno)> {
    let p = &s.preferencias;
    let limite = (p.bajada_kib > 0).then(|| u64::from(p.bajada_kib) * 1024);
    let horario = s
        .por_horario
        .then(|| p.franja_lenta()?.bajada)
        .flatten()
        .map(|b| u64::from(b.get()));
    // Mientras no conste su cifra se cuenta lo que deja sin haber medido nada, un poco por debajo del
    // horario: quitar solo el horario no serviría.
    let tranquilo = s.tranquilo.then(|| {
        s.tope_tranquilo
            .map_or((1 << 20) - 1, |t| u64::from(t.get()))
    });
    [
        (limite, Freno::Limite),
        (horario, Freno::Horario),
        (tranquilo, Freno::Tranquilo),
    ]
    .into_iter()
    .filter_map(|(tope, freno)| Some((tope?, freno)))
    .min_by_key(|(tope, _)| *tope)
    .map(|(tope, freno)| {
        let consta = freno != Freno::Tranquilo || s.tope_tranquilo.is_some();
        (consta.then_some(tope), freno)
    })
}

/// El estado de la conexión ahora mismo.
#[must_use]
pub fn de(s: &State) -> Conexion {
    let dicho = |texto, gravedad, causa: String, arreglo| Conexion {
        texto,
        gravedad,
        causa,
        motivo: None,
        arreglo,
    };
    let p = &s.preferencias;
    if s.sin_red {
        return dicho(
            t!("Sin conexión"),
            Gravedad::Aviso,
            t!("Este Mac no está conectado a ninguna red. Las descargas seguirán solas cuando vuelva.")
                .to_owned(),
            Some(Arreglo::AjustesDeRed),
        );
    }
    if p.interfaz == RED_POR_ELEGIR {
        return dicho(
            t!("En pausa"),
            Gravedad::Aviso,
            t!("Todo está en pausa hasta que digas si descargas por una VPN.").to_owned(),
            Some(Arreglo::ElegirRed),
        );
    }
    if crate::la_vpn::falta(p) {
        return dicho(
            t!("Sin tu VPN"),
            Gravedad::Aviso,
            tf!(
                "«{}» no está conectada, y por fuera de ella no sale nada. Las descargas seguirán solas cuando vuelva.",
                crate::la_vpn::dicha(p)
            ),
            Some(Arreglo::ElegirRed),
        );
    }
    if p.proxy.encendido {
        let motivo = match s.fallo_proxy {
            Some(f) => Some(f.dicho()),
            None if s.entorno.proxy_puesto.as_deref() == Some(SIN_LISTO) => {
                Some(t!("no se ha podido leer su contraseña del Llavero"))
            }
            None => None,
        };
        if let Some(motivo) = motivo {
            return dicho(
                t!("Sin salida"),
                Gravedad::Aviso,
                tf!(
                    "Has elegido salir por un proxy, y {motivo}. Por fuera de él no sale nada: las descargas \
                     seguirán solas cuando vuelva."
                ),
                Some(Arreglo::CambiarProxy),
            );
        }
    }
    if s.fuera_de_hora
        && !s.cola.is_empty()
        && let Some(tramo) = p.tramo_de_bajar()
    {
        return dicho(
            t!("Esperando la hora"),
            Gravedad::Normal,
            tf!(
                "Solo se descarga {}, como elegiste en Ajustes. Lo que esperas empezará solo.",
                tramo.dicho()
            ),
            Some(Arreglo::BajarAhora),
        );
    }
    // Explica todo lo demás que falle.
    if let Some(filtrada) = s.puertos.as_ref().filter(|p| p.filtrada)
        && !s.comprobando_puertos
    {
        return dicho(
            t!("Red con filtro"),
            Gravedad::Aviso,
            filtrada.texto.clone(),
            Some(Arreglo::Comprobar),
        );
    }
    // El Mac dice que hay red, pero algo no ha podido salir: tampoco está todo bien.
    if let Some(t) = s.transferencias.iter().find(|t| {
        !t.terminada()
            && s.motivos
                .get(&t.infohash)
                .is_some_and(|m| salud::sin_conexion(m))
    }) {
        return dicho(
            t!("Conexión con fallos"),
            Gravedad::Aviso,
            tf!(
                "«{}» se ha parado porque no se pudo conectar. Seguirá sola.",
                formato::titulo(&t.nombre)
            ),
            Some(Arreglo::VerDescargas),
        );
    }
    // El rótulo sigue diciendo cómo están las puertas; la causa, lo que frena.
    let (texto, gravedad) = match &s.puertos {
        _ if s.comprobando_puertos => (t!("Preparando la conexión"), Gravedad::Normal),
        // Lo ha elegido la persona, y no hay nada que arreglar en el router.
        Some(puertos) if puertos.delante == Some(Delante::PorOtroLado) => {
            (t!("Conectado"), Gravedad::Normal)
        }
        Some(puertos) => {
            let partes = puertos.partes;
            por_partes(partes.torrents, partes.ed2k.filter(|_| p.ed2k))
        }
        None => (t!("Conectado"), Gravedad::Normal),
    };
    let freno = freno(s).map(|(_, freno)| freno);
    if freno == Some(Freno::Limite) {
        let tope = formato::tope(u64::from(p.bajada_kib) * 1024);
        return dicho(
            texto,
            gravedad,
            tf!("Tienes puesto un límite de descarga de {tope} en Ajustes."),
            Some(Arreglo::QuitarLimite),
        );
    }
    let tope = s
        .tope_tranquilo
        .map(|t| {
            tf!(
                ": entre todas bajan como mucho a {}",
                formato::tope(u64::from(t.get()))
            )
        })
        .unwrap_or_default();
    if freno == Some(Freno::Tranquilo) {
        return dicho(
            texto,
            gravedad,
            tf!("Has activado el modo tranquilo para no estorbar{tope}."),
            Some(Arreglo::QuitarTranquilo),
        );
    }
    if freno == Some(Freno::Horario) {
        return dicho(
            texto,
            gravedad,
            tf!(
                "Va despacio por el horario que elegiste en Ajustes, «{}».",
                p.nombre_del_horario()
            ),
            Some(Arreglo::QuitarHorario),
        );
    }
    if s.respiro == Respiro::DejaSitio {
        return dicho(
            texto,
            gravedad,
            t!("Otro programa o alguien de casa está usando tu conexión: las descargas van más despacio para dejarle \
             sitio y volverán solas a toda velocidad.")
                .to_owned(),
            None,
        );
    }
    if let Some(mudanza) = s
        .puertos
        .as_ref()
        .filter(|puertos| !puertos.bien)
        .and_then(|puertos| puertos.mudanza.as_ref())
    {
        return dicho(
            texto,
            gravedad,
            crate::puertos::contar_mudanza(mudanza),
            Some(Arreglo::QueHacer),
        );
    }
    if let Some(puertos) = &s.puertos
        && puertos.delante != Some(Delante::PorOtroLado)
    {
        let partes = puertos.partes;
        let ed2k = partes.ed2k.filter(|_| p.ed2k);
        let (_, como) = por_partes(partes.torrents, ed2k);
        if como != Gravedad::Bien {
            let arreglo = match como {
                _ if partes.ocupado.is_some() => Arreglo::OtroPuerto,
                Gravedad::Aviso => Arreglo::AbrirPuerto,
                _ if puertos.guia.is_some() => Arreglo::QueHacer,
                _ => Arreglo::Comprobar,
            };
            return Conexion {
                texto,
                gravedad,
                causa: que_se_nota(partes.torrents, ed2k).to_owned(),
                motivo: Some(puertos.texto.clone()),
                arreglo: Some(arreglo),
            };
        }
    }
    let sola = activas(s).find(|t| {
        matches!(t.motor, EngineKind::Rqbit | EngineKind::Amule)
            && t.pares == Some(0)
            && t.velocidad.unwrap_or(0) == 0
    });
    if let Some(t) = sola {
        return dicho(
            texto,
            gravedad,
            tf!(
                "«{}» no avanza porque ahora mismo nadie la comparte. Se sigue buscando.",
                formato::titulo(&t.nombre)
            ),
            Some(Arreglo::VerDescargas),
        );
    }
    let lenta = activas(s).find(|t| {
        matches!(t.motor, EngineKind::Directa | EngineKind::Video)
            && t.velocidad.is_some_and(|v| v > 0 && v < SERVIDOR_LENTO)
    });
    if let Some(t) = lenta {
        return dicho(
            texto,
            gravedad,
            tf!(
                "La web de «{}» envía despacio: no depende de tu conexión.",
                formato::titulo(&t.nombre)
            ),
            Some(Arreglo::VerDescargas),
        );
    }
    let causa = match texto {
        _ if s.respiro == Respiro::SinCola => {
            t!(
                "Bajas a toda velocidad sin llenar la línea: lo demás que hagas en la red sigue yendo fluido."
            )
        }
        _ if texto == undaload_idioma::texto(t!("Preparando la conexión")) => {
            t!("Se está comprobando si otros pueden conectar con tu Mac.")
        }
        _ if texto == undaload_idioma::texto(t!("Conexión completa")) => {
            t!(
                "Todo en orden: otros pueden conectar con tu Mac, y descargas y compartes sin trabas."
            )
        }
        _ => t!("Hay conexión y no hay nada frenando las descargas."),
    };
    dicho(texto, gravedad, causa.to_owned(), None)
}

/// Abre el cuadro que lo explica.
pub fn explicar(s: &mut State) {
    s.abrir(Dialogo::Conexion);
}

/// Hace lo que ofrece el cuadro.
pub fn arreglar(s: &mut State, arreglo: Arreglo) {
    s.dialogo = None;
    match arreglo {
        Arreglo::AjustesDeRed => {
            if !crate::sistema::abrir_panel(Panel::Red) {
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    t!("No se pudieron abrir los ajustes de macOS"),
                );
            }
        }
        Arreglo::ElegirRed => {
            ajustes::abrir_por(s, ajustes::Apartado::Conexion);
        }
        Arreglo::CambiarProxy => crate::proxy::abrir(s),
        Arreglo::QuitarLimite => {
            runtime::preferir(s, |p| p.bajada_kib = 0);
            runtime::aplicar_limites(s);
            s.avisar(Tono::Bien, t!("Sin límite de descarga"));
        }
        Arreglo::QuitarTranquilo => runtime::alternar_tranquilo(s),
        Arreglo::QuitarHorario => {
            runtime::preferir(s, |p| p.horario = Horas::Nunca);
            runtime::aplicar_limites(s);
            s.por_horario = false;
            s.avisar(Tono::Bien, t!("Ya no va despacio a ninguna hora"));
        }
        Arreglo::BajarAhora => {
            runtime::preferir(s, |p| p.bajar = Cuando::Siempre);
            runtime::aplicar_horas(s);
            s.fuera_de_hora = false;
            s.avisar(Tono::Bien, t!("Se descarga a cualquier hora"));
        }
        Arreglo::AbrirPuerto | Arreglo::Comprobar => runtime::abrir_puertos(s),
        Arreglo::OtroPuerto => runtime::usar_otro_puerto(s),
        Arreglo::VerDescargas => s.ir_a(Pantalla::Descargas),
        Arreglo::QueHacer => s.abrir(Dialogo::Puertos { comprobado: false }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Partes, Puertos};

    fn abierto() -> State {
        State {
            puertos: Some(Puertos {
                bien: true,
                texto: String::new(),
                guia: None,
                falta_permiso: None,
                id_alta: None,
                mudanza: None,
                filtrada: false,
                cortafuegos: false,
                delante: None,
                partes: Partes {
                    torrents: Llegan::Si,
                    ..Partes::default()
                },
            }),
            ..State::default()
        }
    }

    #[test]
    fn sin_red_nunca_dice_que_la_conexion_esta_abierta() {
        let mut s = abierto();
        assert_eq!(de(&s).texto, "Conexión completa");
        s.sin_red = true;
        let c = de(&s);
        assert_eq!(
            (c.texto, c.arreglo),
            ("Sin conexión", Some(Arreglo::AjustesDeRed))
        );
    }

    #[test]
    fn una_descarga_sin_conexion_no_deja_decir_que_esta_abierta() {
        let mut s = abierto();
        s.transferencias = vec![Transferencia {
            infohash: "aa".into(),
            nombre: "Sintel".into(),
            progreso: 10.0,
            estado: EstadoDescarga::Error,
            tamano: None,
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }];
        let motivo = salud::CausaFallo::RedCaida.mensaje_usuario(None);
        s.motivos.insert("aa".into(), motivo);
        assert_eq!(de(&s).texto, "Conexión con fallos");
    }

    #[test]
    fn se_dice_cuando_se_deja_sitio_a_otros() {
        let mut s = abierto();
        s.respiro = Respiro::SinCola;
        let c = de(&s);
        assert!(c.causa.contains("sin llenar la línea"), "{}", c.causa);
        s.respiro = Respiro::DejaSitio;
        let c = de(&s);
        assert!(c.causa.contains("dejarle sitio"), "{}", c.causa);
        assert_eq!((c.texto, c.arreglo), ("Conexión completa", None));
        // Lo que puso la persona pesa más.
        s.preferencias.bajada_kib = 500;
        assert_eq!(de(&s).arreglo, Some(Arreglo::QuitarLimite));
    }

    #[test]
    fn se_cuenta_lo_primero_que_frena_y_como_quitarlo() {
        let mut s = abierto();
        assert_eq!(de(&s).arreglo, None);
        s.por_horario = true;
        s.preferencias.horario = Horas::Jornada;
        let c = de(&s);
        assert!(c.causa.contains("horario"), "{}", c.causa);
        assert_eq!(c.arreglo, Some(Arreglo::QuitarHorario));
        // Lo que puso la persona pesa más que el horario.
        s.tranquilo = true;
        assert!(de(&s).causa.starts_with("Has activado"));
        s.preferencias.bajada_kib = 500;
        assert_eq!(de(&s).arreglo, Some(Arreglo::QuitarLimite));
        arreglar(&mut s, Arreglo::QuitarLimite);
        assert_eq!(s.preferencias.bajada_kib, 0);
    }
}
