//! Las cuentas de la persona en otros sitios: conectarlas, comprobarlas, quitarlas y seguir con lo que
//! las esperaba.
//!
//! La clave va del campo al Llavero y a [`Cuentas`], que es quien se la da al motor para su propio sitio.
//! No pasa por ningún [`Evento`], ni por los ajustes, ni por nada que se escriba o se le cuente al
//! asistente. En los ajustes solo queda con qué nombre se entró.

use std::collections::HashMap;
use std::time::Duration;

use rune::{TextEdit, Tx};
use undaload_sources::cuentas::{Clave, Cuenta, Cuentas, Falta, Que, Sitio};

use crate::consultor::InfraRed;
use crate::errores::Sujeto;
use undaload_engines::fallos::Diciendo as _;

use crate::navegador::puente::{abrir_web, se_abre_la_web};
use crate::quitadas::{self, Suya};
use crate::runtime::{Evento, LLAVERO, Orden, preferir};
use crate::state::{Dialogo, Pantalla, State, Tono};

/// Lo que se espera al sitio para saber de quién es una clave.
const PLAZO: Duration = Duration::from_secs(20);

textos! { /// Dicho al ir a usar una cuenta con la búsqueda privada puesta.
pub const CALLADAS: &str =
    t!("Con la búsqueda privada no se usa ninguna cuenta: diría quién eres. Apágala para conectarla"); }

/// Abre el cuadro y, detrás, la página donde se crea la clave.
pub fn conectar(s: &mut State, sitio: Sitio, tx: &mut Tx) {
    if sitio.se_entra() {
        crate::compras::entrar::entrar(s, tx);
        return;
    }
    if callada(s, sitio) {
        s.avisar(Tono::Mal(Sujeto::LaApp), *CALLADAS);
        return;
    }
    s.abrir(Dialogo::Cuenta {
        sitio,
        clave: TextEdit::new("").secure(),
        comprobando: false,
        fallo: None,
    });
    // Si hay delante otro cuadro con algo escrito, este no ha salido.
    if matches!(&s.dialogo, Some(Dialogo::Cuenta { sitio: suyo, .. }) if *suyo == sitio) {
        abrir_pagina(s, sitio, tx);
    }
}

/// Abre otra vez esa página.
pub fn abrir_pagina(s: &mut State, sitio: Sitio, tx: &mut Tx) {
    abrir_web(s, sitio.pagina_para_crearla(), tx);
}

/// Mira de quién es la clave pegada y, si vale, la guarda.
pub fn comprobar(s: &mut State) {
    let privada = s.preferencias.privada;
    let Some(Dialogo::Cuenta {
        sitio,
        clave,
        comprobando,
        fallo,
    }) = &mut s.dialogo
    else {
        return;
    };
    if *comprobando {
        return;
    }
    let sitio = *sitio;
    if privada && !sitio.tambien_en_privado() {
        *fallo = Some((*CALLADAS).to_owned());
        return;
    }
    let nueva = match Clave::nueva(&clave.text) {
        Ok(nueva) => nueva,
        Err(motivo) => {
            *fallo = Some(motivo.to_owned());
            return;
        }
    };
    *comprobando = true;
    *fallo = None;
    quitadas::adelantar(s, sitio.en_el_llavero());
    let (buzon, llavero, cuentas) = (s.entorno.buzon(), s.entorno.llavero(), s.entorno.cuentas());
    let infra = s.entorno.infra();
    s.entorno.lanzar(async move {
        let fin = async {
            let cuenta = de_quien_es(&infra, sitio, &nueva).await?;
            // El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
            let guardar = nueva.clone();
            let guardada = tokio::task::spawn_blocking(move || {
                llavero.write_account(
                    LLAVERO,
                    sitio.en_el_llavero(),
                    guardar.en_claro().as_bytes(),
                )
            })
            .await;
            if crate::runtime::sin_guardar(guardada) {
                return Err(t!("No se pudo guardar la clave en el Llavero").to_owned());
            }
            cuentas.poner(sitio, nueva);
            Ok(cuenta)
        }
        .await;
        buzon.enviar(Evento::Cuenta(sitio, fin));
    });
}

/// Pregunta al propio sitio, sin seguir ninguna redirección y sin dejarlo en la caché.
async fn de_quien_es(infra: &InfraRed, sitio: Sitio, clave: &Clave) -> Result<Cuenta, String> {
    let red = infra.para_una_cuenta(sitio, PLAZO, Some(1024 * 1024));
    // El motivo de la red no se enseña: solo interesa que no se ha podido.
    let respuesta = red.get_no_redirect(sitio.pregunta(clave)).await.diciendo(
        "cuentas",
        &tf!("No se pudo conectar con {}", sitio.nombre()),
    )?;
    sitio.leer_cuenta(respuesta.status, &respuesta.body_text())
}

/// Ya se sabe de quién es la clave, o que no vale.
pub(crate) fn recibir(s: &mut State, sitio: Sitio, fin: Result<Cuenta, String>) {
    let cuadro = match &mut s.dialogo {
        Some(Dialogo::Cuenta {
            sitio: suyo,
            comprobando,
            fallo,
            clave,
        }) if *suyo == sitio => Some((comprobando, fallo, clave)),
        _ => None,
    };
    let cuenta = match (fin, cuadro) {
        (Err(motivo), Some((comprobando, fallo, _))) => {
            *comprobando = false;
            *fallo = Some(motivo);
            return;
        }
        // Se cerró el cuadro: la persona cambió de idea.
        (Err(_), None) => return,
        (Ok(_), None) => {
            olvidar(s, sitio);
            return;
        }
        (Ok(cuenta), Some((_, _, clave))) => {
            *clave = TextEdit::new("").secure();
            cuenta
        }
    };
    s.dialogo = None;
    s.avisos_de_cuentas.remove(&sitio);
    let buscando = s.busqueda.is_some()
        && s.categoria == Some(undaload_sources::Category::Modelos)
        && sitio == Sitio::Civitai;
    if let Some(aviso) = cuenta.aviso {
        s.avisos_de_cuentas.insert(sitio, aviso);
    }
    let nombre = cuenta.nombre.clone();
    preferir(s, |p| {
        p.cuentas.insert(sitio.id().to_owned(), nombre);
    });
    s.avisar_de(
        Tono::Bien,
        tf!("Tu cuenta de {} ya está conectada", sitio.nombre()),
        &cuenta.nombre,
    );
    crate::explorar::al_cambiar_de_cuenta(s, sitio);
    if sitio == Sitio::VirusTotal {
        crate::llegar::opinion::al_conectar(s);
    }
    if buscando {
        // Lo que se estaba buscando, ahora también en este sitio.
        crate::runtime::repetir(s);
    }
    if Sitio::DE_SUBTITULOS.contains(&sitio)
        && s.cine.panel == Some(crate::reproduccion::cine::Panel::Traer)
    {
        // Se conectó para esto.
        crate::reproduccion::traer::buscar(s);
    }
    al_conectar(s, sitio);
}

/// Sigue con lo que esperaba a esa cuenta.
pub(crate) fn al_conectar(s: &mut State, sitio: Sitio) {
    seguir_con(s, |f| {
        f.sitio == sitio
            && matches!(
                f.que,
                Que::SinCuenta | Que::Caducada | Que::SinPermiso | Que::Condiciones
            )
    });
}

/// Quita una cuenta. Su clave se deja de usar ya, y se borra de este Mac cuando ya no se puede devolver.
pub fn quitar(s: &mut State, sitio: Sitio) {
    if sitio.se_entra() {
        crate::compras::entrar::salir(s);
        return;
    }
    let Some(nombre) = s.preferencias.cuentas.get(sitio.id()).cloned() else {
        olvidar(s, sitio);
        return;
    };
    let suya = Suya::Cuenta {
        sitio,
        nombre,
        clave: s.entorno.cuentas().quitar(sitio),
        aviso: s.avisos_de_cuentas.remove(&sitio),
    };
    let texto = tf!(
        "Cuenta quitada. Su clave se borra al irse este aviso; en {} puedes borrarla del todo",
        sitio.nombre()
    );
    quitadas::poner(s, suya, texto, String::new(), |p| {
        p.cuentas.remove(sitio.id());
    });
    crate::explorar::al_cambiar_de_cuenta(s, sitio);
}

/// Se ha deshecho el quitarla. Sin la clave, se está leyendo del Llavero.
pub(crate) fn repuesta(
    s: &mut State,
    sitio: Sitio,
    clave: Option<Clave>,
    aviso: Option<&'static str>,
) {
    if let Some(clave) = clave {
        s.entorno.cuentas().poner(sitio, clave);
    }
    if let Some(aviso) = aviso {
        s.avisos_de_cuentas.insert(sitio, aviso);
    }
    crate::explorar::al_cambiar_de_cuenta(s, sitio);
    al_conectar(s, sitio);
}

pub(crate) fn olvidar(s: &mut State, sitio: Sitio) {
    s.entorno.cuentas().quitar(sitio);
    crate::runtime::olvidar_del_llavero(s, sitio.en_el_llavero(), t!("Su clave"));
}

/// Con qué nombre se ha entrado en un sitio, si hay cuenta.
pub fn nombre(s: &State, sitio: Sitio) -> Option<&str> {
    s.preferencias.cuentas.get(sitio.id()).map(String::as_str)
}

/// ¿Se puede usar ahora la cuenta de ese sitio?
pub fn lista(s: &State, sitio: Sitio) -> bool {
    nombre(s, sitio).is_some() && !callada(s, sitio)
}

/// ¿No se usa ahora ninguna suya, por la búsqueda privada?
pub fn callada(s: &State, sitio: Sitio) -> bool {
    s.preferencias.privada && !sitio.tambien_en_privado()
}

/// Los sitios de los que hay que leer la clave al abrir.
pub(crate) fn por_leer(cuentas: &std::collections::BTreeMap<String, String>) -> Vec<Sitio> {
    cuentas.keys().filter_map(|id| Sitio::de_id(id)).collect()
}

/// Pone una clave leída del Llavero, si vale como clave.
pub(crate) fn poner_leida(cuentas: &Cuentas, sitio: Sitio, secreto: &str) {
    if let Ok(clave) = Clave::nueva(secreto) {
        cuentas.poner(sitio, clave);
    }
}

/// Lo que hacen falta para seguir con una descarga parada.
pub type Faltas = HashMap<String, (Falta, Option<String>)>;

/// Sigue con las descargas paradas a las que les faltaba algo así.
fn seguir_con(s: &mut State, cual: impl Fn(&Falta) -> bool) {
    let ids: Vec<String> = s
        .faltas
        .iter()
        .filter(|(_, (falta, _))| cual(falta))
        .map(|(id, _)| id.clone())
        .collect();
    for id in ids {
        s.faltas.remove(&id);
        s.motivos.remove(&id);
        crate::runtime::seguir_en_silencio(s, Orden::Seguir, &id);
    }
}

/// Ha dejado de haber búsqueda privada: lo que se paró por ella puede seguir.
pub(crate) fn al_dejar_de_callar(s: &mut State) {
    seguir_con(s, |f| f.que == Que::Callada);
}

/// Cómo se llama el botón que arregla lo que falta.
pub fn arreglo(falta: Falta) -> &'static str {
    match falta.que {
        Que::SinPermiso if falta.sitio.se_entra() => t!("Ver tus compras"),
        Que::SinCuenta | Que::SinPermiso => t!("Conectar tu cuenta"),
        Que::Caducada => t!("Conectar otra vez"),
        Que::Condiciones => t!("Ver sus condiciones"),
        Que::PorAprobar => t!("Ver en su página"),
        Que::Callada => t!("Ir a Ajustes"),
    }
}

/// Hace lo que falta para una descarga: conectar la cuenta o abrir la página donde se arregla. Nada se
/// acepta en nombre de la persona.
pub fn arreglar(s: &mut State, falta: Falta, pagina: Option<&str>, tx: &mut Tx) {
    match falta.que {
        Que::SinPermiso if falta.sitio.se_entra() => crate::compras::ir(s),
        Que::SinPermiso if falta.sitio == Sitio::Civitai => ver(s, pagina, tx),
        Que::SinCuenta | Que::Caducada | Que::SinPermiso => conectar(s, falta.sitio, tx),
        Que::Condiciones | Que::PorAprobar => ver(s, pagina, tx),
        Que::Callada => s.ir_a(Pantalla::Ajustes),
    }
}

fn ver(s: &mut State, pagina: Option<&str>, tx: &mut Tx) {
    let Some(pagina) = pagina else {
        return s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se pudo abrir el navegador"),
        );
    };
    // Si no se ha abierto, no hay nada que haya podido aceptar.
    s.fuera_a_aceptar = se_abre_la_web(s, pagina, tx);
}

/// Mira si la persona ha vuelto de aceptar algo en el navegador: entonces se prueba otra vez, sola.
pub(crate) fn latir(s: &mut State) -> bool {
    let en_foco = s.oceano.en_foco.get();
    let vuelve = !std::mem::replace(&mut s.con_foco_antes, en_foco) && en_foco;
    if !(vuelve && std::mem::take(&mut s.fuera_a_aceptar)) {
        return false;
    }
    seguir_con(s, |f| {
        matches!(f.que, Que::Condiciones | Que::PorAprobar)
            || f.que == Que::SinPermiso && f.sitio == Sitio::Civitai
    });
    crate::explorar::al_volver(s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin haber podido abrir la página, volver a la app no puede tomarse por haber dicho que sí.
    #[test]
    fn si_la_pagina_no_se_abre_no_se_da_por_aceptada() {
        let mut s = State::default();
        // Con la búsqueda privada y sin Tor, el navegador no se abre.
        s.preferencias.privada = true;
        s.tor = undaload_sources::red_privada::EstadoTor::Fallo("no contesta".to_owned());
        let mut tx = Tx::default();
        ver(&mut s, Some("https://huggingface.co/a/b"), &mut tx);
        assert!(!s.fuera_a_aceptar && s.aviso.is_some());
        let mut s = State::default();
        let _ordenes =
            crate::navegador::puente::de_mentira(&mut s, undaload_navega::dicho::Por::Normal);
        ver(&mut s, Some("https://huggingface.co/a/b"), &mut tx);
        assert!(s.fuera_a_aceptar);
    }

    const SECRETA: &str = "hf_muysecreta";

    fn con_cuadro(clave: &str) -> State {
        State {
            dialogo: Some(Dialogo::Cuenta {
                sitio: Sitio::HuggingFace,
                clave: TextEdit::new(clave),
                comprobando: false,
                fallo: None,
            }),
            ..State::default()
        }
    }

    fn fallo(s: &State) -> Option<&str> {
        match &s.dialogo {
            Some(Dialogo::Cuenta { fallo, .. }) => fallo.as_deref(),
            _ => None,
        }
    }

    #[test]
    fn lo_que_no_es_una_clave_no_sale_a_la_red() {
        for mala in ["", "https://huggingface.co/settings/tokens", "dos palabras"] {
            let mut s = con_cuadro(mala);
            comprobar(&mut s);
            assert!(fallo(&s).is_some(), "{mala}");
            assert!(matches!(
                s.dialogo,
                Some(Dialogo::Cuenta {
                    comprobando: false,
                    ..
                })
            ));
        }
        let mut s = con_cuadro(SECRETA);
        s.preferencias.privada = true;
        comprobar(&mut s);
        assert!(fallo(&s).unwrap().contains("búsqueda privada"));
    }

    /// La de Civitai se usa también en privado; las demás se callan.
    #[test]
    fn en_privado_solo_se_usa_la_de_civitai() {
        let mut s = State::default();
        for sitio in Sitio::TODOS {
            s.preferencias
                .cuentas
                .insert(sitio.id().to_owned(), "ola".to_owned());
            s.entorno
                .cuentas()
                .poner(sitio, Clave::nueva(SECRETA).unwrap());
        }
        assert!(Sitio::TODOS.into_iter().all(|x| lista(&s, x)));
        s.preferencias.privada = true;
        s.entorno.cuentas().callar(true);
        for sitio in Sitio::TODOS {
            let suya = sitio == Sitio::Civitai;
            assert_eq!(lista(&s, sitio), suya, "{}", sitio.nombre());
            assert_eq!(s.entorno.cuentas().clave_de(sitio).is_some(), suya);
        }
        s.preferencias.cuentas.clear();
        assert!(!lista(&s, Sitio::Civitai), "sin ponerla, no se pregunta");
    }

    #[test]
    fn al_conectar_se_dice_quien_es_y_la_clave_no_queda_a_la_vista() {
        let mut s = con_cuadro(SECRETA);
        let cuenta = Cuenta {
            nombre: "ola".into(),
            aviso: None,
        };
        recibir(&mut s, Sitio::HuggingFace, Ok(cuenta));
        assert!(s.dialogo.is_none());
        assert_eq!(nombre(&s, Sitio::HuggingFace), Some("ola"));
        let guardado = serde_json::to_string(&s.preferencias).unwrap();
        assert!(guardado.contains("ola") && !guardado.contains(SECRETA));
        quitar(&mut s, Sitio::HuggingFace);
        assert_eq!(nombre(&s, Sitio::HuggingFace), None);
        assert!(s.entorno.cuentas().conectadas().is_empty());
    }

    #[test]
    fn si_no_vale_se_queda_el_cuadro_con_el_motivo() {
        let mut s = con_cuadro(SECRETA);
        recibir(&mut s, Sitio::HuggingFace, Err("no la reconoce".into()));
        assert_eq!(fallo(&s), Some("no la reconoce"));
        // La de otro sitio no toca este cuadro.
        recibir(&mut s, Sitio::Civitai, Err("otra cosa".into()));
        assert_eq!(fallo(&s), Some("no la reconoce"));
    }

    #[test]
    fn si_se_cierra_mientras_se_comprueba_no_queda_nada_guardado() {
        let mut s = State::default();
        let clave = Clave::nueva(SECRETA).unwrap();
        s.entorno.cuentas().poner(Sitio::HuggingFace, clave);
        let cuenta = Cuenta {
            nombre: "ola".into(),
            aviso: None,
        };
        recibir(&mut s, Sitio::HuggingFace, Ok(cuenta));
        assert!(s.entorno.cuentas().conectadas().is_empty());
        assert_eq!(nombre(&s, Sitio::HuggingFace), None);
    }

    #[test]
    fn cada_cosa_que_falta_tiene_su_boton() {
        for que in [
            Que::SinCuenta,
            Que::Caducada,
            Que::SinPermiso,
            Que::Condiciones,
            Que::PorAprobar,
            Que::Callada,
        ] {
            for sitio in Sitio::TODOS {
                assert!(!arreglo(Falta { sitio, que }).is_empty());
            }
        }
    }

    #[test]
    fn al_volver_de_aceptar_se_sigue_y_solo_con_lo_que_tocaba() {
        let mut s = State::default();
        let falta = |que| {
            (
                Falta {
                    sitio: Sitio::HuggingFace,
                    que,
                },
                None,
            )
        };
        s.faltas.insert("directa:a".into(), falta(Que::Condiciones));
        s.faltas.insert("directa:b".into(), falta(Que::SinCuenta));
        s.oceano.en_foco.set(false);
        s.fuera_a_aceptar = true;
        assert!(!latir(&mut s), "aún está en el navegador");
        s.oceano.en_foco.set(true);
        assert!(latir(&mut s));
        assert_eq!(s.faltas.keys().collect::<Vec<_>>(), ["directa:b"]);
        assert!(!latir(&mut s), "una vez por ida");
    }
}
