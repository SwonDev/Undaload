//! Acompaña a la persona por la página de su router hasta que los puertos están abiertos. Dice dónde está, se mueve y
//! rellena si le dan permiso, y antes de guardar pregunta. Encargada, lo hace todo sin preguntar y sin enseñarse. Aquí no hay ningún modelo: lo que se ve lo entiende
//! [`undaload_navega::router`], y de este proceso a la app solo sale que ya está hecho.

use std::collections::BTreeMap;

use rune::Tx;
use undaload_navega::dicho::{Aviso, Como, Credencial, Orden, Parado};
use undaload_navega::motor::{Dicho, Fallo, Pregunta};
use undaload_navega::pagina::Hecho;
use undaload_navega::router::{
    self, Camino, Dato, Encargo, Mando, Paso, Pone, Puerto, Relleno, Sobra, Vista,
};

use super::estado::{Nav, Pestana, Ventana};

/// Cada cuánto se mira la página.
const MIRAR: f64 = 0.6;
/// Lo que se deja señalado antes de pulsarlo sola: si no, no se ve por dónde va.
const ENSENAR: f64 = 0.9;
/// Lo que tarda un router en contestar a la clave: antes de eso, que la siga pidiendo no quiere decir nada.
const ENTRAR: f64 = 4.0;
/// Miradas seguidas sin que pase nada antes de decir que no se encuentra.
const PACIENCIA: u8 = 9;
/// Veces que cambia de puerto ella sola en una página. Son al azar: si al tercero también hay otro, algo se lee mal.
const CAMBIOS: u8 = 3;
/// Lo mismo que [`PACIENCIA`], sin enseñarse: macOS le da menos sitio, y no hay nadie esperando delante.
const SIN_PRISA: u8 = 30;
/// Veces que se vuelve a entrar si el router se olvida de quién es. La clave ya se sabe que vale.
const CADUCA: u8 = 2;
/// Veces que se pulsa quitar, contándolas todas: hay routers que parten cada regla en dos.
const QUITAR: u8 = 8;

/// Por dónde va.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    /// Aún no hay página.
    Abriendo,
    /// La persona tiene que poner la clave.
    Entrar,
    /// Por ahí se llega; lo pulsa la persona, o la guía si va sola.
    Ir(Mando),
    /// La redirección entera está apagada.
    Encender,
    /// Hay que decir cuál es este Mac. Lleva el nombre de la lista.
    Elegir(String),
    /// Se ve el formulario y nadie ha dicho que se rellene.
    Regla(Box<Relleno>),
    /// Rellena, sin guardar.
    Rellena(Box<Relleno>),
    /// Desde que se rellenó hay algo distinto: no se guarda sin enseñarla otra vez.
    Cambiada(Box<Relleno>),
    Guardando,
    /// Quitando una que puso la app y ya sobra.
    Quitando(Puerto),
    /// Se guardó y no aparece en la lista.
    SinGuardar,
    /// Lo tiene otro aparato.
    Ocupado(Puerto),
    /// Undaload se está pasando a otro.
    Cambiando(Puerto),
    /// Falta un último botón.
    Aplicar(Mando),
    Comprobando,
    /// Cómo ha quedado, visto desde fuera.
    Fin {
        bien: bool,
        dice: String,
    },
    /// Aquí no se reconoce nada: sigue la persona con los datos delante.
    Perdida,
    /// Ha dicho que no a lo que se le preguntaba: no se toca ni se mira nada hasta que lo pida.
    SiguesTu,
    /// El router no ha dado la página. Se puede volver a cargar.
    NoContesta(&'static str),
    /// No se puede abrir, y por qué.
    NoAbre(String),
}

/// Lo que ha pasado con la clave que da la app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intento {
    Ninguno,
    /// Puesta, y el router aún no ha contestado.
    Puesta,
    /// Ha abierto.
    Vale,
    /// Abre con ella, y se olvida cada vez.
    Caduca,
    /// La ha vuelto a pedir.
    NoVale,
}

/// La guía de una ventana.
#[derive(Clone, Debug)]
pub struct Guia {
    pub encargo: Encargo,
    pub fase: Fase,
    /// La persona ha dicho que se mueva y rellene ella.
    pub sola: bool,
    pub(super) camino: Camino,
    como: Como,
    /// Cómo va la clave que ha dado la app. Se prueba una vez: con varias, muchos routers se cierran un rato.
    intento: Intento,
    /// Ya se le ha pedido.
    pedida: bool,
    /// La página pregunta algo, y no es de lo que se contesta solo.
    preguntan: bool,
    /// Lo último que se le ha dicho a la app de por qué no sigue.
    parado: Option<Parado>,
    /// Lo que ya se ha pulsado para dejarlo puesto.
    aplicados: Vec<String>,
    /// Se ha guardado alguna.
    guardadas: bool,
    /// La que se acaba de guardar, hasta que sale en la lista.
    pendiente: Option<Puerto>,
    /// La que se ha mandado quitar, hasta que deja de salir en ella, y cuántas filas suyas había.
    por_quitar: Option<(Sobra, usize)>,
    /// Cuántas veces se ha mandado quitar alguna.
    quitadas: u8,
    /// Ya se ha encendido la redirección.
    encendida: bool,
    /// La lista en la que se le ha pedido que elija este Mac, como estaba la última vez que se miró.
    eligiendo: Option<Mando>,
    /// Las veces que ha vuelto a pedir la clave después de abrir con ella.
    caducadas: u8,
    /// Se espera a que conteste la página.
    ocupada: bool,
    toca: f64,
    igual: u8,
    /// Cuántas veces se ha cambiado de puerto porque lo tenía otro aparato.
    cambios: u8,
}

impl Guia {
    pub(super) fn nueva(encargo: Encargo, como: Como) -> Self {
        Self {
            encargo,
            fase: if como.a_solas {
                Fase::SiguesTu
            } else {
                Fase::Abriendo
            },
            sola: como.encargado,
            camino: Camino::default(),
            como,
            intento: Intento::Ninguno,
            pedida: false,
            preguntan: false,
            parado: None,
            aplicados: Vec::new(),
            guardadas: false,
            pendiente: None,
            por_quitar: None,
            quitadas: 0,
            encendida: false,
            eligiendo: None,
            caducadas: 0,
            ocupada: false,
            toca: 0.0,
            igual: 0,
            cambios: 0,
        }
    }

    /// Lo hace todo ella, sin nadie que conteste.
    fn encargada(&self) -> bool {
        self.como.encargado && self.sola
    }

    /// Sigue por su cuenta, y cerrar su ventana es solo dejar de mirarla.
    pub fn trabaja(&self) -> bool {
        self.encargada() && self.no_puede().is_none() && !matches!(self.fase, Fase::Fin { .. })
    }

    /// Solo se ha abierto: no se acompaña.
    pub fn a_solas(&self) -> bool {
        self.como.a_solas && matches!(self.fase, Fase::SiguesTu)
    }

    /// En una fase dada, para las escenas.
    pub(super) fn en(mut self, fase: Fase, sola: bool) -> Self {
        (self.fase, self.sola) = (fase, sola);
        self
    }

    /// «4662 TCP, 4672 UDP y 51413 TCP y UDP».
    pub fn puertos(&self) -> String {
        let todos: Vec<String> = self.encargo.puertos.iter().map(Puerto::dicho).collect();
        todos.join(", ")
    }

    /// Lo que hay que poner, para pegarlo.
    pub fn datos(&self) -> String {
        tf!(
            "Redirigir a {}, con el mismo puerto fuera y dentro: {}",
            self.encargo.mac,
            self.puertos()
        )
    }

    /// Quien elige el aparato es la persona: se apunta cuál, para decírselo y que al guardar siga siendo ese.
    fn lo_que_elige(&mut self, v: &Vista) {
        if let Fase::Rellena(r) = &mut self.fase
            && let Some(suya) = &mut r.elige
            && let Some(ahora) = v.mandos.iter().find(|m| m.asa.n == suya.asa.n)
        {
            suya.elegida = ahora.elegida;
            suya.opciones.clone_from(&ahora.opciones);
        }
    }

    /// La va a poner la app.
    pub fn entra_sola(&self) -> bool {
        self.como.con_clave && !matches!(self.intento, Intento::NoVale | Intento::Caduca)
    }

    /// La clave que se guardó ya no abre.
    pub fn no_vale(&self) -> bool {
        self.intento == Intento::NoVale && self.fase == Fase::Entrar
    }

    /// Por qué no puede seguir sin la persona, si no puede.
    fn no_puede(&self) -> Option<Parado> {
        if self.preguntan {
            return Some(Parado::Pregunta);
        }
        Some(match &self.fase {
            // Mientras la app la busca o el router contesta, no es que falte.
            Fase::Entrar if self.entra_sola() => return None,
            Fase::Entrar if self.intento == Intento::Caduca => Parado::Caduca,
            Fase::Entrar => Parado::Clave,
            Fase::Encender | Fase::Elegir(_) => Parado::Elegir,
            Fase::Rellena(r) if r.elige.is_some() || r.guardar.is_none() => Parado::Elegir,
            Fase::Ocupado(p) => Parado::Ocupado(*p),
            Fase::SinGuardar | Fase::Cambiada(_) => Parado::SinGuardar,
            Fase::Perdida => Parado::Perdida,
            Fase::NoContesta(_) | Fase::NoAbre(_) => Parado::NoAbre,
            _ if !self.sola => Parado::SigueElla,
            _ => return None,
        })
    }

    /// Ya no hay nada que mirar.
    fn quieta(&self) -> bool {
        matches!(
            self.fase,
            Fase::Cambiando(_)
                | Fase::Comprobando
                | Fase::SiguesTu
                | Fase::Fin { .. }
                | Fase::NoAbre(_)
        )
    }
}

impl Nav {
    /// Una ventana para el router. Va aparte, como una privada: ni historial, ni marcadores, ni el asistente.
    pub(super) fn abrir_router(&mut self, encargo: Encargo, como: Como) {
        let callado = self.callado;
        let encargo = Encargo {
            conocido: self.conocido(&encargo),
            ..encargo
        };
        let guia = Guia::nueva(encargo, como);
        let ya = self.ventanas.iter().position(|v| v.guia.is_some());
        // Recién abierto solo está la página de inicio: se usa esa y no se ponen dos.
        let vacia = matches!(&self.ventanas[..], [v] if v.pestanas.iter().all(Pestana::en_blanco));
        let i = match ya {
            Some(i) => i,
            None => {
                if !vacia {
                    self.otra_ventana(true, None);
                }
                self.ventanas.len() - 1
            }
        };
        self.privadas += 1;
        let (sesion, id) = (self.privadas, self.numero());
        let v = &mut self.ventanas[i];
        v.privada = Some(sesion);
        v.guia = Some(guia);
        v.panel = None;
        v.sin_foco();
        // Al soltar la de antes se van sus galletas y la clave.
        v.pestanas = vec![Pestana::nueva(id)];
        v.elegida = 0;
        let clave = v.clave.clone();
        if !callado {
            self.delante(&clave);
        }
        self.decir(&Aviso::PideRouter);
    }

    #[cfg(test)]
    pub(super) fn encargar_la_guia(&mut self) {
        if let Some(g) = self.guia() {
            (g.como.encargado, g.sola) = (true, true);
        }
    }

    /// Se cierra la ventana en la que se miraba. Dice si aún tiene qué hacer, y entonces sigue sin ella.
    pub(super) fn sigue_sin_que_la_miren(&mut self) -> bool {
        let sigue = self.callado && self.guia().is_some_and(|g| g.trabaja());
        if sigue {
            self.decir(&Aviso::RouterSinMirar);
        }
        sigue
    }

    pub(super) fn del_router(&mut self, que: Orden) {
        let nueva = self.numero();
        let Some(v) = self.ventanas.iter_mut().find(|v| v.guia.is_some()) else {
            return;
        };
        let Some(g) = &mut v.guia else { return };
        match que {
            Orden::RouterListo(Err(motivo)) => {
                g.fase = Fase::NoAbre(motivo);
                // Si ya estaba abierta, se va con sus galletas: lo que se escriba en ella no iría al router de antes.
                v.pestanas = vec![Pestana::nueva(nueva)];
                v.elegida = 0;
            }
            Orden::RouterListo(Ok(())) => {
                let ip = g.encargo.ip.to_string();
                let mut suyos = g.encargo.nombres.clone();
                suyos.push(ip.clone());
                let hecho = self.luego(move |n: &mut Self, bien: bool| n.ir_al_router(&ip, bien));
                let hecho = std::cell::Cell::new(Some(hecho));
                if let Some(motor) = &self.motor {
                    motor.preparar_router(suyos, move |bien| {
                        if let Some(hecho) = hecho.take() {
                            hecho(bien);
                        }
                    });
                }
            }
            Orden::RouterFin { bien, dice } => g.fase = Fase::Fin { bien, dice },
            Orden::RouterPuertos(Ok(puertos)) => {
                g.encargo.puertos = puertos;
                self.router_seguir();
            }
            Orden::RouterPuertos(Err(motivo)) => {
                g.fase = Fase::Fin {
                    bien: false,
                    dice: motivo,
                };
            }
            Orden::ClaveRouter(con) => self.entrar_en_router(con),
            _ => {}
        }
    }

    fn ir_al_router(&mut self, ip: &str, bien: bool) {
        let Some(v) = self.ventanas.iter_mut().find(|v| v.guia.is_some()) else {
            return;
        };
        if !bien {
            if let Some(g) = &mut v.guia {
                g.fase =
                    Fase::NoAbre(t!("macOS no ha aceptado las reglas de esta ventana").to_owned());
            }
            return;
        }
        if let Some(p) = v.pestanas.first_mut() {
            p.quiso = format!("http://{ip}/");
            p.por_ir = Some(p.quiso.clone());
        }
        self.abrir_lo_pendiente();
    }

    fn con_guia(&mut self) -> Option<(&mut Ventana, u64)> {
        let v = self.ventanas.iter_mut().find(|v| v.guia.is_some())?;
        let id = v.actual()?.id;
        Some((v, id))
    }

    fn guia(&mut self) -> Option<&mut Guia> {
        self.ventanas.iter_mut().find_map(|v| v.guia.as_mut())
    }

    /// La app ha contestado a [`Aviso::PideClaveRouter`]. El router la pide en su página o en un cuadro.
    fn entrar_en_router(&mut self, con: Option<Credencial>) {
        let Some((v, id)) = self.con_guia() else {
            return;
        };
        let en_un_cuadro = v
            .actual()
            .is_some_and(|p| matches!(p.pregunta, Some(Pregunta::Entrar { otra_vez: false })));
        let Some(g) = &mut v.guia else { return };
        let (Some(con), Intento::Ninguno) = (con, g.intento) else {
            g.como.con_clave = false;
            return;
        };
        g.intento = Intento::Puesta;
        g.toca = f64::MAX;
        if en_un_cuadro {
            if let Some(p) = v.actual_mut() {
                p.pregunta = None;
                if let Some(pagina) = &p.pagina {
                    pagina.contestar(&Dicho::Entrar(con.usuario, con.clave));
                }
            }
            return self.espera_al_router();
        }
        let fin = self.luego(move |n: &mut Self, _: Hecho| n.espera_al_router());
        self.con_pagina(id, |p| p.entrar_en_router(&con, fin));
    }

    /// Le da un rato para contestar a la clave antes de volver a mirar.
    fn espera_al_router(&mut self) {
        if let Some(g) = self.guia() {
            // Se cuenta desde la vuelta siguiente, que es quien sabe la hora.
            g.toca = f64::NEG_INFINITY;
        }
        self.despertar();
    }

    /// Yendo encargada, le dice a la app por qué no sigue; una vez por motivo.
    fn contar_si_se_para(&mut self) {
        let Some(g) = self.guia().filter(|g| g.como.encargado) else {
            return;
        };
        let ahora = g.no_puede();
        if ahora == g.parado {
            return;
        }
        g.parado.clone_from(&ahora);
        if let Some(motivo) = ahora {
            self.decir(&Aviso::RouterParado(motivo));
        }
    }

    /// Una vuelta: mira la página si toca.
    pub(super) fn latir_router(&mut self, ahora: f64, tx: &mut Tx) {
        self.contar_si_se_para();
        let Some((v, id)) = self.con_guia() else {
            return;
        };
        let quitando = v.guia.as_ref().is_some_and(|g| g.camino.quitando);
        let Some(p) = v.actual() else { return };
        let (cargando, pregunta, fallo) =
            (p.estado.progreso.is_some(), p.pregunta.is_some(), p.fallo);
        let hay = p.pagina.is_some();
        // Sin nadie delante, lo que solo es seguir o guardar se contesta; un aviso se quita, que no hace nada.
        let si_sola = match &p.pregunta {
            Some(Pregunta::Aviso(_)) => Some(true),
            Some(Pregunta::Confirma(dice)) => Some(
                router::se_dice_que_si(dice) || quitando && router::se_dice_que_si_a_quitar(dice),
            ),
            None | Some(Pregunta::Entrar { .. }) => None,
            Some(_) => Some(false),
        };
        let en_un_cuadro = matches!(p.pregunta, Some(Pregunta::Entrar { .. }));
        let la_repite = matches!(p.pregunta, Some(Pregunta::Entrar { otra_vez: true }));
        let Some(g) = &mut v.guia else { return };
        if g.como.encargado && g.sola && !g.quieta() && si_sola == Some(true) {
            let clave = v.clave.clone();
            return self.contestar(Some(&clave), true);
        }
        g.preguntan = si_sola == Some(false);
        if la_repite && matches!(g.intento, Intento::Puesta | Intento::Vale) {
            g.intento = Intento::NoVale;
        }
        if g.quieta() || !hay {
            return;
        }
        if g.toca == f64::NEG_INFINITY {
            g.toca = ahora + ENTRAR;
        }
        if en_un_cuadro && g.fase != Fase::Entrar && ahora >= g.toca {
            g.fase = Fase::Entrar;
        }
        // Una vez, y solo si la pide de verdad.
        if g.fase == Fase::Entrar && g.como.con_clave && !g.pedida {
            g.pedida = true;
            return self.decir(&Aviso::PideClaveRouter);
        }
        if let Some(fallo) = fallo {
            g.fase = Fase::NoContesta(match fallo {
                Fallo::Certificado => {
                    t!(
                        "Tu router usa un certificado hecho por él, y Undaload no puede saber si es de verdad el tuyo. \
                     Entra con tu navegador de siempre: los datos están en Undaload"
                    )
                }
                _ => {
                    t!(
                        "Tu router no contesta. Si se está reiniciando, espera un minuto y vuelve a probar"
                    )
                }
            });
            return;
        }
        if matches!(g.fase, Fase::NoContesta(_)) {
            g.fase = Fase::Abriendo;
        }
        tx.wake_at(ahora + MIRAR);
        if g.ocupada || cargando || pregunta || ahora < g.toca {
            return;
        }
        g.ocupada = true;
        g.toca = ahora + MIRAR;
        let (encargo, sola) = (g.encargo.clone(), g.sola);
        let visto = self.luego(move |n: &mut Self, v: Option<Vista>| {
            if let Some(g) = n.guia() {
                g.ocupada = false;
            }
            if let Some(v) = v {
                n.router_visto(id, &v, ahora);
            }
        });
        self.con_pagina(id, |p| {
            p.atender_en_router(sola);
            p.mirar_router(&encargo, visto);
        });
    }

    /// Qué se hace con lo que hay en la página.
    fn router_visto(&mut self, id: u64, v: &Vista, ahora: f64) {
        let Some(g) = self.guia() else { return };
        if g.quieta() {
            return;
        }
        // Rellena o recién guardada, manda la lista del router: hasta que salga en ella no se sigue.
        let espera = match &g.fase {
            Fase::Rellena(r) | Fase::Cambiada(r) => Some(r.puerto),
            _ => None,
        };
        let mut la_guardo = None;
        if let Some(puerto) = espera {
            let falta = router::falta(&v.reglas, puerto) == Some(puerto);
            if falta && !v.clave {
                g.lo_que_elige(v);
                // Con el sí de la persona ya dado, lo que se acaba de enseñar se guarda.
                let puesta = matches!(&g.fase, Fase::Rellena(r) if r.elige.is_none());
                if puesta && g.como.encargado && g.sola {
                    self.router_guardar();
                }
                return;
            }
            g.guardadas = true;
            // La ha guardado la persona en la página.
            la_guardo = (!falta).then_some(puerto);
        }
        g.camino.recordar(v);
        let paso = router::que_toca(v, &g.encargo, &g.camino);
        if g.intento == Intento::Puesta && !matches!(paso, Paso::Entrar | Paso::Nada) {
            g.intento = Intento::Vale;
        }
        let paciencia = if self.callado { SIN_PRISA } else { PACIENCIA };
        let Some(g) = self.guia() else { return };
        let mut ya_no_esta = None;
        if let Some((sobra, habia)) = g.por_quitar {
            // Solo la lista dice si se ha ido: mientras no esté delante, no se sabe.
            let quedan = las_suyas(v, sobra);
            let sigue = quedan >= habia;
            let fuera = matches!(
                paso,
                Paso::Nada | Paso::Ir(_) | Paso::Entrar | Paso::Confirmar(_)
            );
            if sigue || fuera {
                g.igual = g.igual.saturating_add(1);
                if g.igual <= paciencia && !matches!(paso, Paso::Confirmar(_) | Paso::Entrar) {
                    return;
                }
            } else {
                ya_no_esta = (quedan == 0).then_some(sobra);
            }
            if !matches!(paso, Paso::Confirmar(_)) {
                (g.por_quitar, g.camino.quitando, g.igual) = (None, false, 0);
            }
        }
        if matches!(g.fase, Fase::Guardando | Fase::SinGuardar) {
            // Puesta, el router enseña la lista con ella; lo demás es que aún está en ello o que se ha quejado.
            let sigue = match &paso {
                Paso::Puestos(_) | Paso::Entrar => true,
                _ => g
                    .pendiente
                    .is_none_or(|p| router::falta(&v.reglas, p) != Some(p)),
            };
            if !sigue {
                g.igual = g.igual.saturating_add(1);
                if g.igual > paciencia {
                    g.fase = Fase::SinGuardar;
                }
                return;
            }
            g.pendiente = None;
            g.igual = 0;
        }
        if let Some(sobra) = ya_no_esta {
            self.decir(&Aviso::RouterQuita(sobra));
        }
        if let Some(puerto) = la_guardo {
            self.decir(&Aviso::RouterGuarda(puerto));
        }
        self.dar_paso(id, v, paso, ahora);
    }

    fn dar_paso(&mut self, id: u64, v: &Vista, paso: Paso, ahora: f64) {
        let paciencia = if self.callado { SIN_PRISA } else { PACIENCIA };
        let Some(g) = self.guia() else { return };
        let sola = g.sola;
        match paso {
            Paso::Entrar => {
                match g.intento {
                    // Se mira pasado el rato que se le da: si aún la pide, no era esa.
                    Intento::Puesta => g.intento = Intento::NoVale,
                    // Con esa ya había entrado: se ha acabado la sesión. Se vuelve a pedir y se empieza el camino otra vez.
                    Intento::Vale if g.caducadas < CADUCA => {
                        g.caducadas += 1;
                        (g.intento, g.pedida) = (Intento::Ninguno, false);
                        g.camino.vistos.clear();
                        g.camino.por = None;
                    }
                    Intento::Vale => g.intento = Intento::Caduca,
                    Intento::Ninguno | Intento::NoVale | Intento::Caduca => {}
                }
                g.fase = Fase::Entrar;
                self.senalar_en_router(id, None);
            }
            Paso::Ir(m) | Paso::Nueva(m) => {
                let ya = g.fase == Fase::Ir(m.clone());
                g.igual = if ya { g.igual.saturating_add(1) } else { 0 };
                if sola && g.igual > paciencia {
                    g.sola = false;
                }
                let pulsa = sola && ya && g.igual == 1;
                g.fase = Fase::Ir(m.clone());
                if pulsa {
                    self.pulsar_en_router(id, m, false, None);
                } else {
                    g.toca = ahora + ENSENAR;
                    self.senalar_en_router(id, Some(&m));
                }
            }
            // Encargada, se le ha pedido que abra los puertos, y sin esto no sirven. Una vez: si no se queda, lo ve la persona.
            Paso::Encender(m) if g.encargada() && !g.encendida => {
                (g.encendida, g.guardadas) = (true, true);
                g.fase = Fase::Guardando;
                self.encender_en_router(id, m);
            }
            Paso::Quitar(m, sobra) if g.encargada() && g.quitadas < QUITAR => {
                g.quitadas += 1;
                let filas = las_suyas(v, sobra);
                (g.por_quitar, g.camino.quitando, g.guardadas) = (Some((sobra, filas)), true, true);
                (g.igual, g.fase) = (0, Fase::Quitando(sobra.puerto));
                self.senalar_en_router(id, Some(&m));
                self.quitar_en_router(id, &m, sobra);
            }
            Paso::Quitar(..) => g.fase = Fase::SinGuardar,
            Paso::Confirmar(m) => {
                g.camino.quitando = false;
                g.igual = 0;
                let fin = self.luego(|_: &mut Self, _: Hecho| {});
                self.con_pagina(id, |p| p.confirmar_en_router(&m, fin));
            }
            Paso::Encender(m) => {
                g.fase = Fase::Encender;
                self.senalar_en_router(id, Some(&m));
            }
            Paso::EsteMac(d) => {
                g.camino.elegido = true;
                let fin = self.luego(|_: &mut Self, _: Hecho| {});
                self.con_pagina(id, |p| p.rellenar_en_router(&[d], fin));
            }
            Paso::Elegir(m) => {
                g.eligiendo = Some(m.clone());
                g.fase = Fase::Elegir(como_se_llama(&m));
                self.senalar_en_router(id, Some(&m));
            }
            Paso::Rellenar(r) if sola => self.rellenar_en_router(id, *r),
            Paso::Rellenar(r) => {
                let primero = r.datos.first().map(|d| d.mando.clone());
                g.fase = Fase::Regla(r);
                self.senalar_en_router(id, primero.as_ref());
            }
            Paso::Ocupado(p) => {
                let sola = g.como.encargado && g.sola && g.cambios < CAMBIOS;
                g.fase = Fase::Ocupado(p);
                self.senalar_en_router(id, None);
                if sola {
                    self.router_otro_puerto();
                }
            }
            Paso::Puestos(Some(m)) if g.guardadas && !g.aplicados.contains(&router::senas(&m)) => {
                let sola = g.como.encargado && g.sola;
                g.fase = Fase::Aplicar(m.clone());
                self.senalar_en_router(id, Some(&m));
                if sola {
                    self.router_guardar();
                }
            }
            Paso::Puestos(_) => self.comprobar_router(),
            Paso::Nada => {
                g.igual = g.igual.saturating_add(1);
                if g.igual > paciencia {
                    g.fase = Fase::Perdida;
                    self.senalar_en_router(id, None);
                }
            }
        }
    }

    fn senalar_en_router(&mut self, id: u64, cual: Option<&Mando>) {
        let Some(m) = cual else {
            if let Some(p) = self.con_id(id) {
                p.senalado = None;
            }
            return;
        };
        let asa = m.asa;
        let fin = self.luego(move |n: &mut Self, donde: Option<[f64; 4]>| {
            if let Some(p) = n.con_id(id) {
                p.senalado = donde;
            }
        });
        self.con_pagina(id, |p| p.senalar_en_router(asa, fin));
    }

    /// Con `si`, la regla a la que la persona ha dicho que sí.
    fn pulsar_en_router(&mut self, id: u64, m: Mando, la_persona: bool, si: Option<Relleno>) {
        let suyo = m.clone();
        let datos = si.as_ref().map(Relleno::aprobado).unwrap_or_default();
        let fin = self.luego(move |n: &mut Self, h: Hecho| {
            // No se ha pulsado: se vuelve a enseñar.
            if let (Some(g), Some(r)) = (n.guia().filter(|_| h != Hecho::Hecho), si) {
                g.pendiente = None;
                g.fase = Fase::Cambiada(Box::new(r));
            }
            if let Some(g) = n.guia().filter(|_| h == Hecho::Hecho && !la_persona) {
                let senas = router::senas(&suyo);
                // «Añadir» no lleva a ningún sitio, y hará falta otra vez.
                if router::lleva(&suyo) {
                    g.camino.vistos.insert(senas.clone());
                    g.camino.por = Some(senas);
                }
            }
            if let Some(p) = n.con_id(id) {
                p.senalado = None;
            }
        });
        self.con_pagina(id, |p| p.pulsar_en_router(&m, la_persona, &datos, fin));
    }

    fn rellenar_en_router(&mut self, id: u64, r: Relleno) {
        let datos = r.datos.clone();
        let fin = self.luego(move |n: &mut Self, h: Hecho| {
            let senala = r.elige.clone().or_else(|| r.guardar.clone());
            let Some(g) = n.guia() else { return };
            if h == Hecho::Hecho {
                g.fase = Fase::Rellena(Box::new(r));
                n.senalar_en_router(id, senala.as_ref());
            } else {
                g.igual = g.igual.saturating_add(1);
                if g.igual > 2 {
                    (g.fase, g.sola) = (Fase::Perdida, false);
                }
            }
        });
        self.con_pagina(id, |p| p.rellenar_en_router(&datos, fin));
    }

    /// Marca la casilla que enciende la redirección. Lo que se ve después dice si ha hecho falta algo más.
    fn encender_en_router(&mut self, id: u64, m: Mando) {
        let datos = [Dato {
            mando: m,
            pone: Pone::Marcar(true),
        }];
        let fin = self.luego(|_: &mut Self, _: Hecho| {});
        self.con_pagina(id, |p| p.rellenar_en_router(&datos, fin));
    }

    fn quitar_en_router(&mut self, id: u64, m: &Mando, cual: Sobra) {
        let fin = self.luego(move |n: &mut Self, h: Hecho| {
            // No se ha pulsado: se vuelve a mirar qué hay.
            if let Some(g) = n.guia().filter(|_| h != Hecho::Hecho) {
                (g.por_quitar, g.camino.quitando) = (None, false);
            }
            if let Some(p) = n.con_id(id) {
                p.senalado = None;
            }
        });
        self.con_pagina(id, |p| p.quitar_en_router(m, &cual, fin));
    }

    fn comprobar_router(&mut self) {
        let Some((v, _)) = self.con_guia() else {
            return;
        };
        if let Some(p) = v.actual_mut() {
            p.senalado = None;
        }
        if let Some(g) = &mut v.guia {
            g.fase = Fase::Comprobando;
        }
        self.decir(&Aviso::RouterPuesto);
    }

    // ------------------------------------------------------------------------------- lo que dice la persona

    /// Que se mueva y rellene ella, o que deje de hacerlo.
    pub fn router_sola(&mut self, si: bool) {
        let Some((v, id)) = self.con_guia() else {
            return;
        };
        let Some(g) = &mut v.guia else { return };
        g.sola = si;
        (g.igual, g.toca) = (0, 0.0);
        if si {
            g.camino.vistos.clear();
        }
        self.con_pagina(id, |p| p.atender_en_router(si));
        self.despertar();
    }

    /// Rellenar solo la regla que se ve.
    pub fn router_rellenar(&mut self) {
        let Some((v, id)) = self.con_guia() else {
            return;
        };
        let fase = v.guia.as_ref().map(|g| g.fase.clone());
        if let Some(Fase::Regla(r) | Fase::Cambiada(r)) = fase {
            self.rellenar_en_router(id, *r);
        }
    }

    /// Sí a guardar la regla que se ve, o a dejarlas puestas.
    pub fn router_guardar(&mut self) {
        let Some((v, id)) = self.con_guia() else {
            return;
        };
        let Some(g) = &mut v.guia else { return };
        let (m, si) = match &g.fase {
            Fase::Rellena(r) => {
                g.pendiente = Some(r.puerto);
                (r.guardar.clone(), Some(Relleno::clone(r)))
            }
            Fase::Aplicar(m) => {
                g.aplicados.push(router::senas(m));
                (Some(m.clone()), None)
            }
            _ => return,
        };
        let Some(m) = m else { return };
        g.guardadas = true;
        g.igual = 0;
        g.fase = Fase::Guardando;
        // Antes de pulsar: si la ventana se cierra ahora mismo, la app ya lo sabe.
        if let Some(r) = &si {
            if let Some(m) = &r.elige {
                self.recordar_este_mac(m);
            }
            self.decir(&Aviso::RouterGuarda(r.puerto));
        }
        self.pulsar_en_router(id, m, true, si);
    }

    /// No a lo que se le pregunta: sigue ella con la página.
    pub fn router_no(&mut self) {
        self.router_sola(false);
        let Some((v, _)) = self.con_guia() else {
            return;
        };
        if let Some(p) = v.actual_mut() {
            p.senalado = None;
        }
        if let Some(g) = &mut v.guia {
            g.fase = Fase::SiguesTu;
        }
    }

    /// Lo que se recuerda de cada router: su dirección y su red, y cómo se llama este Mac en su lista. Es texto de esa página:
    /// se queda aquí, y a la app no se le cuenta.
    fn apuntes_del_router(&self) -> Option<(std::path::PathBuf, BTreeMap<String, String>)> {
        let ruta = self.del_router.as_ref()?.join("este-mac.json");
        let hay = std::fs::read(&ruta).ok();
        let suyos = hay.and_then(|b| serde_json::from_slice(&b).ok());
        Some((ruta, suyos.unwrap_or_default()))
    }

    fn conocido(&self, e: &Encargo) -> Option<String> {
        // Sin saber en qué red se está, ese nombre puede ser el de otro router.
        if e.red.is_empty() {
            return None;
        }
        self.apuntes_del_router()?.1.remove(&cual_es(e))
    }

    /// La persona ha dicho cuál es.
    fn recordar_este_mac(&mut self, m: &Mando) {
        const ROUTERS: usize = 32;
        let Some(nombre) = m.opciones.get(m.elegida).filter(|_| m.elegida > 0).cloned() else {
            return;
        };
        let Some(clave) = self.guia().filter(|g| !g.encargo.red.is_empty()).map(|g| {
            g.encargo.conocido = Some(nombre.clone());
            cual_es(&g.encargo)
        }) else {
            return;
        };
        let Some((ruta, mut suyos)) = self.apuntes_del_router() else {
            return;
        };
        if suyos.len() >= ROUTERS && !suyos.contains_key(&clave) {
            suyos.pop_first();
        }
        suyos.insert(clave, nombre);
        let escrito = ruta
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&ruta, serde_json::to_vec(&suyos).unwrap_or_default()));
        if let Err(e) = escrito {
            undaload_sistema::diario::anotar("router", undaload_engines::fallos::causa(&e));
        }
    }

    /// La persona ya ha hecho en la página lo que se le pedía, o quiere que se vuelva a mirar.
    pub fn router_seguir(&mut self) {
        let Some(g) = self.guia() else { return };
        if matches!(g.fase, Fase::Elegir(_)) {
            g.camino.elegido = true;
            if let Some(m) = g.eligiendo.take() {
                self.recordar_este_mac(&m);
            }
        }
        let Some(g) = self.guia() else { return };
        g.camino.vistos.clear();
        // Puede haber quitado alguna.
        g.camino.reglas.clear();
        g.pendiente = None;
        (g.igual, g.toca) = (0, 0.0);
        g.fase = Fase::Abriendo;
        self.despertar();
    }

    /// Lo tiene otro aparato, que puede ser otro Mac con Undaload: este usa otro.
    pub fn router_otro_puerto(&mut self) {
        let Some(g) = self.guia() else { return };
        let Fase::Ocupado(p) = g.fase else { return };
        g.fase = Fase::Cambiando(p);
        g.cambios = g.cambios.saturating_add(1);
        self.decir(&Aviso::RouterOcupado(p));
    }

    /// Las ha puesto la persona: que se mire desde fuera.
    pub fn router_comprobar(&mut self) {
        self.comprobar_router();
    }

    /// La persona ha tocado la página mientras se movía sola: sigue ella.
    pub(super) fn router_tocado(&mut self) {
        let Some(g) = self.guia() else { return };
        // Si se le ha pedido que toque algo, eso no es quitarle el mando.
        let pedido = match &g.fase {
            Fase::Entrar | Fase::Encender | Fase::Elegir(_) => true,
            Fase::Rellena(r) => r.elige.is_some(),
            _ => false,
        };
        g.sola &= pedido;
    }

    /// Otra vez, si no contestaba.
    pub fn router_recargar(&mut self) {
        let Some((v, _)) = self.con_guia() else {
            return;
        };
        let clave = v.clave.clone();
        self.recargar(Some(&clave));
    }
}

/// Ese router, en esa red.
fn cual_es(e: &Encargo) -> String {
    format!("{} {}", e.ip, e.red)
}

/// Cuántas filas de la lista son de esa.
fn las_suyas(v: &Vista, sobra: Sobra) -> usize {
    let suya = |r: &&router::YaPuesta| r.sobra && r.puerto == sobra.puerto.puerto;
    v.reglas.iter().filter(suya).count()
}

/// Cómo llama la página a un campo.
pub(super) fn como_se_llama(m: &Mando) -> String {
    let dicho = if m.nombre.is_empty() {
        &m.rotulo
    } else {
        &m.nombre
    };
    dicho.trim_end_matches(':').trim().to_owned()
}
