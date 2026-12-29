//! Las cuentas que se han quitado y aún se pueden devolver.
//!
//! Se dejan de usar ya, y su aviso ofrece «Deshacer». Del Llavero se borran cuando ese aviso se va o al cerrar la app. En los
//! ajustes solo queda cuál hay que borrar, por si la app muere antes; la clave, nunca.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};

use undaload_cuenta::Sesion;
use undaload_sources::cuentas::{Clave, Sitio};

use crate::errores::{Aviso, Lleva, Sujeto};
use crate::preferencias::Preferencias;
use crate::runtime::{self, preferir};
use crate::state::{State, Tono};
use crate::{accesos, cuentas, cuentas_web};

/// Una que se ha quitado, con lo que hace falta para volver a ponerla.
pub struct Quitada {
    numero: u32,
    suya: Suya,
}

/// De qué es.
pub(crate) enum Suya {
    /// El usuario y la contraseña de un servidor. La contraseña se vuelve a leer del Llavero.
    Acceso { origen: String, usuario: String },
    /// La clave de un sitio en el que se busca. Sin ella no se había leído aún.
    Cuenta {
        sitio: Sitio,
        nombre: String,
        clave: Option<Clave>,
        aviso: Option<&'static str>,
    },
    /// La sesión de una web de vídeos. Sin ella no se había leído aún.
    Web {
        sitio: String,
        sesion: Option<Sesion>,
    },
}

impl std::fmt::Debug for Quitada {
    /// Dentro puede ir una clave: solo se dice cuál es.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quitada")
            .field("numero", &self.numero)
            .field("cuenta", &self.suya.en_el_llavero())
            .finish_non_exhaustive()
    }
}

impl Suya {
    fn en_el_llavero(&self) -> String {
        match self {
            Self::Acceso { origen, .. } => accesos::en_el_llavero(origen),
            Self::Cuenta { sitio, .. } => sitio.en_el_llavero().to_owned(),
            Self::Web { sitio, .. } => cuentas_web::en_el_llavero(sitio),
        }
    }

    /// Lo que se queda en el Llavero si no se puede borrar.
    fn que(&self) -> &'static str {
        match self {
            Self::Acceso { .. } => t!("Su contraseña"),
            Self::Cuenta { .. } => t!("Su clave"),
            Self::Web { .. } => t!("La sesión"),
        }
    }
}

/// Apunta una que ya no se usa y ofrece devolverla. `sin_ella` la quita de los ajustes.
pub(crate) fn poner(
    s: &mut State,
    suya: Suya,
    texto: String,
    detalle: String,
    sin_ella: impl FnOnce(&mut Preferencias),
) {
    static SIGUIENTE: AtomicU32 = AtomicU32::new(1);
    let numero = SIGUIENTE.fetch_add(1, Ordering::Relaxed);
    preferir(s, |p| {
        sin_ella(p);
        // Si la app muere antes de borrarla, se borra al volver a abrirla.
        p.claves_por_borrar.insert(suya.en_el_llavero());
    });
    s.quitadas.push(Quitada { numero, suya });
    s.poner_aviso(Aviso {
        texto,
        detalle,
        tono: Tono::Bien,
        hasta: None,
        lleva: Some(Lleva::ReponerCuenta(numero)),
    });
}

/// La devuelve, si aún se puede.
pub(crate) fn reponer(s: &mut State, numero: u32) {
    let Some(i) = s.quitadas.iter().position(|q| q.numero == numero) else {
        return;
    };
    let suya = s.quitadas.remove(i).suya;
    let cuenta = suya.en_el_llavero();
    let por_leer = match &suya {
        Suya::Acceso { .. } => true,
        Suya::Cuenta { clave, .. } => clave.is_none(),
        Suya::Web { sesion, .. } => sesion.is_none(),
    };
    preferir(s, |p| {
        p.claves_por_borrar.remove(&cuenta);
        match &suya {
            Suya::Acceso { origen, usuario } => {
                p.accesos.insert(origen.clone(), usuario.clone());
            }
            Suya::Cuenta { sitio, nombre, .. } => {
                p.cuentas.insert(sitio.id().to_owned(), nombre.clone());
            }
            Suya::Web { sitio, .. } => {
                p.cuentas_web.insert(sitio.clone());
            }
        }
    });
    if por_leer {
        runtime::releer_una(s, &cuenta);
    }
    match suya {
        Suya::Acceso { .. } => {}
        Suya::Cuenta {
            sitio,
            clave,
            aviso,
            ..
        } => cuentas::repuesta(s, sitio, clave, aviso),
        Suya::Web { sesion, .. } => cuentas_web::repuesta(s, sesion),
    }
}

/// Borra las que ya no ofrece ningún aviso.
pub(crate) fn latir(s: &mut State) {
    if s.quitadas.is_empty() {
        return;
    }
    let ofrecidas: Vec<u32> = s
        .aviso
        .iter()
        .chain(&s.avisos_detras)
        .filter_map(|a| match a.lleva {
            Some(Lleva::ReponerCuenta(numero)) => Some(numero),
            _ => None,
        })
        .collect();
    borrar(s, |q| !ofrecidas.contains(&q.numero));
}

/// Se va a probar otra en su sitio: la quitada se borra ya, que después se llevaría la nueva por delante.
pub(crate) fn adelantar(s: &mut State, cuenta: &str) {
    borrar(s, |q| q.suya.en_el_llavero() == cuenta);
    cerrar_lo_que_ya_no_se_devuelve(s);
}

/// Se escribe otra encima: la quitada ya no está, y no hay nada que borrar.
pub(crate) fn soltar(s: &mut State, cuenta: &str) {
    let antes = s.quitadas.len();
    s.quitadas.retain(|q| q.suya.en_el_llavero() != cuenta);
    if s.quitadas.len() < antes {
        preferir(s, |p| {
            p.claves_por_borrar.remove(cuenta);
        });
        cerrar_lo_que_ya_no_se_devuelve(s);
    }
}

/// Su «Deshacer» ya no haría nada.
fn cerrar_lo_que_ya_no_se_devuelve(s: &mut State) {
    let quedan: Vec<u32> = s.quitadas.iter().map(|q| q.numero).collect();
    let en_vano =
        |a: &Aviso| matches!(a.lleva, Some(Lleva::ReponerCuenta(n)) if !quedan.contains(&n));
    s.avisos_detras.retain(|a| !en_vano(a));
    if s.aviso.as_ref().is_some_and(en_vano) {
        s.cerrar_aviso();
    }
}

/// Borra del Llavero las que cumplan eso: ya no se pueden devolver.
fn borrar(s: &mut State, cuales: impl Fn(&Quitada) -> bool) {
    let fuera: Vec<Quitada> = s.quitadas.extract_if(.., |q| cuales(q)).collect();
    for q in fuera {
        runtime::olvidar_quitada(s, q.suya.en_el_llavero(), q.suya.que());
        if let Suya::Cuenta { sitio, .. } = q.suya {
            crate::navegador::puente::olvidar_la_de(s, sitio);
        }
    }
}

/// Ya se sabe si se ha borrado. Si no, sigue apuntada y se vuelve a intentar al abrir la app.
pub(crate) fn borrada(s: &mut State, cuenta: &str, fin: Result<(), String>) {
    match fin {
        Err(dicho) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Ajustes"))), dicho),
        // Si se ha quitado otra vez mientras tanto, lo que está apuntado es lo de ahora.
        Ok(()) if s.quitadas.iter().any(|q| q.suya.en_el_llavero() == cuenta) => {}
        Ok(()) => {
            if s.preferencias.claves_por_borrar.contains(cuenta) {
                preferir(s, |p| {
                    p.claves_por_borrar.remove(cuenta);
                });
            }
        }
    }
}

/// Las que se quedaron sin borrar porque la app se cerró de golpe o el Llavero no dejó.
pub(crate) fn al_abrir(s: &mut State) {
    let quedan = std::mem::take(&mut s.preferencias.claves_por_borrar);
    if quedan.is_empty() {
        return;
    }
    let p = &s.preferencias;
    let sitios = cuentas::por_leer(&p.cuentas);
    let puestas: BTreeSet<String> = (p.accesos.keys().map(|o| accesos::en_el_llavero(o)))
        .chain(sitios.iter().map(|x| x.en_el_llavero().to_owned()))
        .chain(p.cuentas_web.iter().map(|w| cuentas_web::en_el_llavero(w)))
        .collect();
    // Si se ha vuelto a poner, la que hay es la de ahora. Las demás siguen apuntadas hasta saber que ya no están.
    let (en_uso, fuera): (Vec<_>, Vec<_>) = quedan
        .into_iter()
        .partition(|cuenta| puestas.contains(cuenta));
    s.preferencias.claves_por_borrar = fuera.iter().cloned().collect();
    if !en_uso.is_empty() {
        preferir(s, |_| {});
    }
    for cuenta in fuera {
        let sitio = Sitio::TODOS.iter().find(|x| x.en_el_llavero() == cuenta);
        if let Some(sitio) = sitio {
            crate::navegador::puente::olvidar_la_de(s, *sitio);
        }
        runtime::olvidar_quitada(s, cuenta, t!("Su clave"));
    }
}

/// Al cerrar la app ya no hay aviso desde el que devolverlas. Quedan apuntadas: lo que no dé tiempo a borrar se borra al volver
/// a abrirla.
pub(crate) fn al_salir(s: &mut State) -> Option<impl FnOnce() + Send + 'static> {
    let fuera = std::mem::take(&mut s.quitadas);
    let llavero = s.entorno.llavero();
    (!fuera.is_empty()).then_some(move || {
        for q in fuera {
            // El motivo va al diario: ya no hay ventana donde decirlo.
            let _ = crate::herencia::olvidar_clave(&llavero, &q.suya.en_el_llavero(), q.suya.que());
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rune::credentials::{Credential, CredentialError};
    use undaload_cuenta::Galleta;

    use super::*;
    use crate::runtime::{Entorno, LLAVERO};

    const WEB: &str = "video.example";
    const SECRETA: &str = "hf_NoDebeVerse";

    fn sesion() -> Sesion {
        let galleta = Galleta {
            dominio: format!(".{WEB}"),
            ruta: "/".into(),
            nombre: "sid".into(),
            valor: SECRETA.into(),
            caduca: None,
            segura: true,
            solo_http: true,
        };
        Sesion::de(WEB, vec![galleta]).expect("sesión")
    }

    /// Una app con la cuenta de un sitio y la de una web, en un Llavero que solo está en la memoria.
    fn con_las_dos(prueba: &str) -> (State, rune::credentials::Credentials, PathBuf) {
        let base = std::env::temp_dir().join(format!("undaload-{prueba}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let llavero = rune::credentials::Credentials::memory();
        let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
        let mut s = State {
            entorno: entorno.sin_internet().con_llavero(llavero.clone()),
            ..State::default()
        };
        let sesion = sesion();
        let sitio = Sitio::HuggingFace.en_el_llavero();
        let guardar = |cuenta: &str, que: &[u8]| {
            llavero
                .write_account(LLAVERO, cuenta, que)
                .expect("se guarda");
        };
        guardar(sitio, SECRETA.as_bytes());
        guardar(
            &cuentas_web::en_el_llavero(WEB),
            &serde_json::to_vec(&sesion).expect("texto"),
        );
        let clave = Clave::nueva(SECRETA).expect("vale");
        s.entorno.cuentas().poner(Sitio::HuggingFace, clave);
        let videos = s.entorno.motores().videos().expect("vídeos");
        videos.poner_cuenta(sesion);
        preferir(&mut s, |p| {
            p.cuentas
                .insert(Sitio::HuggingFace.id().into(), "ana".into());
            p.cuentas_web.insert(WEB.into());
        });
        (s, llavero, base)
    }

    /// Si están en el Llavero la del sitio y la de la web.
    fn hay(llavero: &rune::credentials::Credentials) -> [bool; 2] {
        let web = cuentas_web::en_el_llavero(WEB);
        [Sitio::HuggingFace.en_el_llavero(), &web].map(|cuenta| {
            let suya = llavero.read_account(LLAVERO, cuenta);
            suya.expect("se lee").is_some()
        })
    }

    /// Si se usan la del sitio y la de la web.
    fn se_usan(s: &State) -> [bool; 2] {
        let videos = s.entorno.motores().videos().expect("vídeos");
        [
            s.entorno.cuentas().clave_de(Sitio::HuggingFace).is_some(),
            videos.tiene_cuenta(WEB),
        ]
    }

    fn quitar_las_dos(s: &mut State) {
        cuentas::quitar(s, Sitio::HuggingFace);
        cuentas_web::quitar(s, WEB);
        assert_eq!(se_usan(s), [false; 2], "se dejan de usar ya");
        assert!(s.preferencias.cuentas.is_empty() && s.preferencias.cuentas_web.is_empty());
        assert_eq!(s.preferencias.claves_por_borrar.len(), 2);
        let escrito = serde_json::to_string(&s.preferencias).expect("ajustes");
        assert!(!escrito.contains(SECRETA));
        assert!(!format!("{:?}", s.quitadas).contains(SECRETA));
    }

    fn hasta(s: &mut State, que: impl Fn(&State) -> bool) {
        let tope = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !que(s) {
            assert!(std::time::Instant::now() < tope, "no llega");
            runtime::poll(s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn una_cuenta_quitada_se_puede_devolver() {
        let (mut s, llavero, base) = con_las_dos("cuentas-vuelven");
        for (cual, quitar) in [
            (
                0,
                (|s| cuentas::quitar(s, Sitio::HuggingFace)) as fn(&mut State),
            ),
            (1, |s| cuentas_web::quitar(s, WEB)),
        ] {
            quitar(&mut s);
            assert!(!se_usan(&s)[cual], "se deja de usar ya");
            for _ in 0..5 {
                runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            }
            assert_eq!(hay(&llavero), [true; 2], "aún se puede devolver");
            assert!(crate::biblioteca::acciones::deshacer_aqui(&mut s), "⌘Z");
            assert_eq!(se_usan(&s), [true; 2]);
            assert!(s.preferencias.claves_por_borrar.is_empty());
        }
        assert_eq!(s.preferencias.cuentas[Sitio::HuggingFace.id()], "ana");
        assert!(s.preferencias.cuentas_web.contains(WEB));
        for _ in 0..20 {
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(hay(&llavero), [true; 2]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_irse_sus_avisos_se_borran_las_cuentas_del_llavero() {
        let (mut s, llavero, base) = con_las_dos("cuentas-se-van");
        quitar_las_dos(&mut s);
        s.cerrar_aviso();
        hasta(&mut s, |s| s.preferencias.claves_por_borrar.is_empty());
        assert_eq!(hay(&llavero), [false; 2]);
        assert!(s.quitadas.is_empty());
        assert!(!crate::biblioteca::acciones::deshacer_aqui(&mut s));
        let _ = std::fs::remove_dir_all(base);
    }

    /// Volver a entrar con el aviso delante: al irse no se lleva la nueva, y no se queda ofreciendo la de antes.
    #[test]
    fn si_se_vuelve_a_poner_la_nueva_se_queda() {
        let (mut s, llavero, base) = con_las_dos("cuentas-otra-vez");
        cuentas_web::quitar(&mut s, WEB);
        assert!(s.aviso.is_some());
        soltar(&mut s, &cuentas_web::en_el_llavero(WEB));
        assert!(s.aviso.is_none() && s.quitadas.is_empty());
        assert!(s.preferencias.claves_por_borrar.is_empty());
        for _ in 0..20 {
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(hay(&llavero), [true; 2]);
        cuentas::quitar(&mut s, Sitio::HuggingFace);
        adelantar(&mut s, Sitio::HuggingFace.en_el_llavero());
        assert!(s.aviso.is_none(), "ya no se puede devolver");
        hasta(&mut s, |_| hay(&llavero) == [false, true]);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Un Llavero que no deja borrar.
    struct Cerrado;

    impl crate::herencia::Claves for Cerrado {
        fn leer(&self, _: &str, _: &str) -> Result<Option<Credential>, CredentialError> {
            Err(CredentialError::Denied)
        }

        fn guardar(&self, _: &str, _: &str, _: &[u8]) -> Result<(), CredentialError> {
            Err(CredentialError::Denied)
        }

        fn borrar(&self, _: &str, _: &str) -> Result<bool, CredentialError> {
            Err(CredentialError::Denied)
        }
    }

    /// Si el Llavero fallaba al borrarla se olvidaba que había que hacerlo, y la clave se quedaba allí.
    #[test]
    fn si_el_llavero_no_deja_borrarla_se_vuelve_a_intentar_al_abrir() {
        let (mut s, llavero, base) = con_las_dos("cuentas-no-deja");
        cuentas::quitar(&mut s, Sitio::HuggingFace);
        s.quitadas.clear();
        let cuenta = Sitio::HuggingFace.en_el_llavero();
        let no = crate::herencia::olvidar_clave(&Cerrado, cuenta, "Su clave");
        assert!(no.is_err());
        borrada(&mut s, cuenta, no);
        let apuntada = |s: &State| s.preferencias.claves_por_borrar.contains(cuenta);
        assert!(
            apuntada(&s) && hay(&llavero)[0],
            "hay que volver a intentarlo"
        );
        assert_eq!(
            s.aviso.as_ref().map(|a| a.tono.malo()),
            Some(true),
            "y se dice"
        );
        al_abrir(&mut s);
        hasta(&mut s, |s| !apuntada(s));
        assert_eq!(hay(&llavero), [false, true]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn si_la_app_se_cierra_o_muere_las_cuentas_quitadas_tambien_se_borran() {
        let (mut s, llavero, base) = con_las_dos("cuentas-al-cerrar");
        quitar_las_dos(&mut s);
        al_salir(&mut s).expect("hay que borrarlas")();
        assert_eq!(hay(&llavero), [false; 2]);
        let (mut s, llavero, otra) = con_las_dos("cuentas-muere");
        quitar_las_dos(&mut s);
        s.quitadas.clear();
        // La de la web se ha vuelto a poner: esa se queda.
        preferir(&mut s, |p| {
            p.cuentas_web.insert(WEB.into());
        });
        al_abrir(&mut s);
        assert_eq!(
            s.preferencias.claves_por_borrar.len(),
            1,
            "hasta que lo esté"
        );
        hasta(&mut s, |s| s.preferencias.claves_por_borrar.is_empty());
        assert_eq!(hay(&llavero), [false, true]);
        for suya in [base, otra] {
            let _ = std::fs::remove_dir_all(suya);
        }
    }
}
