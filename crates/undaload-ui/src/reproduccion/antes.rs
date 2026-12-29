//! Lo que Undine va a poner en la tele: primero se mira si hay alguna en casa, y solo entonces se abre aquí.
//!
//! El botón que pulsa la persona no pasa por aquí: ella tiene la lista delante mientras se busca.

use undaload_engines::tele::{self, Busqueda, Clase as Aparato, Hallazgo};

use super::{Clase, Viendo};
use crate::runtime::{Evento, preferir};
use crate::state::{Rol, State};

/// La primera vez macOS pregunta por la red local, y antes hay que contar para qué: lo cuenta ella, y espera a que le digan que sí.
const PRIMERA: &str = "Nothing has been opened. The app has never looked for TVs in this home, and the first time macOS asks them to let it use the local network. Tell them that in one sentence and ask whether to look now. If they say yes, call this again.";

/// Qué se va a ver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cual {
    /// Algo de la Biblioteca.
    Suya(i64),
    /// Una descarga terminada.
    Descarga(String),
}

/// Cómo va.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Va {
    Buscando,
    /// No hay a dónde llevarlo, y por qué. No se ha abierto nada.
    SinTele(String),
    /// Hay alguna, y ya se ha pedido abrirlo.
    Abierto,
}

#[derive(Debug)]
struct Mirando {
    numero: u64,
    busqueda: Option<Busqueda>,
    cual: Cual,
    con_imagen: bool,
    primera: bool,
    va: Va,
}

/// Lo último que se ha pedido así.
#[derive(Debug, Default)]
pub(crate) struct Antes {
    mira: Option<Mirando>,
    /// Cuántas veces había hablado la persona cuando se le contó lo del permiso.
    contado: Option<usize>,
}

impl Antes {
    /// Cómo va eso, si es lo último que se ha pedido.
    pub(crate) fn como_va(&self, cual: &Cual) -> Option<&Va> {
        self.mira
            .as_ref()
            .filter(|m| m.cual == *cual)
            .map(|m| &m.va)
    }
}

/// Mira si hay alguna tele y, si la hay, lo abre para ella. Si ya se sabe que no se puede, dice por qué.
pub(crate) fn pedir(s: &mut State, cual: Cual) -> Result<(), String> {
    if !super::hay_tele(s) {
        return Err((*super::SIN_TELE).to_owned());
    }
    // Lo que venga detrás de lo que ya está en una va a la misma.
    if s.viendo.as_ref().is_some_and(Viendo::en_la_tele) {
        let numero = s.entorno.numero();
        apuntar(s, numero, cual.clone(), false, Va::Abierto);
        abrir(s, &cual);
        return Ok(());
    }
    let primera = !s.preferencias.red_local_explicada;
    if primera {
        if s.casa.movil.habla {
            // Pregunta delante del Mac, y la persona no está ahí.
            return Err(t!(
                "La primera vez, la tele se elige en el Mac: macOS te va a pedir permiso."
            )
            .to_owned());
        }
        let ha_hablado = s.mensajes.iter().filter(|m| m.rol == Rol::Usuario).count();
        if s.antes_de_la_tele.contado.is_none_or(|n| n >= ha_hablado) {
            s.antes_de_la_tele.contado = Some(ha_hablado);
            return Err(PRIMERA.to_owned());
        }
        preferir(s, |p| p.red_local_explicada = true);
    }
    let numero = s.entorno.numero();
    apuntar(s, numero, cual, primera, Va::Buscando);
    let buzon = s.entorno.buzon();
    let destinos = s.entorno.destinos_de_tele.clone();
    let asa = s.entorno.asa();
    let _dentro = asa.enter();
    let busqueda = tele::buscar(destinos, move |h| buzon.enviar(Evento::Teles(numero, h)));
    if let Some(m) = &mut s.antes_de_la_tele.mira {
        m.busqueda = Some(busqueda);
    }
    Ok(())
}

fn apuntar(s: &mut State, numero: u64, cual: Cual, primera: bool, va: Va) {
    let clase = match &cual {
        Cual::Suya(id) => s.biblioteca.ficha(*id).and_then(|f| Clase::de(&f.e.ruta)),
        Cual::Descarga(id) => s.fila_por_id(id).and_then(|f| super::que_ver(s, &f)),
    };
    s.antes_de_la_tele.mira = Some(Mirando {
        numero,
        busqueda: None,
        cual,
        con_imagen: clase != Some(Clase::Audio),
        primera,
        va,
    });
}

/// Lo encontrado hasta ahora. Dice si era de esta búsqueda, y no de la lista que hay abierta.
pub(super) fn recibir(s: &mut State, numero: u64, h: &Hallazgo) -> bool {
    let con_vpn = !s.preferencias.interfaz.is_empty();
    let suyo = |m: &&mut Mirando| m.numero == numero && m.va == Va::Buscando;
    let Some(m) = s.antes_de_la_tele.mira.as_mut().filter(suyo) else {
        return false;
    };
    // En un altavoz no se ve nada, y a las de Apple solo se les puede mandar vídeo.
    let hay = if m.con_imagen {
        h.teles.iter().any(|t| t.clase == Aparato::Tele) || !h.de_apple.is_empty()
    } else {
        !h.teles.is_empty()
    };
    if hay {
        m.va = Va::Abierto;
        m.busqueda = None;
        let cual = m.cual.clone();
        abrir(s, &cual);
    } else if h.asentada {
        m.va = Va::SinTele(sin_ninguna(h, con_vpn, m.primera));
        m.busqueda = None;
    }
    true
}

fn sin_ninguna(h: &Hallazgo, con_vpn: bool, primera: bool) -> String {
    let por = match h.traba {
        Some(traba) => {
            let (que, como) = super::por_que_no(traba);
            format!("{que}. {como}")
        }
        None if con_vpn => format!("Not a single TV has answered. {}", *super::CON_VPN),
        None => {
            "No TV has answered: it has to be on, and on the same Wi-Fi as this Mac.".to_owned()
        }
    };
    let aun = if primera {
        " If macOS is still asking them about the local network, they have to answer it first and then ask you again."
    } else {
        ""
    };
    format!("Nothing has been opened, here or on a TV. {por}{aun}")
}

fn abrir(s: &mut State, cual: &Cual) {
    super::dicho_al_asistente(s);
    match cual {
        Cual::Suya(id) => crate::biblioteca::acciones::a_la_tele(s, *id),
        Cual::Descarga(id) => super::ver_descarga(s, id, true),
    }
}

/// La persona lo ha parado: que no se abra nada al encontrarla.
pub(crate) fn dejar(s: &mut State) {
    s.antes_de_la_tele.mira = None;
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;
    use std::sync::Arc;

    use undaload_engines::store::Elemento;
    use undaload_engines::tele::{Tele, Traba};

    use super::*;
    use crate::biblioteca::{Ficha, lectura::Lectura};
    use crate::state::Mensaje;

    fn con(archivo: &str) -> State {
        let mut s = State::default();
        let e = Elemento {
            id: 1,
            ruta: Path::new("/yo/Películas").join(archivo),
            tamano: 1_000_000,
            inodo: 1,
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[]);
        s.biblioteca
            .poner_fichas(Arc::new(vec![Ficha::nueva(e, l)]));
        s.preferencias.red_local_explicada = true;
        s
    }

    fn hallado(clases: &[Aparato], asentada: bool) -> Hallazgo {
        let una = |c: &Aparato| Tele::de_muestra("g:1", "Salón", "Muestra", *c);
        Hallazgo {
            teles: clases.iter().map(una).collect(),
            asentada,
            ..Hallazgo::default()
        }
    }

    fn sin_abrir(s: &State) -> bool {
        s.por_abrir.is_none() && s.viendo.is_none()
    }

    /// Charla del 29-12: «ponme Nosferatu en la tele», sin tele, abría la película aquí y tapaba la respuesta.
    #[test]
    fn sin_tele_no_se_abre_nada_y_se_dice_por_que() {
        let mut s = con("Nosferatu (1922).mkv");
        apuntar(&mut s, 7, Cual::Suya(1), false, Va::Buscando);
        assert!(recibir(&mut s, 7, &hallado(&[], false)));
        assert_eq!(
            s.antes_de_la_tele.como_va(&Cual::Suya(1)),
            Some(&Va::Buscando)
        );
        // Un altavoz no vale para una película.
        assert!(recibir(&mut s, 7, &hallado(&[Aparato::Altavoz], true)));
        let Some(Va::SinTele(por)) = s.antes_de_la_tele.como_va(&Cual::Suya(1)) else {
            panic!("{:?}", s.antes_de_la_tele);
        };
        assert!(
            por.contains("Nothing has been opened") && por.contains("same Wi-Fi"),
            "{por}"
        );
        assert!(sin_abrir(&s));

        let mut s = con("Nosferatu (1922).mkv");
        apuntar(&mut s, 8, Cual::Suya(1), true, Va::Buscando);
        let sin_permiso = Hallazgo {
            traba: Some(Traba::SinPermiso),
            ..hallado(&[], true)
        };
        assert!(recibir(&mut s, 8, &sin_permiso));
        let Some(Va::SinTele(por)) = s.antes_de_la_tele.como_va(&Cual::Suya(1)) else {
            panic!("{:?}", s.antes_de_la_tele);
        };
        assert!(
            por.contains("Red local") && por.contains("still asking"),
            "{por}"
        );
        assert!(sin_abrir(&s));
    }

    #[test]
    fn con_tele_se_abre_para_ella() {
        for (archivo, clase) in [
            ("Nosferatu (1922).mkv", Aparato::Tele),
            ("Pista 1.mp3", Aparato::Altavoz),
        ] {
            let mut s = con(archivo);
            s.mensajes
                .push(Mensaje::nuevo(Rol::Usuario, "ponlo en la del salón"));
            apuntar(&mut s, 7, Cual::Suya(1), false, Va::Buscando);
            assert!(!recibir(&mut s, 6, &hallado(&[clase], false)), "es de otra");
            assert!(sin_abrir(&s));
            assert!(recibir(&mut s, 7, &hallado(&[clase], false)));
            assert!(s.por_abrir.as_ref().is_some_and(|p| p.en_tele), "{archivo}");
            assert!(s.tele_dicha.as_ref().is_some_and(|d| d.contains("salón")));
            assert_eq!(
                s.antes_de_la_tele.como_va(&Cual::Suya(1)),
                Some(&Va::Abierto)
            );
        }
    }

    #[test]
    fn si_se_para_no_se_abre_al_encontrarla() {
        let mut s = con("Nosferatu (1922).mkv");
        apuntar(&mut s, 7, Cual::Suya(1), false, Va::Buscando);
        dejar(&mut s);
        assert!(!recibir(&mut s, 7, &hallado(&[Aparato::Tele], true)));
        assert!(sin_abrir(&s));
    }

    /// Repetirlo sin que la persona haya contestado no vale como un sí.
    #[test]
    fn la_primera_vez_se_cuenta_antes_de_que_pregunte_macos() {
        let mut s = con("Nosferatu (1922).mkv");
        s.preferencias.red_local_explicada = false;
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "ponme Nosferatu en la tele"));
        for _ in 0..2 {
            assert_eq!(pedir(&mut s, Cual::Suya(1)), Err(PRIMERA.to_owned()));
        }
        assert!(sin_abrir(&s) && !s.preferencias.red_local_explicada);
        assert!(s.antes_de_la_tele.mira.is_none());
    }
}
