//! Las claves de la app en el Llavero, y la copia de seguridad que se hubiera apartado al estrenarla.

use std::path::{Path, PathBuf};

use rune::credentials::{Credential, CredentialError, Credentials};
use undaload_engines::herencia::Fallo;
use undaload_sistema::diario;

use crate::percances::{Percance, Salida};
use crate::runtime::LLAVERO;
use crate::state::State;

/// No hay nada de otra app que traer.
#[must_use]
pub fn traer() -> bool {
    true
}

pub(crate) fn revisar_base(_: &Path) {}

pub(crate) fn contar_fallo(_: &mut State) -> bool {
    false
}

/// Cómo se cuenta que no se ha podido.
pub(crate) fn percance(fallo: &Fallo) -> Percance {
    let (titulo, texto) = match fallo {
        Fallo::Abierta => (
            t!("Hay otra app usando tus descargas"),
            t!("No pueden estar las dos abiertas a la vez. Ciérrala y vuelve a abrir Undaload. No he tocado nada.")
                .to_owned(),
        ),
        Fallo::Otro(causa) => (
            t!("No he podido preparar tus datos"),
            tf!(
                "Ha fallado esto: {}. No he tocado nada: tus descargas y tus ajustes siguen como estaban. \
                 Cuando lo arregles, vuelve a abrir Undaload.",
                crate::formato::minuscula(causa.trim_end_matches('.'))
            ),
        ),
    };
    Percance {
        titulo,
        texto,
        copia: None,
        salida: Salida::Salir,
    }
}

pub(crate) fn asentar() -> Result<(), Fallo> {
    Ok(())
}

pub(crate) fn deshacer() {}

/// Una copia de seguridad de los datos, con lo que se gana tirándola.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoGuardado {
    pub ocupa: u64,
    /// De camino a la Papelera.
    pub yendo: bool,
}

textos! { /// Cómo se llama en Ajustes y en la pregunta.
pub(crate) const COPIA: &str = t!("Copia de seguridad de tus datos"); }

pub(crate) struct Copia;

impl Copia {
    pub fn llevar(self) -> Vec<PathBuf> {
        Vec::new()
    }
}

pub(crate) fn para_la_despedida(_: &State) -> Option<Copia> {
    None
}

pub(crate) fn medir(_: &State) {}

pub(crate) fn preguntar(s: &mut State) {
    if s.lo_guardado.as_ref().is_some_and(|g| !g.yendo) {
        s.abrir(crate::state::Dialogo::LoGuardado);
    }
}

pub(crate) fn tirar_lo_guardado(s: &mut State) {
    s.dialogo = None;
}

pub(crate) fn tirado(s: &mut State, _: Result<(), String>, queda: Option<LoGuardado>) {
    s.lo_guardado = queda;
}

/// Lo que se le pide al Llavero. En las pruebas, uno que dice que no.
pub(crate) trait Claves {
    fn leer(&self, servicio: &str, cuenta: &str) -> Result<Option<Credential>, CredentialError>;
    fn guardar(&self, servicio: &str, cuenta: &str, secreto: &[u8]) -> Result<(), CredentialError>;
    /// Dice si estaba.
    fn borrar(&self, servicio: &str, cuenta: &str) -> Result<bool, CredentialError>;
}

impl Claves for Credentials {
    fn leer(&self, servicio: &str, cuenta: &str) -> Result<Option<Credential>, CredentialError> {
        self.read_account(servicio, cuenta)
    }

    fn guardar(&self, servicio: &str, cuenta: &str, secreto: &[u8]) -> Result<(), CredentialError> {
        self.write_account(servicio, cuenta, secreto)
    }

    fn borrar(&self, servicio: &str, cuenta: &str) -> Result<bool, CredentialError> {
        self.delete_account(servicio, cuenta)
    }
}

/// Por qué no se ha podido con el Llavero, para la persona. El detalle va al diario.
pub(crate) fn por_que_no(e: &CredentialError) -> &'static str {
    diario::anotar("llavero", e);
    match e {
        CredentialError::Denied => t!("macOS no ha dado permiso para leerla en el Llavero"),
        _ => t!("el Llavero no responde"),
    }
}

/// Lee una clave. La marca dice si la acaba de guardar esta app: aquí, nunca.
///
/// # Errors
/// Si no se ha podido mirar: puede que esté. Nada es que no hay ninguna.
pub(crate) fn leer_clave(
    llavero: &impl Claves,
    cuenta: &str,
) -> Result<Option<(Credential, bool)>, CredentialError> {
    Ok(llavero.leer(LLAVERO, cuenta)?.map(|clave| (clave, false)))
}

/// Borra una clave.
///
/// # Errors
/// Si sigue en el Llavero.
pub(crate) fn borrar_clave(llavero: &impl Claves, cuenta: &str) -> Result<bool, CredentialError> {
    llavero.borrar(LLAVERO, cuenta)
}

/// Borra la clave de algo que se ha quitado, y dice qué contarle a la persona si sigue en el Llavero. `que` es
/// lo que se ha quedado allí: «Su clave».
pub(crate) fn olvidar_clave(llavero: &impl Claves, cuenta: &str, que: &str) -> Result<(), String> {
    borrar_clave(llavero, cuenta).map(drop).map_err(|e| {
        diario::anotar("llavero", e);
        tf!("{que} sigue en el Llavero; puedes borrarla desde Contraseñas")
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un Llavero que no deja leer ni borrar lo de algunas cuentas.
    pub(crate) struct Cerrado(pub Credentials, pub Vec<&'static str>);

    impl Cerrado {
        fn deja(&self, cuenta: &str) -> Result<(), CredentialError> {
            if self.1.contains(&cuenta) {
                return Err(CredentialError::Denied);
            }
            Ok(())
        }
    }

    impl Claves for Cerrado {
        fn leer(&self, de: &str, cuenta: &str) -> Result<Option<Credential>, CredentialError> {
            self.deja(cuenta)?;
            self.0.leer(de, cuenta)
        }

        fn guardar(&self, en: &str, cuenta: &str, que: &[u8]) -> Result<(), CredentialError> {
            self.deja(cuenta)?;
            self.0.guardar(en, cuenta, que)
        }

        fn borrar(&self, de: &str, cuenta: &str) -> Result<bool, CredentialError> {
            self.deja(cuenta)?;
            self.0.borrar(de, cuenta)
        }
    }

    /// «No hay clave» y «no me dejan leerla» no son lo mismo, y lo que no se puede borrar se dice.
    #[test]
    fn un_llavero_que_no_deja_no_es_un_llavero_vacio() {
        let llavero = Credentials::memory();
        llavero.write_account(LLAVERO, "uno", b"x").expect("clave");
        let cerrado = Cerrado(llavero.clone(), vec!["uno"]);
        assert_eq!(
            leer_clave(&cerrado, "uno").err(),
            Some(CredentialError::Denied)
        );
        assert!(leer_clave(&cerrado, "otra").expect("se deja").is_none());
        let apuntado = diario::recoger(|| {
            let dicho = olvidar_clave(&cerrado, "uno", "Su dirección").expect_err("sigue");
            assert!(
                dicho.starts_with("Su dirección sigue en el Llavero"),
                "{dicho}"
            );
        });
        assert_eq!(apuntado.len(), 1);
        assert_eq!(olvidar_clave(&llavero, "uno", "Su dirección"), Ok(()));
        assert_eq!(
            olvidar_clave(&llavero, "uno", "Su dirección"),
            Ok(()),
            "ya no estaba"
        );
    }
}
