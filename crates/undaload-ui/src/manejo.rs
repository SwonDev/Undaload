//! Quién sigue los pasos del Instalador de macOS cuando lo descargado es un paquete: la persona o el
//! asistente, si se lo dice. Lo que se pulsa y lo que no lo decide `undaload_manos`; aquí se pide el
//! permiso cuando hace falta, se enseña cada paso y se para con un botón o con Escape.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::{ShortcutId, Tx};
use undaload_engines::instalar::Paquete;
use undaload_manos::guia::{Funcion, Guia, Motivo};
use undaload_manos::permiso::{self, Permiso};
use undaload_manos::recibos::Instalado;
use undaload_manos::{Fin, Suceso, Tiempos, ax, instalador, seguir};

use crate::encargo::{self, Encargo, Estado, Marcha, Noticia, Resuelto};
use crate::runtime::Evento;
use crate::state::State;

/// Lo que tarda en mirarse otra vez si ya está el permiso.
const MIRAR_PERMISO: Duration = Duration::from_secs(1);
/// Lo que se enseña de lo que va haciendo.
const A_LA_VISTA: usize = 4;

/// Por dónde va un paquete.
#[derive(Debug)]
pub enum Guiado {
    /// Falta que la persona diga quién sigue los pasos.
    Elegir,
    /// Ha dicho que los siga el asistente y falta que macOS le deje.
    SinPermiso,
    /// El asistente los sigue.
    Siguiendo(Siguiendo),
    /// Los sigue la persona: hasta que cierre el Instalador no se sabe en qué queda.
    AMano,
}

/// Escape puesto para toda la app: vale aunque delante haya otra. Al soltarlo vuelve a ser de quien lo pulse.
#[derive(Debug)]
pub(crate) struct Escape(ShortcutId);

impl Escape {
    /// Nada si no hay ventana o macOS no lo da: entonces no se promete, y queda el botón de parar.
    pub fn poner(al_pulsar: fn(&mut State)) -> Option<Self> {
        let asa = crate::sistema::asa()?;
        let puesto = t!("Escape").parse::<rune::Shortcut>().and_then(|tecla| {
            asa.register_shortcut(tecla, move |s: &mut State, _: &mut Tx| al_pulsar(s))
        });
        crate::sistema::atajo(puesto).map(Self)
    }
}

impl Drop for Escape {
    fn drop(&mut self) {
        if let Some(asa) = crate::sistema::asa() {
            crate::sistema::soltar_atajo(asa.unregister_shortcut(self.0));
        }
    }
}

/// El asistente, con el Instalador delante.
#[derive(Debug, Default)]
pub struct Siguiendo {
    /// Al ponerlo a cierto no se pulsa nada más.
    alto: Arc<AtomicBool>,
    /// Lo que ha ido haciendo, con palabras de la app: nada de lo que pone la ventana.
    pub hecho: Vec<&'static str>,
    /// Le toca a la persona, y por qué.
    pub te_toca: Option<Motivo>,
    /// Escape, mientras valga para parar desde cualquier app.
    escape: Option<Escape>,
}

impl Siguiendo {
    /// Uno a medias, para enseñar la pantalla sin abrir el Instalador.
    pub(crate) fn de_muestra(hecho: &[&'static str], te_toca: Option<Motivo>) -> Self {
        Self {
            hecho: hecho.to_vec(),
            te_toca,
            ..Self::default()
        }
    }

    /// Lo último que ha hecho.
    pub fn a_la_vista(&self) -> &[&'static str] {
        &self.hecho[self.hecho.len().saturating_sub(A_LA_VISTA)..]
    }

    /// Escape vale para pararlo desde cualquier app.
    pub fn con_escape(&self) -> bool {
        self.escape.is_some()
    }

    fn poner_escape(&mut self) {
        if self.escape.is_none() {
            self.escape = Escape::poner(|s| {
                parar(s);
            });
        }
    }
}

/// El encargo cuyo paquete espera una respuesta o se está siguiendo.
fn suyo(s: &State, id: u64) -> Option<(usize, usize)> {
    let i = s
        .encargos
        .iter()
        .position(|e| e.id == id && e.estado == Estado::EnMarcha && e.guiado.is_some())?;
    Some((i, s.encargos[i].actual()?))
}

/// La persona prefiere seguir ella los pasos: se le abre el Instalador delante.
pub fn a_mano(s: &mut State, id: u64) {
    let Some((i, paso)) = suyo(s, id) else { return };
    let Some(paquete) = s.encargos[i].paquete().cloned() else {
        return;
    };
    s.encargos[i].guiado = Some(Guiado::AMano);
    s.encargos[i].pasos[paso].marcha = Marcha::EnMarcha;
    if crate::sistema::asa().is_none() {
        return;
    }
    let buzon = s.entorno.buzon();
    std::thread::spawn(move || {
        let fin = instalador::abrir(&paquete.ruta, true).and_then(|abierto| {
            abierto.esperar_a_que_cierre();
            acabar(Fin::Cerrada, abierto.instalado())
        });
        drop(paquete);
        buzon.enviar(Evento::Encargo(
            id,
            paso,
            Noticia::Fin(fin.map_err(Into::into)),
        ));
    });
}

/// Conserva la copia del paquete mientras el Instalador siga abierto, aunque su encargo se olvide: sin
/// ella fallaría a mitad.
fn guardar(paquete: Paquete, abierto: Result<instalador::Abierto, String>) {
    if let Ok(abierto) = abierto {
        abierto.esperar_a_que_cierre();
    }
    drop(paquete);
}

/// Solo la app de verdad maneja el Instalador: el visor y las pruebas heredan el permiso de la terminal
/// desde la que se lanzan, y no pueden abrir nada.
pub(crate) fn permitido(app: &str) -> bool {
    crate::sistema::asa().is_some() && permiso::hay(app)
}

/// La persona deja que el asistente siga los pasos de este paquete.
pub fn dejar(s: &mut State, id: u64) {
    let Some((i, _)) = suyo(s, id) else { return };
    if permitido(instalador::PAQUETE) {
        empezar(s, i);
    } else {
        s.encargos[i].guiado = Some(Guiado::SinPermiso);
    }
}

/// Pide a macOS poder manejar esa app, que lo explica él, y enseña dónde se da el permiso. Lo da la persona.
pub fn pedir_permiso(app: &str) {
    if crate::sistema::asa().is_some() && !permiso::pedir(app) {
        crate::sistema::abrir_permiso_de_manejar(Permiso::de_este_mac().por_apps);
    }
}

/// El sitio de Ajustes del Sistema donde se da, con el nombre que tiene en este Mac.
pub fn donde_se_da(p: &Permiso) -> &str {
    match &p.nombre {
        Some(nombre) => nombre,
        // Sin saber cómo se llama, se dice dónde está.
        None if p.por_apps => t!("Privacidad y seguridad"),
        None => t!("Accesibilidad"),
    }
}

/// Cómo se da en este Mac.
pub(crate) fn como_se_da(s: &State) -> &Permiso {
    let de_muestra = s.agente.manos.como.as_ref();
    match de_muestra {
        Some(muestra) => muestra,
        None => Permiso::de_este_mac(),
    }
}

/// Lo que tiene que hacer la persona para que siga los pasos del Instalador.
pub(crate) fn falta_para_el_instalador(p: &Permiso) -> String {
    let donde = donde_se_da(p);
    if p.por_apps {
        tf!(
            "Para pulsar los botones del Instalador, macOS te pide permiso: en «{donde}», añade Undaload con «+» y elige el \
             Instalador como app que puede manejar. Solo lo uso cuando me lo dices, y puedes quitarlo después. En cuanto me dejes, sigo."
        )
    } else {
        tf!(
            "Para pulsar botones en otra app, macOS te pide que actives Undaload en «{donde}». Solo lo uso con el \
             Instalador y cuando me lo dices, y puedes quitarlo después. En cuanto lo actives, sigo."
        )
    }
}

/// Lo mismo para manejar Ajustes del Sistema.
pub(crate) fn falta_para_ajustes(p: &Permiso) -> String {
    let donde = donde_se_da(p);
    if p.por_apps {
        tf!(
            "Falta que macOS lo permita: en «{donde}», añade Undaload con «+» y elige las apps que quieras que use Undine. \
             Solo se usa cuando se lo pides"
        )
    } else {
        tf!(
            "Falta que macOS lo permita: activa Undaload en «{donde}». Solo se usa cuando se lo pides a Undine"
        )
    }
}

/// Mira si ha llegado el permiso que se esperaba.
pub(crate) fn latir(s: &mut State, i: usize, tx: &mut Tx) -> bool {
    if !matches!(s.encargos[i].guiado, Some(Guiado::SinPermiso)) {
        return false;
    }
    if permitido(instalador::PAQUETE) {
        empezar(s, i);
        return true;
    }
    crate::reloj::Reloj::Permiso.en(tx, MIRAR_PERMISO);
    false
}

fn empezar(s: &mut State, i: usize) {
    let (Some(paso), Some(paquete)) = (s.encargos[i].actual(), s.encargos[i].paquete().cloned())
    else {
        return;
    };
    let mut siguiendo = Siguiendo::default();
    siguiendo.poner_escape();
    let alto = siguiendo.alto.clone();
    s.encargos[i].guiado = Some(Guiado::Siguiendo(siguiendo));
    s.encargos[i].pasos[paso].marcha = Marcha::EnMarcha;
    let (id, buzon) = (s.encargos[i].id, s.entorno.buzon());
    // La accesibilidad espera a la otra app: necesita su propio hilo.
    std::thread::spawn(move || {
        let abierto = instalador::abrir(&paquete.ruta, false);
        let fin = abierto.clone().and_then(|abierto| {
            let mut ventanas =
                ax::Ventanas::de(abierto.pid).ok_or(t!("No se ha podido ver el Instalador"))?;
            let fin = seguir(
                &mut ventanas,
                &mut Guia::nueva(instalador::vocabulario()),
                &alto,
                Tiempos::default(),
                &mut |suceso| buzon.enviar(Evento::Encargo(id, paso, Noticia::Mano(suceso))),
            );
            acabar(fin, abierto.instalado())
        });
        buzon.enviar(Evento::Encargo(
            id,
            paso,
            Noticia::Fin(fin.map_err(Into::into)),
        ));
        guardar(paquete, abierto);
    });
}

/// Lo que se cuenta al final. Que se instaló lo dice macOS, no la ventana.
fn acabar(fin: Fin, instalado: Instalado) -> Result<Resuelto, String> {
    if instalado == Instalado::Si {
        return Ok(Resuelto::dice(t!("macOS dice que está instalado")));
    }
    Err(match fin {
        // Sin saberlo no se sigue: lo que venga después cuenta con que está.
        Fin::Terminado | Fin::Cerrada if instalado == Instalado::NoSeSabe => {
            t!("No sé si se ha instalado: macOS no lo ha dejado apuntado. Mira en Aplicaciones si está")
        }
        Fin::Terminado | Fin::Cerrada if instalado == Instalado::EnParte => {
            t!("No sé si se ha instalado entero: macOS solo ha apuntado una parte. Mira en Aplicaciones si está y si se abre")
        }
        Fin::Terminado => t!("El Instalador ha llegado al final sin instalar nada"),
        Fin::Cerrada => t!("El Instalador se ha cerrado antes de terminar"),
        Fin::Parado => t!("Parado: el Instalador sigue abierto donde estaba"),
        Fin::Cedido(_) => t!("Te lo dejo: el Instalador sigue abierto donde estaba"),
    }
    .to_owned())
}

/// Apunta lo que acaba de pasar en el Instalador.
pub(crate) fn contar(e: &mut Encargo, suceso: Suceso) {
    let Some(Guiado::Siguiendo(g)) = &mut e.guiado else {
        return;
    };
    match suceso {
        Suceso::Pulsado(funcion) => g.hecho.push(match funcion {
            Funcion::Continuar => t!("Pulso Continuar"),
            Funcion::Instalar => t!("Pulso Instalar"),
            Funcion::Cerrar => t!("Pulso Cerrar"),
            Funcion::Conservar => t!("Pulso Conservar"),
            // La guía no la pulsa nunca.
            Funcion::Licencia => return,
        }),
        Suceso::TeToca(motivo) => {
            g.te_toca = Some(motivo);
            // Escape vuelve a ser suyo: puede querer cerrar con él lo que pide macOS.
            g.escape = None;
        }
        Suceso::Sigo => {
            g.te_toca = None;
            g.hecho.push(t!("Gracias, sigo"));
            g.poner_escape();
        }
    }
}

/// Deja de seguir los pasos y suelta Escape.
pub(crate) fn soltar(guiado: Guiado) {
    if let Guiado::Siguiendo(g) = guiado {
        g.alto.store(true, Ordering::Release);
    }
}

/// Para lo que se esté siguiendo en el Instalador. Dice si había algo.
pub fn parar(s: &mut State) -> bool {
    let id = s
        .encargos
        .iter()
        .find(|e| e.estado == Estado::EnMarcha && matches!(e.guiado, Some(Guiado::Siguiendo(_))))
        .map(|e| e.id);
    if let Some(id) = id {
        encargo::parar(s, id);
    }
    id.is_some()
}

/// Lo que se le dice a la persona cuando le toca.
pub fn te_toca(motivo: Motivo) -> &'static str {
    match motivo {
        Motivo::Clave => {
            t!(
                "macOS pide tu contraseña o un permiso. Contéstalo tú: yo ni lo veo ni lo escribo. \
             Luego sigo."
            )
        }
        Motivo::Licencia => {
            t!("Hay una licencia. Léela y acéptala tú, si te parece bien. Luego sigo.")
        }
        Motivo::Desconocido => {
            t!(
                "Aquí hay algo que no reconozco o que tienes que elegir tú. Contéstalo en el Instalador \
             y sigo."
            )
        }
        Motivo::SinPermiso => {
            t!("macOS no me deja ver el Instalador. Dame permiso o sigue tú los pasos.")
        }
        Motivo::Tarda => t!("Está tardando mucho. Échale un vistazo al Instalador."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_se_entiende_como_atajo() {
        assert!("Escape".parse::<rune::Shortcut>().is_ok());
    }

    /// Cada macOS lo llama de una manera, y desde la 27.3 no hay interruptor: decir el de antes deja a la persona
    /// buscando algo que no está.
    #[test]
    fn el_permiso_se_pide_como_lo_da_este_macos() {
        let con = |nombre: Option<&str>, por_apps| {
            let nombre = nombre.map(str::to_owned);
            let p = Permiso { nombre, por_apps };
            [falta_para_el_instalador(&p), falta_para_ajustes(&p)]
        };
        for dice in con(Some("Control de dispositivos"), false) {
            assert!(
                dice.contains("activ") && dice.contains("«Control de dispositivos»"),
                "{dice}"
            );
        }
        for dice in con(Some("Lo nuevo"), true) {
            assert!(
                dice.contains("«+»") && dice.contains("«Lo nuevo»"),
                "{dice}"
            );
        }
        assert!(con(None, false)[0].contains("«Accesibilidad»"));
        assert!(con(None, true)[0].contains("«Privacidad y seguridad»"));
    }

    #[test]
    fn que_se_instalo_lo_dice_macos_y_no_la_ventana() {
        assert!(acabar(Fin::Cerrada, Instalado::Si).is_ok());
        for fin in [Fin::Terminado, Fin::Cerrada] {
            let duda = acabar(fin, Instalado::NoSeSabe).expect_err("no se sabe");
            assert!(duda.contains("No sé"), "{duda}");
            assert_ne!(duda, acabar(fin, Instalado::No).expect_err("no"));
            let parte = acabar(fin, Instalado::EnParte).expect_err("una parte");
            assert!(parte.contains("entero"), "{parte}");
        }
        for fin in [
            Fin::Terminado,
            Fin::Cerrada,
            Fin::Parado,
            Fin::Cedido(Motivo::Clave),
        ] {
            assert!(acabar(fin, Instalado::No).is_err(), "{fin:?}");
        }
    }
}
