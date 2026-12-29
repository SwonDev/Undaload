//! Lo que se cuenta la primera vez que hace falta un permiso de macOS: para qué es, donde ya está la persona y una sola vez.

use undaload_engines::manager::Estrena;
use undaload_engines::rqbit::RED_POR_ELEGIR;

use crate::errores::Sujeto;
use crate::runtime::{self, preferir};
use crate::state::{State, Tono};

textos! {
    const RED: &str = t!(
        "macOS te preguntará por la red local y, si usas su cortafuegos, si aceptas conexiones. Es para descargar más rápido. Si \
         no las aceptas, se descarga igual, quizá más lento."
    );
    const EN_CASA: &str =
        t!("macOS te va a preguntar por la red local: es para encontrar tus otros aparatos");
    pub(crate) const SIN_CARPETA: &str = t!(
        "Sin permiso para tu carpeta Descargas no se puede guardar en ella. Dáselo a Undaload en Ajustes del Sistema, en Archivos \
         y carpetas, o elige otra carpeta en Ajustes"
    );
    pub(crate) const SIN_RED: &str = t!(
        "Sin permiso para la red local se descarga igual, pero más despacio, y no se puede enviar vídeo a la tele. Se cambia en \
         Ajustes del Sistema, en Red local"
    );
}

/// Se va a usar algo por primera vez, o macOS no ha dejado.
pub(crate) fn recibir(s: &mut State, que: Estrena) {
    match que {
        Estrena::Carpeta => {
            preferir(s, |p| p.descargas_por_estrenar = false);
            runtime::mirar_disco(s);
        }
        Estrena::Red => {
            let contada = s.preferencias.red_local_explicada;
            red_contada(s);
            s.red_recien_estrenada = true;
            if !contada {
                s.avisar(Tono::Bien, *RED);
            }
        }
        Estrena::SinCarpeta => s.avisar(Tono::Mal(Sujeto::LaApp), *SIN_CARPETA),
    }
}

/// La red local ya se ha usado o se va a usar ahora, y se ha dicho para qué.
fn red_contada(s: &mut State) {
    if s.preferencias.red_por_estrenar || !s.preferencias.red_local_explicada {
        preferir(s, |p| {
            p.red_por_estrenar = false;
            p.red_local_explicada = true;
        });
    }
}

/// Se enciende algo de «En casa». Si es lo primero que usa la red local, se dice.
pub(crate) fn en_casa(s: &mut State) {
    if s.preferencias.red_por_estrenar && !s.preferencias.red_local_explicada {
        preferir(s, |p| p.red_local_explicada = true);
        s.avisar(Tono::Bien, *EN_CASA);
    }
}

/// Lo que contestó el router al estrenar la red. Si macOS no deja, se dice aquí una vez; después queda en Ajustes.
pub(crate) fn al_contestar_el_router(s: &mut State, sin_permiso: bool) {
    if std::mem::take(&mut s.red_recien_estrenada) && sin_permiso {
        s.avisar(Tono::Mal(Sujeto::LaApp), *SIN_RED);
    }
}

/// Va a hacer falta la red, pero nadie ha bajado nada todavía: solo se prepara lo que no hace preguntar a macOS.
pub(crate) fn preparar(s: &State) -> bool {
    let motores = s.entorno.motores();
    let callada = motores.red_por_estrenar();
    if callada && s.preferencias.interfaz != RED_POR_ELEGIR {
        motores.preparar_sin_avisos();
    }
    callada
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nueva() -> State {
        let mut s = State::default();
        s.preferencias.descargas_por_estrenar = true;
        s.preferencias.red_por_estrenar = true;
        s
    }

    fn dice(s: &State) -> &str {
        s.aviso.as_ref().map_or("", |a| &a.texto)
    }

    #[test]
    fn la_carpeta_no_pregunta_y_la_red_se_cuenta_una_sola_vez() {
        let mut s = nueva();
        recibir(&mut s, Estrena::Carpeta);
        assert_eq!(dice(&s), "");
        recibir(&mut s, Estrena::Red);
        assert_eq!(dice(&s), *RED);
        assert!(!s.preferencias.descargas_por_estrenar && !s.preferencias.red_por_estrenar);

        // Quien ya envió algo a la tele sabe para qué es la red local.
        let mut s = nueva();
        s.preferencias.red_local_explicada = true;
        recibir(&mut s, Estrena::Red);
        assert_eq!(dice(&s), "");
        assert!(!s.preferencias.red_por_estrenar);

        let mut s = nueva();
        en_casa(&mut s);
        assert_eq!(dice(&s), *EN_CASA);
        s.aviso = None;
        en_casa(&mut s);
        recibir(&mut s, Estrena::Red);
        assert_eq!(dice(&s), "", "ya se ha contado");
    }

    #[test]
    fn si_no_se_deja_se_dice_que_falla_y_donde_se_cambia_sin_repetirlo() {
        let mut s = nueva();
        recibir(&mut s, Estrena::SinCarpeta);
        assert_eq!(dice(&s), *SIN_CARPETA);
        assert!(s.aviso.as_ref().is_some_and(|a| a.lleva.is_some()));

        let mut s = nueva();
        s.red_recien_estrenada = true;
        al_contestar_el_router(&mut s, true);
        assert_eq!(dice(&s), *SIN_RED);
        s.aviso = None;
        al_contestar_el_router(&mut s, true);
        assert_eq!(dice(&s), "", "una vez");
    }
}
