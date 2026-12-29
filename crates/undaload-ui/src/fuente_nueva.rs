//! Las fuentes que el asistente enseña en la conversación, ya probadas, para añadirlas con un toque. Cómo se prueba y
//! se guarda una está en [`crate::webs`]; cuáles proponer, en quien las busca.

use std::time::Duration;

use undaload_navega::dicho::Para;
use undaload_sources::propio::NoVale;

use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Mensaje, Rol, State, Tono};
use crate::webs::{self, Hallada, Hallazgo};

/// Lo que se da a reconocer una. Con más, quien espera cree que se ha colgado.
const PLAZO: Duration = Duration::from_secs(75);

/// Cuándo se vuelve a probar sola la que no contestaba. Después ya lo decide la persona.
const LUEGO: [Duration; 2] = [Duration::from_secs(5 * 60), Duration::from_secs(40 * 60)];

/// Títulos de la prueba que se leen en su tarjeta: bastan para saber si es lo que se busca.
pub(crate) const MUESTRA: usize = 3;

/// Lo que se enseña en un mensaje. Lo que ya está no se mueve: cada una cambia en su sitio.
#[derive(Clone, Debug, PartialEq)]
pub struct Propuestas {
    pub id: u64,
    pub fuentes: Vec<Propuesta>,
    /// Aún se están buscando: cuántas hay que probar y cuántas van. Sin saber cuántas, ceros.
    pub buscando: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Propuesta {
    /// Con el que se guardará, y con el que la conoce el asistente.
    pub id: String,
    pub nombre: String,
    /// Su servidor, como se lee: «mapas.ejemplo.org».
    pub sitio: String,
    /// Qué tiene, en pocas palabras. Vacío si la ha dicho la persona: ya lo sabe.
    pub que_tiene: String,
    /// Con qué se prueba: la dirección de una búsqueda y lo que se busca en ella.
    pub prueba: (String, String),
    pub paso: Paso,
    /// Se ha añadido desde aquí, y desde aquí se puede deshacer.
    pub puesta: bool,
    /// La ha dicho la persona: en cuanto se ve que va, se añade.
    pub directa: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paso {
    Probando,
    Probada(Box<Hallazgo>),
    /// No enseña nada sin una cuenta: dónde se entra.
    Entrar(String),
    /// La pide el propio servidor, sin página: usuario y contraseña.
    Usuario(String),
    /// Quiere saber si es una persona: dónde lo demuestra ella. Aquí no se rodea.
    EsPersona(String),
    /// No quiere programas y no publica otra entrada, o lleva a otra web: dónde se abre, para que busque ella, y por qué.
    EnSuWeb {
        donde: String,
        motivo: String,
    },
    /// No deja buscar, solo enseña lo último: el canal con el que se la puede seguir.
    Seguir(String),
    /// Dice que se ha mudado a esa dirección, de otro dominio: falta que la persona diga que sí.
    SeMuda(String),
    /// Undaload ya busca en ella.
    DeSerie(&'static str),
    Fallo(String),
    /// Ahora no contesta: se vuelve a probar sola. Las veces que se ha hecho ya, y el número de esta espera.
    MasTarde {
        motivo: String,
        van: usize,
        espera: u64,
    },
}

impl Propuesta {
    pub(crate) fn probada(&self) -> Option<&Hallazgo> {
        match &self.paso {
            Paso::Probada(h) => Some(h),
            _ => None,
        }
    }

    /// La que ya se tiene, también si se añadió por otro lado. Quitarla en Fuentes también se nota aquí.
    pub(crate) fn la_tiene(&self, s: &State) -> Option<String> {
        webs::la_tiene(s, self.probada()?)
    }
}

/// Las enseña en un mensaje suyo. Devuelve su número, para contar luego cómo va cada una.
pub(crate) fn proponer(s: &mut State, texto: String, fuentes: Vec<Propuesta>) -> u64 {
    let id = s.entorno.numero();
    s.mensajes.push(Mensaje {
        fuentes: Some(Box::new(Propuestas {
            id,
            fuentes,
            buscando: None,
        })),
        ..Mensaje::nuevo(Rol::Asistente, texto)
    });
    id
}

/// Un mensaje en el que se va contando cómo va la búsqueda de webs. En el mismo saldrán las que valgan.
pub(crate) fn buscando(s: &mut State, texto: String) -> u64 {
    let id = proponer(s, texto, Vec::new());
    if let Some(p) = las_de(s, id).and_then(|m| m.fuentes.as_mut()) {
        p.buscando = Some((0, 0));
    }
    id
}

fn las_de(s: &mut State, id: u64) -> Option<&mut Mensaje> {
    let es = |m: &Mensaje| m.fuentes.as_ref().is_some_and(|p| p.id == id);
    let i = s.mensajes.iter().rposition(es)?;
    Some(&mut s.mensajes[i])
}

pub(crate) fn van(s: &mut State, id: u64, hay: usize, van: usize) {
    if let Some(p) = las_de(s, id).and_then(|m| m.fuentes.as_mut())
        && p.buscando.is_some()
    {
        p.buscando = Some((hay, van));
    }
}

/// Ya se sabe: lo que se dice, y las que hay que enseñar.
pub(crate) fn acabar(s: &mut State, id: u64, dicho: String, fuentes: Vec<Propuesta>) {
    if let Some(m) = las_de(s, id) {
        m.texto = dicho;
        if let Some(p) = m.fuentes.as_mut() {
            (p.fuentes, p.buscando) = (fuentes, None);
        }
    }
    if ya_lo_habia_dicho(s, id) {
        let queda = s.mensajes.len() - 1;
        s.mensajes.truncate(queda);
    }
}

/// Una tarea que lo intenta varias veces acaba diciendo lo mismo otras tantas: basta con una. Solo si es lo último y no enseña nada.
fn ya_lo_habia_dicho(s: &State, id: u64) -> bool {
    let vacia = |m: &Mensaje| {
        let suyas = m.fuentes.as_ref();
        suyas.is_some_and(|p| p.fuentes.is_empty() && p.buscando.is_none())
    };
    let Some((ultimo, antes)) = s.mensajes.split_last() else {
        return false;
    };
    ultimo.fuentes.as_ref().is_some_and(|p| p.id == id)
        && vacia(ultimo)
        && antes
            .iter()
            .rev()
            .take_while(|m| m.rol != Rol::Usuario)
            .any(|m| vacia(m) && m.texto == ultimo.texto)
}

fn una(s: &mut State, id: u64, cual: usize) -> Option<&mut Propuesta> {
    let es = |m: &Mensaje| m.fuentes.as_ref().is_some_and(|p| p.id == id);
    let i = s.mensajes.iter().rposition(es)?;
    s.mensajes[i].fuentes.as_mut()?.fuentes.get_mut(cual)
}

/// Ya se sabe qué da una.
pub(crate) fn recibir(s: &mut State, id: u64, cual: usize, mut paso: Paso) {
    if let Paso::MasTarde { van, espera, .. } = &mut paso {
        *espera = s.entorno.numero();
        let (cuanto, suya) = (LUEGO[(*van).min(LUEGO.len() - 1)], *espera);
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            tokio::time::sleep(cuanto).await;
            buzon.enviar(Evento::FuenteOtraVez(id, cual, suya));
        });
    }
    // Lo que se ha añadido ya no cambia: se guardaría otra cosa de la que se leyó.
    if let Some(p) = una(s, id, cual).filter(|p| !p.puesta) {
        p.paso = paso;
        if p.directa && p.probada().is_some() {
            anadir(s, id, cual);
        }
    }
    crate::agente::fuentes_probadas(s, id);
}

/// Ha pasado el rato de la que no contestaba. Si se ha probado a mano mientras tanto, esa espera ya no es la suya.
pub(crate) fn otra_vez(s: &mut State, id: u64, cual: usize, suya: u64) {
    if let Some(Paso::MasTarde { van, espera, .. }) = una(s, id, cual).map(|p| &p.paso)
        && *espera == suya
    {
        let van = *van + 1;
        probar(s, id, cual, van);
    }
}

/// Lo que ha dado la que se ha vuelto a probar sola: se cuenta, salvo que siga sin contestar y quede otra vez.
pub(crate) fn recibir_luego(s: &mut State, id: u64, cual: usize, paso: Paso) {
    let sigue = matches!(paso, Paso::MasTarde { .. });
    recibir(s, id, cual, paso);
    let Some(p) = una(s, id, cual).filter(|_| !sigue) else {
        return;
    };
    let (tono, dicho) = match &p.paso {
        Paso::Fallo(_) => (
            Tono::Mal(Sujeto::llamado(&p.nombre)),
            t!("He vuelto a probar una fuente y no se puede añadir"),
        ),
        _ if p.puesta => (Tono::Bien, t!("Añadida: ya se busca en ella")),
        _ => (Tono::Bien, t!("La fuente que no contestaba ya contesta")),
    };
    // De la que ha salido mal, su nombre va delante.
    let nombre = if tono.malo() {
        String::new()
    } else {
        p.nombre.clone()
    };
    s.anuncios.push(dicho.to_owned());
    if s.pantalla != crate::state::Pantalla::Asistente {
        s.avisar_de(tono, dicho, &nombre);
    }
    crate::agente::avisar_fuera(s, dicho);
}

/// Las de ese número, con lo que se sabe de cada una.
pub(crate) fn suyas(s: &State, id: u64) -> Option<&Propuestas> {
    let todas = s.mensajes.iter().rev().filter_map(|m| m.fuentes.as_deref());
    todas.into_iter().find(|p| p.id == id)
}

/// Dónde está la que se guardará con ese identificador.
pub(crate) fn por_su_id(s: &State, id: &str) -> Option<(u64, usize)> {
    s.mensajes.iter().rev().find_map(|m| {
        let p = m.fuentes.as_ref()?;
        Some((p.id, p.fuentes.iter().position(|f| f.id == id)?))
    })
}

/// La persona ha entrado en su web: se prueba otra vez, ya con su cuenta.
pub(crate) fn ya_se_ha_entrado(s: &mut State, id: &str) {
    if let Some((id, cual)) = por_su_id(s, id) {
        probar_otra_vez(s, id, cual);
    }
}

pub(crate) fn anadir(s: &mut State, id: u64, cual: usize) {
    let Some(h) = una(s, id, cual).and_then(|p| p.probada().cloned()) else {
        return;
    };
    let Some(suya) = una(s, id, cual).map(|p| p.id.clone()) else {
        return;
    };
    let nombre = h.buscador.nombre.clone();
    match webs::anadir(s, &suya, h) {
        Ok(_) => {
            if let Some(p) = una(s, id, cual) {
                p.puesta = true;
            }
        }
        Err(no) => s.avisar(Tono::Mal(Sujeto::llamado(nombre)), no),
    }
}

pub(crate) fn deshacer(s: &mut State, id: u64, cual: usize) {
    let suya = una(s, id, cual).cloned();
    if let Some(web) = suya.as_ref().and_then(|p| p.la_tiene(s)) {
        webs::quitar(s, &web);
        // Se dice en su tarjeta, y desde ella se vuelve a poner.
        s.aviso = None;
    }
    if let Some(p) = una(s, id, cual) {
        p.puesta = false;
    }
}

/// Abre la suya en el navegador de Undaload: ahí busca ella, y lo que baje llega igual.
pub(crate) fn abrir_su_web(s: &mut State, id: u64, cual: usize) {
    let Some(Paso::EnSuWeb { donde, .. }) = una(s, id, cual).map(|p| p.paso.clone()) else {
        return;
    };
    let donde = if donde.contains("://") {
        donde
    } else {
        format!("https://{donde}")
    };
    crate::navegador::puente::abrir_aqui(s, &donde);
}

pub(crate) fn probar_otra_vez(s: &mut State, id: u64, cual: usize) {
    probar(s, id, cual, 0);
}

/// La persona ha dicho que sí: se prueba donde dice que está ahora, sin nada de lo que se supiera de la de antes.
pub(crate) fn mudarla(s: &mut State, id: u64, cual: usize) {
    let Some(p) = una(s, id, cual) else { return };
    let Paso::SeMuda(nueva) = p.paso.clone() else {
        return;
    };
    let sitio = reqwest::Url::parse(&nueva)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    if p.nombre == p.sitio {
        p.nombre.clone_from(&sitio);
    }
    (p.sitio, p.prueba.0) = (sitio, nueva);
    let suya = p.id.clone();
    s.entorno.infra.vivas().quitar_acceso(&suya);
    probar(s, id, cual, 0);
}

/// Ha dicho que no: ni se prueba allí ni se añade.
pub(crate) fn dejarla(s: &mut State, id: u64, cual: usize) {
    if let Some(p) = una(s, id, cual)
        && let Paso::SeMuda(nueva) = &p.paso
    {
        let otra = webs::servidor(nueva).unwrap_or_default();
        p.paso = Paso::Fallo(NoVale::OtraWeb(otra).frase());
    }
}

/// `van` son las veces que se ha vuelto a probar sola.
fn probar(s: &mut State, id: u64, cual: usize, van: usize) {
    let Some(p) = una(s, id, cual) else { return };
    p.paso = Paso::Probando;
    let ((direccion, palabra), suya) = (p.prueba.clone(), p.id.clone());
    webs::preparar_ojos(s);
    let (infra, buzon) = (s.entorno.infra.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let palabra = Some(palabra.trim()).filter(|p| !p.is_empty());
        let acceso = infra.vivas().acceso(&suya);
        let prueba = webs::reconocer(&direccion, palabra, acceso, true, &infra);
        let fin = tokio::time::timeout(PLAZO, prueba).await;
        let paso = match fin {
            Ok(Ok(Hallada::Web(h) | Hallada::Indexador(h))) => Paso::Probada(h),
            Ok(Err(NoVale::PideEntrar)) => Paso::Entrar(webs::separar(&direccion).0),
            Ok(Err(NoVale::PideUsuario)) => Paso::Usuario(webs::separar(&direccion).0),
            Ok(Err(NoVale::PidePersona)) => Paso::EsPersona(webs::separar(&direccion).0),
            Ok(Err(NoVale::SoloLoUltimo(canal))) => Paso::Seguir(canal),
            Ok(Err(NoVale::SeMuda(nueva))) => Paso::SeMuda(nueva),
            Ok(Err(no)) if no.no_quiere_programas() || matches!(no, NoVale::OtraWeb(_)) => {
                Paso::EnSuWeb {
                    donde: webs::separar(&direccion).0,
                    motivo: no.frase(),
                }
            }
            Ok(Err(no)) => Paso::Fallo(no.frase()),
            Err(_) => Paso::Fallo(t!("esa web tarda demasiado en contestar").to_owned()),
        };
        let paso = match paso {
            Paso::Fallo(motivo)
                if van < LUEGO.len() && NoVale::Otro(motivo.clone()).es_pasajero() =>
            {
                Paso::MasTarde {
                    motivo,
                    van,
                    espera: 0,
                }
            }
            otro => otro,
        };
        buzon.enviar(if van == 0 {
            Evento::FuentePropuesta(id, cual, paso)
        } else {
            Evento::FuenteDeLuego(id, cual, paso)
        });
    });
}

/// Abre el cuadro de seguir un canal, con el suyo puesto y ya leyéndose.
pub(crate) fn seguir(s: &mut State, id: u64, cual: usize) {
    let Some(Paso::Seguir(canal)) = una(s, id, cual).map(|p| p.paso.clone()) else {
        return;
    };
    crate::runtime::abrir_canal(s);
    if let Some(crate::state::Dialogo::Canal { url, .. }) = &mut s.dialogo {
        *url = rune::TextEdit::new(canal);
    }
    crate::runtime::probar_canal(s);
}

/// Se entra en su web, a la vista: lo que se escriba allí no lo ve el asistente.
pub(crate) fn entrar(s: &mut State, id: u64, cual: usize) {
    let _ = se_entra(s, id, cual);
}

/// Lo mismo, y dice si se le ha abierto.
pub(crate) fn se_entra(s: &mut State, id: u64, cual: usize) -> bool {
    let Some((suya, nombre, paso)) =
        una(s, id, cual).map(|p| (p.id.clone(), p.nombre.clone(), p.paso.clone()))
    else {
        return false;
    };
    match paso {
        Paso::Entrar(donde) => webs::entrar_en(s, &suya, donde, nombre, Para::Entrar),
        Paso::EsPersona(donde) => webs::entrar_en(s, &suya, donde, nombre, Para::Comprobar),
        Paso::Usuario(donde) => webs::pedir_usuario(s, &suya, &donde, nombre),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_mismo_no_se_dice_dos_veces() {
        let mut s = State::default();
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "busca mapas"));
        for dicho in [
            "No hay ninguna.",
            "No hay ninguna.",
            "He probado 2.",
            "No hay ninguna.",
        ] {
            let id = buscando(&mut s, "Busco…".into());
            acabar(&mut s, id, dicho.into(), Vec::new());
        }
        let dichos: Vec<&str> = s.mensajes.iter().map(|m| m.texto.as_str()).collect();
        assert_eq!(dichos, ["busca mapas", "No hay ninguna.", "He probado 2."]);
        // Si lo vuelve a pedir, se le contesta.
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "otra vez"));
        let id = buscando(&mut s, "Busco…".into());
        acabar(&mut s, id, "No hay ninguna.".into(), Vec::new());
        assert_eq!(s.mensajes.len(), 5);
    }
}
