//! Compartir carpetas: lo que se ve y lo que se puede hacer. El trabajo lo lleva [`taller`].
//!
//! De fábrica, en privado: por Tor y solo a quien tenga una invitación. Con cualquiera es otra elección, por
//! carpeta, y sale por la VPN o no sale. Nada de aquí pasa por el asistente ni por la copia para otro Mac.

pub(crate) mod claves;
pub mod taller;

#[cfg(test)]
mod pruebas;

mod codigo;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use rune::{TextEdit, Tx};
use tokio_util::sync::CancellationToken;
use undaload_compartir::filtro::{Cuidado, Persona};
use undaload_compartir::invitacion::{self, Usos};
use undaload_engines::store::carpetas::{Con, Red};

use crate::errores::Sujeto;
use crate::state::{Dialogo, Pantalla, State, Tono};
use crate::vista::carpetas::ficha::vale;
use taller::{DeOtro, Eleccion, Examen, Foto, Llegada, Suya, Taller};

/// Lo que cuenta el taller cuando acaba algo que se le ha pedido.
#[derive(Debug)]
pub enum Suceso {
    /// Se ha mirado una carpeta. El número dice cuál: puede haberse pedido otra después.
    Examinada(u64, Result<Box<Examen>, String>),
    /// Se comparte, y su primera invitación.
    Compartida(Result<(i64, Option<(i64, String)>), String>),
    /// El enlace de una invitación nueva o de una de antes.
    Enlace(i64, Result<(i64, String), String>),
    /// Lo que decía el código de una imagen.
    Leida(Result<String, String>),
    /// Se ha guardado una invitación recibida.
    Recibida(Result<i64, String>),
    /// No se ha podido hacer algo.
    NoHaIdo(String),
}

/// Lo que se está mirando con detalle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abierta {
    Suya(i64),
    DeOtro(i64),
}

/// Lo que recuerda la pantalla.
#[derive(Debug, Default)]
pub struct Carpetas {
    pub foto: Foto,
    /// Ya se ha sabido algo del taller: antes de eso no se dice que no hay nada.
    pub sabido: bool,
    pub abierta: Option<Abierta>,
    /// En la ficha abierta, quién entra va delante de cómo se comparte. Lo decide [`Carpetas::abrir`].
    pub(crate) invitados_delante: bool,
    /// Se ven los que no salen, por motivo.
    pub ver_apartados: bool,
    /// La invitación de la que se está viendo qué se ha llevado, con cada archivo y cuándo.
    pub llevado: Option<(i64, Vec<(String, i64)>)>,
    /// Lo marcado para bajar de la carpeta de otro. Vacío, todo.
    pub marcados: BTreeSet<String>,
    pub(crate) taller: Option<Taller>,
    examen: u64,
    corte: CancellationToken,
}

impl Carpetas {
    /// Abre una ficha, o la cierra. Si alguien puede entrar, en ella va delante quién entra; y así se queda hasta que se
    /// cierre o se abra otra, para que nada cambie de sitio delante de quien retira una invitación o hace la primera.
    pub(crate) fn abrir(&mut self, cual: Option<Abierta>) {
        if self.abierta != cual {
            let suya = match cual {
                Some(Abierta::Suya(id)) => self.suya(id),
                _ => None,
            };
            self.invitados_delante =
                suya.is_some_and(|c| c.invitaciones.iter().any(|(i, _)| vale(i)));
        }
        self.abierta = cual;
    }

    #[must_use]
    pub fn suya(&self, id: i64) -> Option<&Suya> {
        self.foto.suyas.iter().find(|c| c.ficha.id == id)
    }

    #[must_use]
    pub fn de_otro(&self, id: i64) -> Option<&DeOtro> {
        self.foto.recibidas.iter().find(|c| c.ficha.id == id)
    }

    /// No hay nada, ni suyo ni de nadie.
    #[must_use]
    pub fn vacia(&self) -> bool {
        self.foto.suyas.is_empty() && self.foto.recibidas.is_empty()
    }

    /// Hay alguna que no está parada.
    #[must_use]
    pub fn alguna_en_marcha(&self) -> bool {
        let entregada = |c: &Suya| {
            c.ficha.solo.is_some() && c.invitaciones.iter().any(|(i, _)| i.entregada.is_some())
        };
        self.foto
            .suyas
            .iter()
            .any(|c| !c.ficha.parada && !entregada(c))
    }
}

/// Cuánto vale una invitación.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plazo {
    UnDia,
    /// Lo de fábrica: da tiempo a usarla y no se queda abierta para siempre.
    #[default]
    UnaSemana,
    UnMes,
    Siempre,
}

impl Plazo {
    pub const TODOS: [Self; 4] = [Self::UnDia, Self::UnaSemana, Self::UnMes, Self::Siempre];

    #[must_use]
    pub fn nombre(self) -> &'static str {
        match self {
            Self::UnDia => t!("1 día"),
            Self::UnaSemana => t!("7 días"),
            Self::UnMes => t!("30 días"),
            Self::Siempre => t!("Sin fin"),
        }
    }

    /// Los de lo que se manda a una persona: siempre caduca.
    pub const CON_FIN: [Self; 3] = [Self::UnDia, Self::UnaSemana, Self::UnMes];

    fn hasta(self) -> Option<u64> {
        const DIA: u64 = 24 * 60 * 60;
        let dura = match self {
            Self::UnDia => DIA,
            Self::UnaSemana => 7 * DIA,
            Self::UnMes => 30 * DIA,
            Self::Siempre => return None,
        };
        Some(invitacion::ahora() + dura)
    }
}

/// Los cuadros de las carpetas.
#[derive(Clone, Debug)]
pub enum Cuadro {
    /// Mirando una carpeta antes de compartirla.
    Mirando(PathBuf),
    /// Lo que saldrá, con quién y por dónde.
    Elegir {
        examen: Box<Examen>,
        elegido: Eleccion,
        /// Ha dicho que sí a compartir una carpeta que tiene de todo.
        seguro: bool,
        /// Ha dicho que sí a salir por su conexión normal.
        a_la_vista: bool,
        ver_apartados: bool,
        haciendo: bool,
    },
    /// Para quién es una invitación nueva.
    Invitar {
        carpeta: i64,
        para: TextEdit,
        plazo: Plazo,
        /// Se acaba en cuanto se lo lleve, y solo entra el primero que la use.
        una_vez: bool,
        haciendo: bool,
    },
    /// Un archivo para una persona que está lejos: una vez, y caduca.
    Mandar {
        ruta: PathBuf,
        tamano: u64,
        para: TextEdit,
        plazo: Plazo,
        haciendo: bool,
    },
    /// La invitación, para copiarla.
    Invitacion {
        carpeta: i64,
        invitacion: i64,
        enlace: String,
        copiado: bool,
        /// Se está viendo también como QR, que solo entiende otro Undaload.
        qr: bool,
    },
    /// Una invitación que ha llegado. No se conecta con nadie hasta que se diga.
    Abrir {
        texto: TextEdit,
        fallo: Option<String>,
        haciendo: bool,
    },
    /// ¿Dejar de compartirla?
    Quitar { id: i64, nombre: String },
    /// ¿Retirar una invitación?
    Retirar {
        carpeta: i64,
        invitacion: i64,
        nombre: String,
    },
    /// ¿Que salga por la conexión de siempre?
    ALaVista { id: i64 },
}

impl Cuadro {
    pub(crate) fn con_algo_escrito(&self) -> bool {
        match self {
            Self::Invitar { para, .. } | Self::Mandar { para, .. } => !para.text.trim().is_empty(),
            Self::Abrir { texto, .. } => !texto.text.trim().is_empty(),
            _ => false,
        }
    }

    pub(crate) fn foco(&self) -> &'static str {
        match self {
            Self::Mirando(_)
            | Self::Elegir { .. }
            | Self::Quitar { .. }
            | Self::Retirar { .. }
            | Self::ALaVista { .. } => "cancelar",
            Self::Invitar { .. } | Self::Mandar { .. } => "para-quien",
            Self::Invitacion { .. } => "copiar-invitacion",
            Self::Abrir { .. } => "invitacion-recibida",
        }
    }
}

/// Pone en marcha lo que se compartía. Al abrir la app.
pub fn empezar(s: &mut State) {
    let Some(datos) = s
        .entorno
        .junto_a_ajustes("carpetas")
        .and_then(|c| c.parent().map(PathBuf::from))
    else {
        return;
    };
    let taller = Taller::nuevo(taller::Piezas {
        motores: s.entorno.motores(),
        llavero: s.entorno.llavero(),
        buzon: s.entorno.buzon(),
        pulso: s.entorno.pulso(),
        por_repetir: Arc::clone(&s.entorno.por_repetir),
        asa: s.entorno.asa(),
        datos,
        persona: Persona::de_este_mac(),
        con_tor: !undaload_sistema::desarrollo::solo_en_este_mac()
            || std::env::var_os("UNDALOAD_CON_TOR").is_some(),
        donde: s.entorno.salida.mirar(),
    });
    let suyo = taller.clone();
    s.carpetas.taller = Some(taller);
    s.entorno.lanzar(async move { suyo.reanudar() });
}

/// De una invitación se enseñan como mucho los últimos que se ha llevado.
pub(crate) const LLEVADOS: usize = 50;

/// Enseña qué se ha llevado una invitación, o deja de enseñarlo.
pub fn alternar_llevado(s: &mut State, invitacion: i64) {
    if s.carpetas
        .llevado
        .take()
        .is_none_or(|(id, _)| id != invitacion)
    {
        leer_llevado(s, invitacion);
    }
}

fn leer_llevado(s: &mut State, invitacion: i64) {
    match s.entorno.motores().store().bajado_con(invitacion, LLEVADOS) {
        Ok(suyos) => s.carpetas.llevado = Some((invitacion, suyos)),
        Err(e) => s.avisar(
            Tono::Mal(Sujeto::llamado(t!("Compartir"))),
            undaload_engines::fallos::en_frase(e),
        ),
    }
}

/// Lo que ha contado el taller.
pub(crate) fn recibir_foto(s: &mut State, foto: Foto) {
    s.carpetas.foto = foto;
    if let Some((id, _)) = s.carpetas.llevado {
        leer_llevado(s, id);
    }
    s.carpetas.sabido = true;
    let sigue = match s.carpetas.abierta {
        Some(Abierta::Suya(id)) => s.carpetas.suya(id).is_some(),
        Some(Abierta::DeOtro(id)) => s.carpetas.de_otro(id).is_some(),
        None => true,
    };
    if !sigue {
        s.carpetas.abierta = None;
    }
    crate::runtime::desvelar_si_toca(s);
}

fn cuadro(s: &mut State) -> Option<&mut Cuadro> {
    match &mut s.dialogo {
        Some(Dialogo::Carpetas(c)) => Some(c),
        _ => None,
    }
}

pub(crate) fn recibir(s: &mut State, suceso: Suceso) {
    match suceso {
        Suceso::Examinada(cual, fin) => {
            let esperaba = matches!(cuadro(s), Some(Cuadro::Mirando(_)));
            if cual != s.carpetas.examen || !esperaba {
                return;
            }
            match fin {
                Ok(examen) => {
                    s.poner(Dialogo::Carpetas(Cuadro::Elegir {
                        elegido: Eleccion {
                            con: Con::Invitados,
                            red: Red::LaVpn,
                            ed2k: false,
                            lo_nuevo: true,
                            sin_lugar: true,
                        },
                        examen,
                        seguro: false,
                        a_la_vista: false,
                        ver_apartados: false,
                        haciendo: false,
                    }));
                }
                Err(motivo) => {
                    s.dialogo = None;
                    s.avisar(Tono::Mal(Sujeto::llamado(t!("Compartir"))), motivo);
                }
            }
        }
        Suceso::Compartida(Ok((id, primera))) => {
            crate::vista::undine::apuntar(s, crate::vista::undine::Cosa::Compartido, 1, None);
            // Si lo ha pedido hablando, sigue delante lo que se le estaba contando.
            if !crate::directo::se_queda_aqui(s) {
                s.ir_a(Pantalla::Compartir);
            }
            s.carpetas.abrir(Some(Abierta::Suya(id)));
            // El taller aún no ha contado lo que tiene, y la primera invitación ya está hecha.
            s.carpetas.invitados_delante |= primera.is_some();
            let esperaba = matches!(cuadro(s), Some(Cuadro::Elegir { haciendo: true, .. }));
            if !esperaba {
                return;
            }
            s.dialogo = None;
            if let Some((invitacion, enlace)) = primera {
                s.poner(Dialogo::Carpetas(Cuadro::Invitacion {
                    carpeta: id,
                    invitacion,
                    enlace,
                    copiado: false,
                    qr: false,
                }));
            }
        }
        Suceso::Enlace(carpeta, Ok((invitacion, enlace))) => {
            // Si se ha abierto otra cosa mientras, la invitación está en su lista.
            let libre = s.dialogo.is_none()
                || matches!(
                    cuadro(s),
                    Some(
                        Cuadro::Invitar { haciendo: true, .. }
                            | Cuadro::Mandar { haciendo: true, .. }
                    )
                );
            if libre {
                s.poner(Dialogo::Carpetas(Cuadro::Invitacion {
                    carpeta,
                    invitacion,
                    enlace,
                    copiado: false,
                    qr: false,
                }));
            }
        }
        Suceso::Leida(fin) => {
            if let Some(Cuadro::Abrir { texto, fallo, .. }) = cuadro(s) {
                match fin {
                    Ok(enlace) => (*texto, *fallo) = (TextEdit::new(&enlace), None),
                    Err(motivo) => *fallo = Some(motivo),
                }
            }
        }
        Suceso::Recibida(Ok(id)) => {
            if matches!(cuadro(s), Some(Cuadro::Abrir { .. })) {
                s.dialogo = None;
            }
            s.ir_a(Pantalla::Compartir);
            s.carpetas.marcados.clear();
            s.carpetas.abierta = Some(Abierta::DeOtro(id));
        }
        Suceso::Compartida(Err(motivo))
        | Suceso::Enlace(_, Err(motivo))
        | Suceso::Recibida(Err(motivo))
        | Suceso::NoHaIdo(motivo) => {
            if let Some(
                Cuadro::Elegir { haciendo, .. }
                | Cuadro::Invitar { haciendo, .. }
                | Cuadro::Mandar { haciendo, .. }
                | Cuadro::Abrir { haciendo, .. },
            ) = cuadro(s)
            {
                *haciendo = false;
            }
            if let Some(taller) = &s.carpetas.taller {
                taller.repetir();
            }
            s.avisar(Tono::Mal(Sujeto::llamado(t!("Compartir"))), motivo);
        }
    }
}

/// Pide una carpeta para compartirla.
pub fn elegir(tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_folder(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => proponer(s, ruta),
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("carpetas")),
        },
    );
}

/// Mira una carpeta y enseña lo que saldría de ella. Aún no se comparte nada.
pub fn proponer(s: &mut State, ruta: PathBuf) {
    let Some(taller) = s.carpetas.taller.clone() else {
        sin_datos(s, Sujeto::archivo(&ruta));
        return;
    };
    s.carpetas.corte.cancel();
    s.carpetas.corte = CancellationToken::new();
    s.carpetas.examen += 1;
    let (cual, corte, buzon) = (
        s.carpetas.examen,
        s.carpetas.corte.clone(),
        s.entorno.buzon(),
    );
    s.abrir(Dialogo::Carpetas(Cuadro::Mirando(ruta.clone())));
    s.entorno.lanzar(async move {
        let fin = taller.examinar(ruta, corte).await.map(Box::new);
        buzon.enviar(crate::runtime::Evento::DeCarpetas(Suceso::Examinada(
            cual, fin,
        )));
    });
}

/// Hace algo con el taller fuera del hilo de la interfaz, y cuenta si no ha podido.
fn pedir<F>(s: &mut State, que: impl FnOnce(Taller) -> F)
where
    F: Future<Output = Option<Suceso>> + Send + 'static,
{
    let Some(taller) = s.carpetas.taller.clone() else {
        return;
    };
    let (tarea, buzon) = (que(taller), s.entorno.buzon());
    s.entorno.lanzar(async move {
        if let Some(suceso) = tarea.await {
            buzon.enviar(crate::runtime::Evento::DeCarpetas(suceso));
        }
    });
}

/// Lo que falta para poder compartir lo del cuadro; nada si ya se puede.
#[must_use]
pub fn que_falta(c: &Cuadro) -> Option<&'static str> {
    let Cuadro::Elegir {
        examen,
        elegido,
        seguro,
        a_la_vista,
        ..
    } = c
    else {
        return None;
    };
    match examen.cuidado {
        Cuidado::Nunca(motivo) => return Some(motivo),
        Cuidado::DeTodo(_) if !*seguro => {
            return Some(t!("Confirma que quieres compartirla entera"));
        }
        _ => {}
    }
    if examen.mirada.0.salen.is_empty() {
        return Some(t!("No hay nada que pueda salir de esta carpeta"));
    }
    let publica = elegido.con == Con::Cualquiera;
    (publica && elegido.red == Red::Normal && !*a_la_vista)
        .then_some(t!("Confirma que se verá tu dirección"))
}

/// Comparte lo que enseña el cuadro.
pub fn compartir(s: &mut State) {
    let Some(c) = cuadro(s) else { return };
    if que_falta(c).is_some() {
        return;
    }
    let Cuadro::Elegir {
        examen,
        elegido,
        haciendo,
        ..
    } = c
    else {
        return;
    };
    if std::mem::replace(haciendo, true) {
        return;
    }
    let (examen, elegido) = (examen.clone(), elegido.clone());
    pedir(s, |taller| async move {
        Some(Suceso::Compartida(taller.compartir(&examen, elegido).await))
    });
}

/// Abre el cuadro de invitar a alguien.
pub fn invitar(s: &mut State, carpeta: i64) {
    s.abrir(Dialogo::Carpetas(Cuadro::Invitar {
        carpeta,
        para: TextEdit::new(""),
        plazo: Plazo::default(),
        una_vez: false,
        haciendo: false,
    }));
}

/// Sin los datos abiertos no hay con qué compartir: suele arreglarse al volver a abrir.
fn sin_datos(s: &mut State, de: Sujeto) {
    s.avisar_con_salida(
        de,
        t!("Ahora no se puede compartir: tus datos no están abiertos"),
        crate::errores::Lleva::VolverAAbrir,
    );
}

/// Abre el cuadro de mandar un archivo a una persona que está lejos: por Tor, una vez y con fecha de fin. Es lo
/// que hay que llamar desde «Enviar».
pub fn proponer_mandar(s: &mut State, ruta: PathBuf) {
    if s.carpetas.taller.is_none() {
        sin_datos(s, Sujeto::archivo(&ruta));
        return;
    }
    let Some(tamano) = std::fs::metadata(&ruta)
        .ok()
        .filter(std::fs::Metadata::is_file)
    else {
        // Una carpeta se comparte entera; lo demás es que ya no está o no se deja leer.
        if ruta.is_dir() {
            return proponer(s, ruta);
        }
        return crate::movido::decir(s, None, &ruta);
    };
    s.abrir(Dialogo::Carpetas(Cuadro::Mandar {
        ruta,
        tamano: tamano.len(),
        para: TextEdit::new(""),
        plazo: Plazo::default(),
        haciendo: false,
    }));
}

/// Manda el archivo del cuadro: al acabar enseña su enlace.
pub fn mandar(s: &mut State) {
    let Some(Cuadro::Mandar {
        ruta,
        para,
        plazo,
        haciendo,
        ..
    }) = cuadro(s)
    else {
        return;
    };
    if std::mem::replace(haciendo, true) {
        return;
    }
    let para: String = para.text.trim().chars().take(60).collect();
    let (ruta, caduca) = (ruta.clone(), plazo.hasta());
    pedir(s, move |taller| async move {
        Some(match taller.mandar(ruta, para, caduca).await {
            Ok((carpeta, invitacion, enlace)) => Suceso::Enlace(carpeta, Ok((invitacion, enlace))),
            Err(motivo) => Suceso::NoHaIdo(motivo),
        })
    });
}

/// Hace la invitación del cuadro.
pub fn crear_invitacion(s: &mut State) {
    let Some(Cuadro::Invitar {
        carpeta,
        para,
        plazo,
        una_vez,
        haciendo,
    }) = cuadro(s)
    else {
        return;
    };
    if std::mem::replace(haciendo, true) {
        return;
    }
    let usos = if *una_vez {
        Usos::Uno(None)
    } else {
        Usos::Muchos
    };
    let nombre: String = para.text.trim().chars().take(60).collect();
    let (carpeta, caduca) = (*carpeta, plazo.hasta());
    pedir(s, move |taller| async move {
        let fin = taller.invitar(carpeta, nombre, caduca, usos).await;
        Some(Suceso::Enlace(carpeta, fin))
    });
}

/// Vuelve a enseñar una invitación.
pub fn ensenar_invitacion(s: &mut State, carpeta: i64, invitacion: i64) {
    if s.carpetas.taller.is_none() {
        return sin_datos(s, Sujeto::LaApp);
    }
    pedir(s, move |taller| async move {
        let fin = taller.enlace(carpeta, invitacion).await;
        Some(Suceso::Enlace(carpeta, fin.map(|e| (invitacion, e))))
    });
}

/// Copia el enlace del cuadro. Es una llave: los historiales del portapapeles no lo guardan, y pasado un rato
/// se borra de él.
pub fn copiar(s: &mut State, tx: &mut Tx) {
    const DURA: std::time::Duration = std::time::Duration::from_secs(10 * 60);
    let Some(Cuadro::Invitacion {
        enlace, copiado, ..
    }) = cuadro(s)
    else {
        return;
    };
    *copiado = true;
    tx.copy_secret(enlace.clone(), DURA);
}

/// Enseña la invitación como QR, o lo quita.
pub fn alternar_qr(s: &mut State) {
    if let Some(Cuadro::Invitacion { qr, .. }) = cuadro(s) {
        *qr = !*qr;
    }
}

/// Retira la invitación del cuadro.
pub fn retirar(s: &mut State) {
    let Some(Cuadro::Retirar {
        carpeta,
        invitacion,
        ..
    }) = cuadro(s)
    else {
        return;
    };
    let (carpeta, invitacion) = (*carpeta, *invitacion);
    s.dialogo = None;
    pedir(s, move |taller| async move {
        let fin = taller.retirar(carpeta, invitacion).await;
        fin.err().map(Suceso::NoHaIdo)
    });
}

/// Cambia algo de una carpeta.
pub fn cambiar(
    s: &mut State,
    id: i64,
    cambio: impl FnOnce(&mut undaload_engines::store::carpetas::Carpeta) + Clone + Send + 'static,
) {
    // Se ve ya: el taller tarda un momento en contestar.
    if let Some(c) = s.carpetas.foto.suyas.iter_mut().find(|c| c.ficha.id == id) {
        cambio.clone()(&mut c.ficha);
        if c.ficha.parada {
            c.marcha = taller::Marcha::Parada;
        } else if c.marcha == taller::Marcha::Parada {
            c.marcha = taller::Marcha::Mirando;
        }
    }
    pedir(s, move |taller| async move {
        taller.cambiar(id, cambio).await.err().map(Suceso::NoHaIdo)
    });
}

/// Por dónde sale una carpeta pública. La conexión normal se pregunta antes.
pub fn elegir_red(s: &mut State, id: i64, red: Red) {
    if red == Red::Normal {
        s.abrir(Dialogo::Carpetas(Cuadro::ALaVista { id }));
    } else {
        cambiar(s, id, move |c| {
            c.red = red;
            c.ed2k = false;
        });
    }
}

/// La persona ha dicho que sí a que se vea su dirección.
pub fn a_la_vista(s: &mut State) {
    let Some(Cuadro::ALaVista { id }) = cuadro(s) else {
        return;
    };
    let id = *id;
    s.dialogo = None;
    cambiar(s, id, |c| c.red = Red::Normal);
}

/// Deja salir los archivos nuevos que esperaban.
pub fn dejar_salir(s: &mut State, id: i64) {
    // Se ve ya, como al cambiar algo.
    if let Some(c) = s.carpetas.foto.suyas.iter_mut().find(|c| c.ficha.id == id) {
        c.esperan = 0;
    }
    pedir(s, move |taller| async move {
        taller
            .dejar_salir_lo_de_ahora(id)
            .err()
            .map(Suceso::NoHaIdo)
    });
}

/// Para todo lo que se comparte, o lo pone en marcha.
pub fn parar_todo(s: &mut State, parado: bool) {
    for c in &mut s.carpetas.foto.suyas {
        c.ficha.parada = parado;
        c.marcha = if parado {
            taller::Marcha::Parada
        } else {
            taller::Marcha::Mirando
        };
    }
    pedir(s, move |taller| async move {
        taller.parar_todas(parado).await.err().map(Suceso::NoHaIdo)
    });
}

/// Deja de compartir la carpeta del cuadro y olvida lo suyo.
pub fn quitar(s: &mut State) {
    let Some(Cuadro::Quitar { id, .. }) = cuadro(s) else {
        return;
    };
    let id = *id;
    s.dialogo = None;
    s.carpetas.abierta = None;
    s.carpetas.foto.suyas.retain(|c| c.ficha.id != id);
    pedir(s, move |taller| async move {
        taller.quitar(id).await.err().map(Suceso::NoHaIdo)
    });
}

/// Abre el cuadro de una invitación recibida, con el enlace si ya se tiene. No se conecta con nadie.
pub fn abrir_invitacion(s: &mut State, enlace: &str) {
    s.abrir(Dialogo::Carpetas(Cuadro::Abrir {
        texto: TextEdit::new(enlace.trim()),
        fallo: None,
        haciendo: false,
    }));
}

/// Pide una imagen con el código de una invitación.
pub fn elegir_codigo(tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        confirm_label: Some(t!("Leer").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => leer_codigo(s, ruta),
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Lee el código de una imagen y pone su enlace en el cuadro. No se conecta con nadie.
pub fn leer_codigo(s: &mut State, ruta: PathBuf) {
    let Some(lanzador) = s.biblioteca.miniaturas.lanzador.clone() else {
        s.avisar(
            Tono::Mal(Sujeto::archivo(&ruta)),
            t!("Ahora no se puede leer una imagen: pega la invitación"),
        );
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        let fin = codigo::leer(lanzador, &ruta);
        buzon.enviar(crate::runtime::Evento::DeCarpetas(Suceso::Leida(fin)));
    });
}

/// Entra en la carpeta de la invitación del cuadro.
pub fn entrar(s: &mut State) {
    let Some(Cuadro::Abrir {
        texto,
        fallo,
        haciendo,
    }) = cuadro(s)
    else {
        return;
    };
    let con: invitacion::Invitacion = match texto.text.parse() {
        Ok(con) => con,
        Err(e) => {
            *fallo = Some(crate::formato::mayuscula(&e.to_string()));
            return;
        }
    };
    *fallo = None;
    if std::mem::replace(haciendo, true) {
        return;
    }
    pedir(s, move |taller| async move {
        Some(Suceso::Recibida(taller.recibir(con).await))
    });
}

/// Vuelve a mirar la carpeta de otra persona.
pub fn volver_a_mirar(s: &mut State, id: i64) {
    if let Some(taller) = &s.carpetas.taller {
        taller.asomarse(id);
    }
}

/// Baja lo marcado, o todo.
pub fn bajar(s: &mut State, id: i64) {
    let marcados: Vec<String> = s.carpetas.marcados.iter().cloned().collect();
    let elegidos = (!marcados.is_empty()).then_some(marcados);
    pedir_bajada(s, id, elegidos);
}

/// Sigue con lo que se había elegido.
pub fn seguir(s: &mut State, id: i64) {
    let elegidos = s
        .carpetas
        .de_otro(id)
        .and_then(|c| c.ficha.elegidos.clone());
    pedir_bajada(s, id, elegidos);
}

fn pedir_bajada(s: &mut State, id: i64, elegidos: Option<Vec<String>>) {
    if let Some(c) = s
        .carpetas
        .foto
        .recibidas
        .iter_mut()
        .find(|c| c.ficha.id == id)
    {
        c.llegada = Llegada::Bajando;
    }
    pedir(s, move |taller| async move {
        taller.bajar(id, elegidos).err().map(Suceso::NoHaIdo)
    });
}

/// Deja de bajar; lo que hay se queda.
pub fn parar_bajada(s: &mut State, id: i64) {
    if let Some(c) = s
        .carpetas
        .foto
        .recibidas
        .iter_mut()
        .find(|c| c.ficha.id == id)
    {
        c.llegada = Llegada::Parada;
    }
    pedir(s, move |taller| async move {
        taller.parar_bajada(id);
        None
    });
}

/// La quita de la lista. Lo bajado se queda.
pub fn olvidar(s: &mut State, id: i64) {
    s.carpetas.abierta = None;
    s.carpetas.foto.recibidas.retain(|c| c.ficha.id != id);
    pedir(s, move |taller| async move {
        taller.olvidar(id).await.err().map(Suceso::NoHaIdo)
    });
}

/// Marca o desmarca un archivo, o una carpeta de dentro (acaba en `/`).
pub fn marcar(s: &mut State, cual: &str) {
    if !s.carpetas.marcados.remove(cual) {
        s.carpetas.marcados.insert(cual.to_owned());
    }
}

/// Abre o cierra el detalle.
pub fn mirar(s: &mut State, cual: Option<Abierta>) {
    if s.carpetas.abierta != cual {
        s.carpetas.marcados.clear();
        s.carpetas.ver_apartados = false;
    }
    s.carpetas.abrir(cual);
}
