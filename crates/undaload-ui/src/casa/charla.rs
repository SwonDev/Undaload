//! La conversación con el asistente, desde un móvil de casa.
//!
//! Es la misma que en el Mac y no se copia: aquí se pasa a piezas que la página sabe pintar, y cada botón lleva una
//! clave que solo vale mientras diga lo que decía. Lo que escribe el móvil entra por donde entra lo escrito en el Mac.
//!
//! El móvil se deja encima de la mesa y lo coge cualquiera. Por eso borrar, instalar, abrir programas, leer archivos y
//! manejar otras apps se aceptan delante del Mac, y no se manda nada que nombre algo escondido o para adultos.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use rune::Tx;
use serde_json::{Value, json};
use undaload_brain::acciones::{Accion, EnDescarga};
use undaload_brain::agente::Respuesta;
use undaload_brain::agente::permiso::{Alcance, Porque};
use undaload_brain::memoria::Falta;
use undaload_sources::Category;
use undaload_sources::entera::Cuerpo;

use super::movil::{self, sin_cuadro};
use crate::agente::{self, DePaso, Trabajo};
use crate::biblioteca::Ficha;
use crate::encargo::{self, Encargo, Marcha, Que};
use crate::enlace::Enlace;
use crate::entera::{self, ObraEntera, Tenida};
use crate::formato::{self, llano};
use crate::hueco;
use crate::runtime;
use crate::state::{EstadoPropuesta, Mensaje, Resultado, Rol, State, Tono};
use crate::vista::{agente as de_tarea, asistente, consejo, encargo as de_plan};

/// Lo último que se manda de la conversación. Lo de antes se lee en el Mac.
const MENSAJES: usize = 40;
/// Lo más que se puede escribir de una vez.
const LETRAS: usize = 2_000;
/// Filas que se enseñan de una búsqueda.
const FILAS: usize = 8;
/// Por debajo de estas letras un nombre está en cualquier frase.
const NOMBRE: usize = 4;

textos! { const EN_PRIVADO: &str = t!("El Mac está en privado: lo que se habla ahora se queda allí. Quítalo en el Mac para seguir desde aquí."); }
textos! { const HA_CAMBIADO: &str = t!("Eso ha cambiado mientras lo mirabas. Míralo otra vez."); }
textos! { const EN_EL_MAC: &str = t!("Se contesta en el Mac"); }
textos! { const OCUPADO: &str = t!("Estoy con lo de antes. Espera a que acabe o dime «para»."); }
textos! { const VER_EN_EL_MAC: &str = t!("Esto solo se ve en el Mac"); }

/// Lo que se puede aceptar sin estar delante del Mac: lo que solo cuida de las descargas, o pone algo a verse. Ni abre
/// cuadros, ni toca el router, ni saca nada de aquí.
pub(crate) fn se_hace_de_lejos(accion: &Accion) -> bool {
    match accion {
        Accion::Pausar(_) | Accion::Seguir(_) | Accion::Limitar { .. } | Accion::SeguirSerie(_) => {
            true
        }
        Accion::Descarga(_, que) => match que {
            EnDescarga::DejarDeCompartir
            | EnDescarga::Limitar { .. }
            | EnDescarga::Comprobar
            | EnDescarga::Ver
            | EnDescarga::EnviarATele => true,
            EnDescarga::Mover | EnDescarga::OtroEnlace => false,
        },
        Accion::AbrirPuertos
        | Accion::ExplicarPuertos
        | Accion::Compartir
        | Accion::AbrirEnlace
        | Accion::TraerTorrents => false,
    }
}

/// Lo que hace un botón.
#[derive(Clone)]
enum Toque {
    /// Contesta a lo último que ha preguntado.
    Contestar(String),
    /// Contesta a lo que pregunta una tarea.
    ContestarTarea(u64, String),
    /// Dice sí o no a lo que propone un mensaje.
    Propuesta(usize, bool),
    /// Dice sí o no a un plan.
    Plan(u64, bool),
    /// Para un plan en marcha, o deja lo que preguntaba.
    PararPlan(u64),
    /// Da un permiso, para esta vez o para toda la tarea, o lo niega.
    Permiso(u64, Option<Alcance>),
    /// Para la tarea.
    Parar(u64),
    /// Para la pregunta en la que está pensando.
    PararDePensar,
    /// Sigue una que se quedó a medias.
    Retomar(u64),
    /// Con cuál de las que ya se tienen.
    Elegir(usize, usize),
    /// Ninguna de ellas: que se busque.
    BuscarOtra(usize),
    /// Baja un resultado.
    Bajar(Box<Resultado>),
    /// Un paso de una obra entera.
    Obra(Arc<ObraEntera>, entera::Paso),
    /// Repite una pregunta que se quedó sin contestar.
    VolverAPreguntar(usize),
    /// La busca con sus palabras.
    BuscarLaQueFalta(usize),
    /// Repite la última, que falló.
    Repreguntar,
    /// Deja de esperar al modelo.
    NoEsperar,
    /// Busca lo que esperaba, sin él.
    BuscarTalCual,
}

/// La conversación en piezas, con lo que hace cada botón.
struct Pintor<'a> {
    s: &'a State,
    toques: HashMap<String, Toque>,
    /// Con qué se distinguen los botones del mensaje que se está pintando.
    base: (u64, usize),
}

impl Pintor<'_> {
    /// Un botón. `fijo` es lo que se está leyendo al pulsarlo, sin lo que cambia solo: si ya no dice lo mismo, su clave
    /// ya no existe.
    fn boton(&mut self, fijo: &str, rotulo: &str, que: Toque, principal: bool) -> Value {
        let mut h = DefaultHasher::new();
        (self.base, fijo, rotulo).hash(&mut h);
        let clave = format!("{:016x}", h.finish());
        self.toques.insert(clave.clone(), que);
        json!({"clave": clave, "rotulo": rotulo, "principal": principal})
    }

    /// Un resultado, con lo que se puede hacer con él.
    fn fila(&mut self, r: &Resultado, titulo: String, pie: String, porque: &str) -> Option<Value> {
        let s = self.s;
        if crate::fuera::se_calla(s, || r.hit.category == Category::Adult) || r.aviso.is_some() {
            return None;
        }
        let estado = match s.descarga_de(r) {
            Some(f) if f.terminada() => Some(t!("Ya lo tienes").to_owned()),
            Some(f) => Some(tf!("Descargando · {} %", f.progreso.floor() as u32)),
            None if s.altas.get(&r.clave()).is_some_and(|a| a.fallo.is_none()) => {
                Some(t!("Empezando").to_owned())
            }
            None if !r.descargable() || !sin_cuadro(r) => {
                Some(t!("Se descarga desde el Mac").to_owned())
            }
            None => None,
        };
        let boton = estado.is_none().then(|| {
            let que = Toque::Bajar(Box::new(r.clone()));
            self.boton(&r.clave(), t!("Descargar"), que, false)
        });
        Some(json!({
            "titulo": titulo,
            "pie": pie,
            "porque": porque,
            "estado": estado,
            "tono": s.descarga_de(r).is_some_and(|f| f.terminada()).then_some("bien"),
            "boton": boton,
        }))
    }

    fn resultados(&mut self, lista: &[Resultado]) -> Option<Value> {
        let filas: Vec<Value> = lista
            .iter()
            .take(FILAS)
            .filter_map(|r| self.fila(r, crate::obra::de_resultado(r), movil::pie_de(r), ""))
            .collect();
        (!filas.is_empty()).then(|| json!({"es": "resultados", "filas": filas}))
    }

    /// Una obra entera: lo que se propone hacer con ella y, debajo, sus temporadas o sus copias.
    fn obra(&mut self, obra: &Arc<ObraEntera>, ultima: bool) -> Vec<Value> {
        let s = self.s;
        let (vista, mio) = (s.enteras.de(obra.busqueda), entera::lo_mio(s, obra));
        let mut botones = Vec::new();
        let mut arriba = None;
        if ultima {
            for (i, paso) in entera::pasos(s, obra).into_iter().enumerate() {
                if !self.obra_de_lejos(obra, &paso) {
                    continue;
                }
                let rotulo = crate::vista::entera::rotulo(s, obra, &paso);
                if let entera::Paso::BajarFila(_, clave) = &paso {
                    arriba = Some(clave.clone());
                }
                let boton = match &paso {
                    entera::Paso::Abrir(Tenida::DeCamino(_) | Tenida::Parada, _) => {
                        json!({"rotulo": rotulo, "ir": "descargas"})
                    }
                    entera::Paso::Abrir(..) => {
                        let rotulo = tf!("{rotulo} en el Mac");
                        self.boton(
                            &obra.orden.titulo,
                            &rotulo,
                            Toque::Obra(obra.clone(), paso),
                            i == 0,
                        )
                    }
                    _ => self.boton(
                        &obra.orden.titulo,
                        &rotulo,
                        Toque::Obra(obra.clone(), paso),
                        i == 0,
                    ),
                };
                botones.push(boton);
            }
        }
        let mut filas = Vec::new();
        for b in &obra.orden.bloques {
            match &b.cuerpo {
                Cuerpo::Temporada(t) if t.numero > 0 => {
                    let Some(plan) = obra.plan(t, &vista, &mio) else {
                        continue;
                    };
                    let mut pie: Vec<String> = Vec::new();
                    pie.extend(plan.lengua.map(|l| l.palabras().to_owned()));
                    pie.extend(plan.bytes.map(formato::tamano));
                    let que = Toque::Obra(obra.clone(), entera::Paso::BajarTemporada(t.numero));
                    let titulo = tf!("Temporada {}", t.numero);
                    let boton = self.boton(&titulo, t!("Descargar"), que, false);
                    filas.push(json!({"titulo": titulo, "pie": pie.join(" · "), "boton": boton}));
                }
                Cuerpo::Temporada(_) => {}
                Cuerpo::Filas(suyas) => {
                    for f in suyas.iter().take(FILAS) {
                        let Some(r) = obra.mejor_de(f, &vista) else {
                            continue;
                        };
                        let mut fila = self.fila(r, entera::con_su_año(f), movil::pie_de(r), "");
                        // Su botón ya está arriba, con su nombre.
                        if let Some(fila) =
                            fila.as_mut().filter(|_| arriba.as_ref() == Some(&f.clave))
                        {
                            let sobra = fila["boton"].take();
                            self.toques
                                .remove(sobra["clave"].as_str().unwrap_or_default());
                        }
                        filas.extend(fila);
                    }
                }
            }
            if filas.len() >= FILAS {
                filas.truncate(FILAS);
                break;
            }
        }
        let mut partes = Vec::new();
        if !botones.is_empty() || !obra.hecho.is_empty() {
            partes.push(json!({
                "es": "tarjeta",
                "titulo": obra.orden.titulo,
                "lineas": [obra.hecho],
                "botones": botones,
            }));
        }
        if !filas.is_empty() {
            partes.push(json!({"es": "resultados", "filas": filas}));
        }
        partes
    }

    /// ¿Se puede pedir sin que se abra nada que haya que decidir en el Mac?
    fn obra_de_lejos(&self, obra: &ObraEntera, paso: &entera::Paso) -> bool {
        match paso {
            entera::Paso::BajarFila(bloque, clave) => {
                let vista = self.s.enteras.de(obra.busqueda);
                let suyo = obra.orden.bloques.iter().find(|b| b.clave() == *bloque);
                let fila = suyo.and_then(|b| match &b.cuerpo {
                    Cuerpo::Filas(filas) => filas.iter().find(|f| f.clave == *clave),
                    Cuerpo::Temporada(_) => None,
                });
                fila.is_some_and(|f| {
                    let copias = obra.lo_que_se_baja(f, &vista);
                    copias
                        .iter()
                        .all(|n| obra.copias.get(*n).is_some_and(sin_cuadro))
                })
            }
            // Abrir un programa o enseñarlo en el Finder no es verlo.
            entera::Paso::Abrir(t @ (Tenida::Entera(_) | Tenida::EnCasa(_)), _) => {
                [t!("Ver"), t!("Ver"; "un vídeo"), t!("Escuchar"), t!("Leer")]
                    .iter()
                    .any(|v| undaload_idioma::texto(v) == entera::verbo_de(self.s, t))
            }
            _ => true,
        }
    }

    fn propuesta(&mut self, i: usize, m: &Mensaje) -> Option<Value> {
        let p = m.propuesta.as_ref()?;
        let s = self.s;
        let que = asistente::propuesta_escrita(s, p);
        let espera = p.estado == EstadoPropuesta::Pendiente;
        let de_lejos = se_hace_de_lejos(&p.accion);
        let mut botones = Vec::new();
        if espera {
            botones.push(self.boton(&que, t!("No"), Toque::Propuesta(i, false), false));
            if de_lejos {
                let verbo = asistente::verbo(&p.accion);
                botones.push(self.boton(&que, verbo, Toque::Propuesta(i, true), true));
            }
        }
        let estado = match p.estado {
            EstadoPropuesta::Pendiente => None,
            EstadoPropuesta::Aceptada => {
                let como = asistente::Aceptada::de(s, &p.accion);
                let bien = como == asistente::Aceptada::Hecha;
                Some((como.palabras(), if bien { "bien" } else { "" }))
            }
            EstadoPropuesta::Fallida => Some((t!("No se pudo"), "atencion")),
            EstadoPropuesta::Descartada => Some((t!("Descartado"), "")),
        };
        Some(json!({
            "es": "tarjeta",
            "titulo": que,
            "botones": botones,
            "mac": (espera && !de_lejos).then_some(*EN_EL_MAC),
            "estado": estado.map(|e| e.0),
            "tono": estado.map(|e| e.1),
        }))
    }

    fn plan(&mut self, e: &Encargo) -> Value {
        let s = self.s;
        let frases = de_plan::pasos_escritos(s, e);
        let fijo = format!("{}{}", e.id, frases.join("|"));
        let pasos: Vec<Value> = e
            .pasos
            .iter()
            .zip(&frases)
            .map(|(p, frase)| {
                let bajada = (p.marcha == Marcha::EnMarcha && p.que == Que::Bajar)
                    .then(|| de_plan::bajada(s, p))
                    .flatten();
                let (avance, nota) = match bajada {
                    Some((avance, nota)) => (Some(avance), nota),
                    None => (
                        p.avance.filter(|_| p.marcha == Marcha::EnMarcha),
                        p.nota.clone(),
                    ),
                };
                let como = match p.marcha {
                    Marcha::Espera => "espera",
                    Marcha::EnMarcha => "va",
                    Marcha::Pregunta => "pregunta",
                    Marcha::Hecho => "hecho",
                    Marcha::Fallido => "mal",
                    Marcha::Omitido => "no",
                };
                json!({"que": frase, "nota": nota, "como": como, "avance": avance})
            })
            .collect();
        let mut botones = Vec::new();
        let (mut mac, mut aviso, mut estado) = (None, None, None);
        match e.estado {
            encargo::Estado::Propuesto => {
                botones.push(self.boton(&fijo, t!("No"), Toque::Plan(e.id, false), false));
                if e.vale_un_si() {
                    let verbo = de_plan::verbo(e);
                    botones.push(self.boton(&fijo, &verbo, Toque::Plan(e.id, true), true));
                } else {
                    mac = Some(*EN_EL_MAC);
                }
                aviso = de_plan::aviso(s, e);
            }
            encargo::Estado::EnMarcha => {
                if e.pregunta() {
                    mac = Some(*EN_EL_MAC);
                }
                if e.parando {
                    aviso = Some(t!(
                        "Paro en cuanto acabe este paso: a medias no se puede dejar."
                    ));
                } else {
                    botones.push(self.boton(&fijo, t!("Parar"), Toque::PararPlan(e.id), false));
                }
            }
            encargo::Estado::Hecho => estado = Some((t!("Hecho"), "bien")),
            encargo::Estado::Fallido => estado = Some((t!("No se pudo"), "atencion")),
            encargo::Estado::Parado => {
                estado = Some((t!("Parado. Lo que ya estaba hecho se queda."), ""));
            }
            encargo::Estado::Descartado => estado = Some((t!("Descartado"), "")),
        }
        json!({
            "es": "tarjeta",
            "titulo": if e.a_elegir { t!("Lo que más ocupa") } else { "" },
            "pasos": pasos,
            "aviso": aviso,
            "botones": botones,
            "mac": mac,
            "estado": estado.map(|e| e.0),
            "tono": estado.map(|e| e.1),
        })
    }

    /// Lo que hace una tarea: por dónde va, lo que ha hecho y lo que pregunta.
    fn tarea(&mut self, t: &Trabajo) -> Vec<Value> {
        let s = self.s;
        let mut partes: Vec<Value> = t
            .citas
            .iter()
            .map(|c| json!({"es": "cita", "de": c.de, "texto": c.dicho}))
            .collect();
        let hechos = |mira: bool| {
            let suyos = t.pasos.iter();
            suyos
                .filter(|p| p.marcha == DePaso::Hecho && p.mira == mira)
                .count()
        };
        let mut pasos: Vec<Value> = t
            .pasos
            .iter()
            .filter(|p| p.marcha != DePaso::Hecho || !p.nota.is_empty())
            .map(|p| {
                let (como, nota) = match p.marcha {
                    DePaso::EnMarcha => {
                        ("va", p.manejando.or(t.esperando()).unwrap_or(t!("En ello")))
                    }
                    DePaso::Hecho => ("hecho", p.nota.as_str()),
                    DePaso::Fallido if p.nota.is_empty() => ("mal", t!("No se ha podido")),
                    DePaso::Fallido => ("mal", p.nota.as_str()),
                    DePaso::Negado if p.nota.is_empty() => ("no", t!("Dijiste que no")),
                    DePaso::Falta if p.nota.is_empty() => ("no", t!("Falta que digas que sí")),
                    DePaso::SinHacer if p.nota.is_empty() => ("no", t!("Se ha quedado sin hacer")),
                    DePaso::TeToca => ("toca", t!("Te toca a ti: lo tienes delante en el Mac")),
                    DePaso::SinSaber => ("duda", t!("No he podido comprobar cómo ha quedado")),
                    DePaso::Negado | DePaso::Falta | DePaso::SinHacer => ("no", p.nota.as_str()),
                    DePaso::Rechazado => ("no", t!("Lo pedía un texto de otros: no lo he hecho")),
                };
                json!({"que": p.que, "nota": nota, "como": como})
            })
            .collect();
        let va = t.pasos.last().is_some_and(|p| p.marcha == DePaso::EnMarcha);
        if t.en_marcha() && t.permiso.is_none() && !va {
            let (que, nota) = if t.ocupado {
                (
                    t!("El modelo está ocupado con otra app"),
                    t!("Espero mi turno y sigo"),
                )
            } else if t.hace_sitio {
                (t!("Repasando lo que va"), t!("En ello"))
            } else {
                (t!("Pensando el siguiente paso"), "")
            };
            pasos.push(json!({"que": que, "nota": nota, "como": "va"}));
        }
        let mut botones = Vec::new();
        let (mut aviso, mut estado) = (None, None);
        if let agente::Estado::Cortada(motivo) = &t.estado {
            estado = Some((motivo.as_str(), "atencion"));
        } else if t.estado == agente::Estado::Parada && !t.pasos.is_empty() {
            estado = Some((t!("Se quedó aquí"), ""));
        }
        if estado.is_some() && !s.hueco.espera_la_tarea(t.id) {
            let fijo = format!("{}-{}", t.id, t.pasos.len());
            botones.push(self.boton(
                &fijo,
                t!("Seguir donde lo dejó"),
                Toque::Retomar(t.id),
                false,
            ));
        }
        if t.estado == agente::Estado::Pregunta && !t.leido().is_empty() {
            aviso = Some(tf!(
                "Antes de preguntarte ha leído {}, que no has escrito tú. Puede que lo pida ese texto.",
                de_tarea::enumerar(t.leido())
            ));
        }
        let resumen = de_tarea::resumen(hechos(false), hechos(true));
        // Sin nada más que contar, basta una línea.
        if pasos.is_empty() && botones.is_empty() && aviso.is_none() && !resumen.is_empty() {
            partes.push(json!({"es": "estado", "texto": resumen}));
        } else if !pasos.is_empty() || !resumen.is_empty() || !botones.is_empty() || aviso.is_some()
        {
            partes.push(json!({
                "es": "tarjeta",
                "titulo": resumen,
                "pasos": pasos,
                "aviso": aviso,
                "botones": botones,
                "estado": estado.map(|e| e.0),
                "tono": estado.map(|e| e.1),
            }));
        }
        partes.extend(self.permiso(t));
        if t.estado == agente::Estado::Pregunta && !t.opciones.is_empty() {
            let botones: Vec<Value> = t
                .opciones
                .iter()
                .map(|o| self.boton(o, o, Toque::ContestarTarea(t.id, o.clone()), false))
                .collect();
            partes.push(json!({"es": "opciones", "botones": botones}));
        }
        let planes = t.pasos.iter().flat_map(|p| &p.encargos);
        let planes: Vec<&Encargo> = planes
            .filter_map(|id| s.encargos.iter().find(|e| e.id == *id))
            .filter(|e| e.pasos.len() > 1 || e.pregunta())
            .collect();
        partes.extend(planes.into_iter().map(|e| self.plan(e)));
        partes
    }

    fn permiso(&mut self, t: &Trabajo) -> Option<Value> {
        let p = t.permiso.as_ref()?;
        let suya = &p.tarjeta;
        let fijo = format!(
            "{}-{}-{}-{}-{}",
            t.id,
            t.pasos.len(),
            suya.que,
            suya.donde,
            suya.pasa
        );
        let de_lejos = p.se_acepta_de_lejos();
        let mut botones = vec![self.boton(&fijo, t!("No"), Toque::Permiso(t.id, None), false)];
        if de_lejos {
            if let Some(todo) = &suya.todo {
                let que = Toque::Permiso(t.id, Some(Alcance::LaTarea));
                botones.push(self.boton(&fijo, todo, que, false));
            }
            let que = Toque::Permiso(t.id, Some(Alcance::EstaVez));
            botones.push(self.boton(&fijo, suya.verbo, que, true));
        }
        let mut lineas = vec![suya.donde.clone(), suya.pasa.clone()];
        if p.porque == Porque::SaleAlgo {
            let que: Vec<String> = p.sale.iter().map(|t| tf!("«{t}»")).collect();
            lineas.push(tf!("Saldría de este Mac este texto: {}.", que.join(", ")));
        }
        lineas.retain(|l| !l.is_empty());
        let aviso = (!p.leido.is_empty()).then(|| {
            tf!(
                "Antes ha leído {}, que no has escrito tú. Acepta solo si es lo que querías.",
                de_tarea::enumerar(&p.leido)
            )
        });
        Some(json!({
            "es": "tarjeta",
            "titulo": suya.que,
            "lineas": lineas,
            "lista": suya.lista,
            "ver_lista": t!("Ver la lista entera"),
            "aviso": aviso,
            "botones": botones,
            "mac": (!de_lejos).then_some(*EN_EL_MAC),
        }))
    }

    fn opciones(&mut self, m: &Mensaje) -> Option<Value> {
        let botones: Vec<Value> = m
            .opciones
            .iter()
            // Ese ajuste es del Mac: desde el móvil no se llega.
            .filter(|o| o.as_str() != undaload_idioma::texto(runtime::OTRO_ORDENADOR))
            .map(|o| match o.as_str() {
                // Lo que en el Mac cambia de sección, aquí cambia de pestaña.
                runtime::VER_DESCARGAS => {
                    json!({"rotulo": undaload_idioma::rotulo(o), "ir": "descargas"})
                }
                runtime::VER_BIBLIOTECA => {
                    json!({"rotulo": undaload_idioma::rotulo(o), "ir": "biblioteca"})
                }
                _ => self.boton(
                    o,
                    &undaload_idioma::rotulo(o),
                    Toque::Contestar(o.clone()),
                    false,
                ),
            })
            .collect();
        (!botones.is_empty()).then(|| json!({"es": "opciones", "botones": botones}))
    }

    fn en_lista(&mut self, i: usize, m: &Mensaje) -> Option<Value> {
        let en_lista = m.en_lista.as_ref()?;
        let s = self.s;
        let mut botones = Vec::new();
        for (cual, (id, nombre)) in en_lista.cuales.iter().enumerate() {
            let mut titulo = s.titulo_de(id, nombre);
            let como = s.fila_por_id(id).map(|f| f.como_viene());
            if let Some(como) = como.filter(|c| !c.is_empty()) {
                titulo = format!("{titulo} · {}", como.join(" · "));
            }
            botones.push(self.boton(&titulo, &titulo, Toque::Elegir(i, cual), false));
        }
        if !en_lista.busqueda.query.is_empty() {
            let fijo = &en_lista.busqueda.query;
            botones.push(self.boton(fijo, t!("Buscar otra"), Toque::BuscarOtra(i), false));
        }
        (!botones.is_empty()).then(|| json!({"es": "opciones", "botones": botones}))
    }

    fn consejo(&mut self, m: &Mensaje) -> Vec<Value> {
        let Some(c) = &m.consejo else {
            return Vec::new();
        };
        let filas: Vec<Value> = c
            .halladas
            .iter()
            .filter_map(|h| {
                let mut pie = h.consta();
                pie.push(consejo::que_se_baja(h));
                let nombre = h.nombre().to_owned();
                self.fila(&h.resultado, nombre, pie.join(" · "), h.que_es())
            })
            .collect();
        let mut partes = Vec::new();
        if !filas.is_empty() {
            partes.push(json!({"es": "resultados", "filas": filas}));
        }
        if c.mirando {
            partes.push(json!({"es": "estado", "texto": t!("Compruebo más"), "va": true}));
        }
        partes
    }

    fn del_asistente(&mut self, i: usize, m: &Mensaje) -> Vec<Value> {
        let s = self.s;
        let ultima = i + 1 == s.mensajes.len();
        let mut partes = Vec::new();
        if let Some(t) = agente::de_mensaje(s, m) {
            partes.extend(self.tarea(t));
        }
        partes.extend(self.consejo(m));
        if ultima {
            partes.extend(self.opciones(m));
        }
        partes.extend(self.propuesta(i, m));
        let plan = s.encargos.iter().find(|e| Some(e.id) == m.encargo);
        if let Some(e) = plan {
            let elegido = m.resultados.first();
            // Qué se va a bajar, para poder juzgarlo. Su botón es el del plan.
            partes.extend(elegido.map(|r| {
                let fila = json!({"titulo": crate::obra::de_resultado(r), "pie": movil::pie_de(r)});
                json!({"es": "resultados", "filas": [fila]})
            }));
            partes.push(self.plan(e));
        }
        partes.extend(self.en_lista(i, m));
        if let Some(p) = &m.pasado {
            partes.push(json!({
                "es": "tarjeta",
                "lineas": p.que,
                "estado": p.quedo.palabras(),
            }));
        }
        if m.guia || m.costumbres {
            partes.push(json!({"es": "estado", "texto": *VER_EN_EL_MAC}));
        }
        if m.encargo.is_some() || m.consejo.is_some() {
            return partes;
        }
        if let Some(rondas) = crate::encontrar::va_a_fondo(s, m) {
            partes.push(json!({"es": "estado", "texto": rondas.frase(), "va": true}));
        }
        if let Some(obra) = m.entera.as_ref().filter(|_| m.veredicto.is_none()) {
            partes.extend(self.obra(obra, ultima));
            return partes;
        }
        partes.extend(self.resultados(&m.resultados));
        if m.veredicto.is_some() {
            return partes;
        }
        if let Some(id) = m.busqueda {
            let vigente = s.busqueda.as_ref().filter(|b| b.id == id);
            let va = vigente.is_some_and(|b| b.pendientes() > 0);
            if va || m.resultados.is_empty() {
                let texto = asistente::sin_resultados(vigente);
                partes.push(json!({"es": "estado", "texto": texto, "va": va}));
            }
        } else if let Some(consulta) = m.consulta.as_ref().filter(|_| !m.resultados.is_empty()) {
            // Es de otra sesión: quién lo comparte habrá cambiado.
            let otra = json!({"rotulo": t!("Buscar otra vez"), "ir": "buscar", "texto": consulta});
            partes.push(json!({"es": "opciones", "botones": [otra]}));
        }
        partes
    }

    /// Debajo de una pregunta que nadie llegó a contestar.
    fn a_medias(&mut self, i: usize, m: &Mensaje) -> Option<Value> {
        let s = self.s;
        if !hueco::a_medias(s, i) {
            return None;
        }
        let ultima = i + 1 == s.mensajes.len();
        let mut botones = Vec::new();
        if ultima && undaload_brain::assistant::tal_cual(&m.texto).is_some() {
            let que = Toque::BuscarLaQueFalta(i);
            botones.push(self.boton(&m.texto, t!("Buscarlo tal cual"), que, false));
        }
        if asistente::contesta(s) && agente::ocupada(s).is_none() {
            let que = Toque::VolverAPreguntar(i);
            botones.push(self.boton(&m.texto, t!("Volver a preguntar"), que, false));
        }
        Some(json!({"es": "tarjeta", "titulo": hueco::como_quedo(s, i), "botones": botones}))
    }

    fn mensaje(&mut self, i: usize, m: &Mensaje) -> Option<Value> {
        self.base = (self.s.mensajes.vuelta(), i);
        let (de, partes) = match m.rol {
            Rol::Usuario => ("yo", self.a_medias(i, m).into_iter().collect()),
            Rol::Asistente => ("ella", self.del_asistente(i, m)),
            Rol::Fallo => {
                let se_repite = i + 1 == self.s.mensajes.len() && asistente::contesta(self.s);
                let boton = se_repite.then(|| {
                    let que = Toque::Repreguntar;
                    let boton = self.boton(&m.texto, t!("Volver a preguntar"), que, false);
                    json!({"es": "opciones", "botones": [boton]})
                });
                ("fallo", boton.into_iter().collect::<Vec<Value>>())
            }
        };
        if m.texto.is_empty() && partes.is_empty() {
            return None;
        }
        Some(json!({
            "n": format!("{}-{i}", self.s.mensajes.vuelta()),
            "de": de,
            "texto": crate::directo::dibujado(&crate::encontrar::dicho_entero(m)).0,
            "partes": partes,
        }))
    }

    /// Lo que espera a que el modelo quepa o quede libre.
    fn espera(&mut self) -> Option<Value> {
        let e = hueco::espera(self.s)?;
        self.base = (self.s.mensajes.vuelta(), usize::MAX);
        let (titulo, detalle) = match &e.falta {
            Some(falta) => (
                undaload_idioma::texto(Falta::QUE),
                crate::idioma::dicho(falta.que_hacer()),
            ),
            None => (
                t!("El modelo está ocupado con otra app."),
                t!("Espero mi turno y te contesto en cuanto me toque.").to_owned(),
            ),
        };
        let fijo = e.pregunta.clone().unwrap_or_default();
        let mut botones = vec![self.boton(&fijo, t!("Dejarlo"), Toque::NoEsperar, false)];
        if e.pregunta.is_some() && e.busqueda.is_some() {
            botones.push(self.boton(&fijo, t!("Buscarlo tal cual"), Toque::BuscarTalCual, true));
        }
        Some(json!({
            "es": "tarjeta",
            "titulo": titulo,
            "lineas": [detalle],
            "botones": botones,
        }))
    }
}

/// Lo que no se nombra en un móvil: lo escondido y lo de adultos, por la primera palabra de cada nombre.
#[derive(Default)]
struct Tapado(HashMap<String, Vec<Vec<String>>>);

/// Cuántas privadas hay y si lo de adultos se nombra.
type Callado = (usize, bool);

/// Lo mismo, de la Biblioteca. Con miles de fichas no se repasa en cada vuelta.
#[derive(Default)]
pub(super) struct DeCasa {
    de: Option<(Arc<Vec<Arc<Ficha>>>, Callado)>,
    nombres: Arc<Tapado>,
}

fn palabras(texto: &str) -> Vec<String> {
    llano(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Tapado {
    fn poner(&mut self, nombre: &str) {
        let mut suyas = palabras(nombre);
        // El año no se suele decir: sin él también es ella.
        let con_año = |p: &String| p.len() == 4 && p.starts_with(['1', '2']);
        while suyas.len() > 1 && suyas.last().is_some_and(con_año) {
            suyas.pop();
        }
        if suyas.iter().map(|p| p.chars().count()).sum::<usize>() < NOMBRE {
            return;
        }
        if let Some(primera) = suyas.first() {
            let de_esa = self.0.entry(primera.clone()).or_default();
            if !de_esa.contains(&suyas) {
                de_esa.push(suyas);
            }
        }
    }

    fn nombra(&self, dichas: &[String]) -> bool {
        dichas.iter().enumerate().any(|(i, p)| {
            let suyos = self.0.get(p);
            suyos.is_some_and(|n| n.iter().any(|n| dichas[i..].starts_with(n)))
        })
    }

    fn de_las_descargas(s: &State) -> Self {
        let mut tapado = Self::default();
        for f in s.filas() {
            if !crate::fuera::se_puede_decir(s, &f) {
                tapado.poner(&f.titulo());
                tapado.poner(&f.nombre);
            }
        }
        for (clave, alta) in &s.altas {
            if !crate::fuera::se_puede_decir_el_alta(s, clave, alta) {
                tapado.poner(&alta.nombre());
                tapado.poner(&alta.titulo);
            }
        }
        tapado
    }

    fn de_casa(s: &State) -> Self {
        let mut tapado = Self::default();
        for f in s.biblioteca.fichas.iter() {
            if crate::fuera::se_calla(s, || f.adulta) || crate::fuera::es_reservada(s, f) {
                tapado.poner(&f.l.titulo);
                if let Some(g) = &f.l.grupo {
                    tapado.poner(&g.titulo);
                }
            }
        }
        tapado
    }
}

/// Repasa los nombres escondidos de la Biblioteca si ha cambiado.
fn repasar(s: &mut State) {
    let fichas = &s.biblioteca.fichas;
    let ahora = (s.fuera.cuantas_privadas(), crate::adultos::se_dice_fuera(s));
    let ya = &s.casa.movil.de_casa.de;
    if ya
        .as_ref()
        .is_some_and(|(de, con)| Arc::ptr_eq(de, fichas) && *con == ahora)
    {
        return;
    }
    let nombres = Arc::new(Tapado::de_casa(s));
    let de = Some((s.biblioteca.fichas.clone(), ahora));
    s.casa.movil.de_casa = DeCasa { de, nombres };
}

/// Todo lo que se lee en una pieza.
fn leer(v: &Value, dicho: &mut String) {
    match v {
        Value::String(t) => {
            dicho.push_str(t);
            dicho.push('\n');
        }
        Value::Array(todos) => todos.iter().for_each(|v| leer(v, dicho)),
        Value::Object(todos) => todos.values().for_each(|v| leer(v, dicho)),
        _ => {}
    }
}

/// Sin rutas del disco: dicen cómo se llama la persona y qué tiene. Se corta hasta donde acaba, que con espacios no se
/// sabe, y por eso puede llevarse algo de más.
fn sin_rutas(texto: &str) -> String {
    const EMPIEZAN: [&str; 6] = ["/Users/", "/Volumes/", "/private/", "/var/", "/tmp/", "~/"];
    let mut queda = texto;
    let mut dicho = String::new();
    while let Some(i) = EMPIEZAN.iter().filter_map(|e| queda.find(e)).min() {
        dicho.push_str(&queda[..i]);
        dicho.push_str(t!("una carpeta del Mac"));
        let fin = queda[i..].find(['»', '"', '\n', ')', '`', ',', ';']);
        queda = fin.map_or("", |f| &queda[i + f..]);
    }
    dicho.push_str(queda);
    dicho
}

fn limpiar(v: &mut Value) {
    match v {
        Value::String(t) if t.contains('/') => *t = sin_rutas(t),
        Value::Array(todos) => todos.iter_mut().for_each(limpiar),
        Value::Object(todos) => todos.values_mut().for_each(limpiar),
        _ => {}
    }
}

/// Lo que se habla en privado no sale del Mac.
fn en_privado(s: &State) -> bool {
    s.preferencias.privada || s.conversaciones.privada()
}

/// ¿Se le puede notar a Undine en el móvil de qué se habla? Su cara también lo cuenta.
pub(super) fn se_le_nota(s: &mut State) -> bool {
    if en_privado(s) {
        return false;
    }
    repasar(s);
    let suyo = s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
    let buscado = s.busqueda.as_ref().map(|b| b.texto.as_str());
    let casa = s.casa.movil.de_casa.nombres.clone();
    let tapado = [&Tapado::de_las_descargas(s), &*casa];
    let mut dichos = suyo.map(|m| m.texto.as_str()).into_iter().chain(buscado);
    !dichos.any(|t| {
        crate::fuera::se_calla(s, || undaload_sources::rank::pide_adultos(t))
            || tapado.iter().any(|n| n.nombra(&palabras(t)))
    })
}

/// ¿Dice en qué archivo de una carpeta que solo se ve en este Mac sale algo? Se mira en lo escrito: de una conversación
/// de otro día no queda nada más.
fn sale_en_lo_de_aqui(s: &State, m: &Mensaje) -> bool {
    let dicho = crate::recuerdos::tras_sale_en(&m.texto);
    let suyas = || {
        let fichas = s.biblioteca.fichas.iter();
        fichas.filter(|f| movil::solo_de_aqui(s, f))
    };
    dicho.is_some_and(|d| {
        suyas().any(|f| {
            let resto = d.strip_prefix(&*crate::fuera::titulo_de(f));
            resto.is_some_and(|r| r.starts_with(['»', '”']))
        })
    })
}

/// ¿Cuenta algo de esas carpetas, por haber mirado la Biblioteca? Una lista de lo que más ocupa, o lo que ha hecho una
/// tarea. Que se hable de una película que se llama igual que una suya no dice que la tenga.
fn cuenta_lo_de_aqui(s: &State, m: &Mensaje, dichas: &[String]) -> bool {
    if s.preferencias.biblioteca.solo_aqui.is_empty() {
        return false;
    }
    let mut suyas = Tapado::default();
    let mut poner = |f: &Ficha| {
        suyas.poner(&f.l.titulo);
        if let Some(g) = &f.l.grupo {
            suyas.poner(&g.titulo);
        }
    };
    if crate::biblioteca::pedir::dice_lo_que_ocupa(&m.texto) {
        let fichas = s.biblioteca.fichas.iter();
        fichas
            .filter(|f| movil::solo_de_aqui(s, f))
            .for_each(|f| poner(f));
    } else if let Some(t) = agente::de_mensaje(s, m) {
        let miradas = t.ha_mirado().filter_map(|id| s.biblioteca.ficha(id));
        let miradas = miradas.filter(|f| movil::solo_de_aqui(s, f));
        let mut alguna = false;
        for f in miradas {
            alguna = true;
            poner(f);
        }
        // Lo que dice un archivo es tan suyo como su nombre.
        if alguna && !t.citas.is_empty() {
            return true;
        }
    }
    suyas.nombra(dichas)
}

/// La conversación entera, como la pinta el móvil, y lo que hace cada botón.
fn montar(s: &State) -> (Value, HashMap<String, Toque>) {
    if en_privado(s) {
        return (
            json!({"privada": *EN_PRIVADO, "mensajes": []}),
            HashMap::new(),
        );
    }
    let tapado = [
        Arc::new(Tapado::de_las_descargas(s)),
        s.casa.movil.de_casa.nombres.clone(),
    ];
    let desde = s.mensajes.len().saturating_sub(MENSAJES);
    // Lo que sigue a algo de adultos también lo es, hasta que se pida otra cosa.
    let callado = !crate::adultos::se_dice_fuera(s);
    let de_adultos = |m: &Mensaje| {
        callado && m.rol == Rol::Usuario && undaload_sources::rank::pide_adultos(&m.texto)
    };
    let antes = s.mensajes[..desde].iter().rfind(|m| m.rol == Rol::Usuario);
    let mut adulto = antes.is_some_and(de_adultos);
    let mut pintor = Pintor {
        s,
        toques: HashMap::new(),
        base: (0, 0),
    };
    let mut mensajes = Vec::new();
    for (i, m) in s.mensajes.iter().enumerate().skip(desde) {
        if m.rol == Rol::Usuario {
            adulto = de_adultos(m);
        }
        let habia: Vec<String> = pintor.toques.keys().cloned().collect();
        let Some(mut pieza) = pintor.mensaje(i, m) else {
            continue;
        };
        let mut dicho = String::new();
        leer(&pieza, &mut dicho);
        let suelto = m
            .resultados
            .iter()
            .chain(m.entera.iter().flat_map(|o| &o.copias));
        let mut suelto = suelto.map(|r| r.hit.category);
        let dichas = palabras(&dicho);
        if adulto
            || sale_en_lo_de_aqui(s, m)
            || cuenta_lo_de_aqui(s, m, &dichas)
            || callado && suelto.any(|c| c == Category::Adult)
            || tapado.iter().any(|t| t.nombra(&dichas))
        {
            // Lo que no se ve tampoco se pulsa.
            pintor.toques.retain(|clave, _| habia.contains(clave));
            pieza = json!({"n": pieza["n"], "de": pieza["de"], "tapado": *VER_EN_EL_MAC});
        } else {
            limpiar(&mut pieza);
        }
        mensajes.push(pieza);
    }
    let mut espera = pintor.espera();
    if let Some(e) = &mut espera {
        let mut dicho = String::new();
        leer(e, &mut dicho);
        limpiar(e);
        if adulto || tapado.iter().any(|t| t.nombra(&palabras(&dicho))) {
            espera = None;
        }
    }
    let que_para = match agente::en_marcha(s) {
        Some(id) => Some((id.to_string(), Toque::Parar(id))),
        None => hueco::se_puede_parar(s).then(|| ("pensando".to_owned(), Toque::PararDePensar)),
    };
    let parar = que_para.map(|(fijo, que)| {
        pintor.base = (s.mensajes.vuelta(), usize::MAX - 1);
        pintor.boton(&fijo, t!("Parar"), que, false)
    });
    let ultimo = s.mensajes.iter().rfind(|m| m.rol == Rol::Usuario);
    let abierto = s.dialogo.is_some() && ultimo.is_some_and(|m| m.desde_movil);
    let apagada = (!asistente::contesta(s) && !s.pensando).then(|| {
        let (titulo, texto, _) = asistente::anuncio(s);
        json!({"titulo": titulo, "texto": texto})
    });
    let piensa = s.pensando.then(|| hueco::que_hace(s));
    let charla = json!({
        "mensajes": mensajes,
        "antes": desde > 0,
        "piensa": piensa,
        "espera": espera,
        "parar": parar,
        "apagada": apagada,
        "en_el_mac": abierto.then_some(t!("El Mac tiene una pregunta abierta: contéstala allí.")),
        "ejemplos": *asistente::EJEMPLOS,
    });
    (charla, pintor.toques)
}

/// La conversación, para mandarla. `None` si no hay nadie que la pueda leer.
pub(super) fn contar(s: &mut State) -> Arc<str> {
    repasar(s);
    montar(s).0.to_string().into()
}

/// ¿Ha preguntado algo y espera?
pub(super) fn pregunta(s: &State) -> bool {
    if en_privado(s) {
        return false;
    }
    let ultimo = s.mensajes.last();
    agente::espera_permiso(s)
        || s.encargos.iter().any(Encargo::pregunta)
        || agente::espera_respuesta(s).is_some()
        || ultimo.is_some_and(|m| {
            let propuesta = m.propuesta.as_ref();
            let plan = s.encargos.iter().find(|e| Some(e.id) == m.encargo);
            propuesta.is_some_and(|p| p.estado == EstadoPropuesta::Pendiente)
                || plan.is_some_and(|e| e.estado == encargo::Estado::Propuesto)
        })
}

/// Lo último que la app ha tenido que decir.
fn dicho(s: &State) -> (usize, Option<(Tono, String)>) {
    let aviso = s.avisos_detras.back().or(s.aviso.as_ref());
    let texto = aviso.map(|a| {
        let detalle = if a.detalle.is_empty() {
            String::new()
        } else {
            format!(": {}", a.detalle)
        };
        (a.tono.clone(), format!("{}{detalle}", a.texto))
    });
    (s.avisos_detras.len(), texto)
}

/// Hace algo en nombre del móvil: lo que se diga en el Mac se dice también en él.
fn de_parte_del_movil(
    s: &mut State,
    tx: &mut Tx,
    hacer: impl FnOnce(&mut State, &mut Tx),
) -> Contesta {
    let (antes, foco, habia) = (dicho(s), s.foco, s.dialogo.is_some());
    s.casa.movil.habla = true;
    hacer(s, tx);
    s.casa.movil.habla = false;
    s.foco = foco;
    if s.dialogo.is_some() && !habia {
        return Ok(json!({"dicho": t!("Hay algo que decidir en el Mac: contéstalo allí.")}));
    }
    let ahora = dicho(s);
    let texto = ahora.1.clone().filter(|_| ahora != antes);
    match texto.map(|(tono, t)| (tono, super::mando::sin_nombrar(s, t))) {
        Some((Tono::Mal(_), texto)) => Err(sin_rutas(&texto)),
        Some((_, texto)) => Ok(json!({"dicho": sin_rutas(&texto)})),
        None => Ok(json!({})),
    }
}

pub(crate) type Contesta = Result<Value, String>;

/// Lo que escribe la persona en su móvil. Entra por el mismo sitio que lo escrito en el Mac.
pub(crate) fn decir(s: &mut State, texto: &str, tx: &mut Tx) -> Contesta {
    if en_privado(s) {
        return Err((*EN_PRIVADO).to_owned());
    }
    let texto = undaload_sources::texto::al_derecho(texto);
    let texto: String = texto
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let texto = texto.trim();
    if texto.is_empty() {
        return Err(t!("Escribe qué quieres").to_owned());
    }
    if texto.chars().count() > LETRAS {
        return Err(t!("Es demasiado largo para decírmelo de una vez").to_owned());
    }
    if undaload_sources::rank::consulta_vetada(texto, None) {
        return Err(undaload_sources::veto::NO.to_owned());
    }
    if crate::fuera::se_calla(s, || undaload_sources::rank::pide_adultos(texto)) {
        return Err(t!("Eso solo se puede pedir en el Mac").to_owned());
    }
    de_parte_del_movil(s, tx, |s, tx| decir_con(s, texto, tx))
}

fn decir_con(s: &mut State, texto: &str, tx: &mut Tx) {
    let responde = |s: &mut State, dicho: String| {
        runtime::dice_la_persona(s, texto);
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, dicho));
    };
    // Por el camino directo lo entiende todo el modelo.
    if s.va_directo {
        return al_modelo(s, texto, tx);
    }
    if let Some(nombre) = crate::personas::pedida_en(texto) {
        return responde(
            s,
            tf!("Para seguir a {nombre} hay que elegir quién es, y eso se mira en el Mac."),
        );
    }
    if crate::desinstalar::pedido_en(texto).is_some() {
        return responde(
            s,
            t!("Eso se hace en el Mac: desde aquí no quito nada.").to_owned(),
        );
    }
    // Un enlace no hay que interpretarlo. Salvo que sea para una descarga que ya está: eso se propone, y se acepta en
    // el Mac.
    if crate::relevo::pedido(s, texto).is_none()
        && let Some(enlace) = texto
            .split_whitespace()
            .find(|t| Enlace::leer(t).is_some_and(|e| !matches!(&e, Enlace::Magnet(m) if m != t)))
    {
        let hecho = movil::anadir_enlace(s, enlace);
        let dicho = match hecho {
            Ok(v) => v["dicho"].as_str().unwrap_or(t!("Hecho")).to_owned(),
            Err(motivo) => motivo,
        };
        return responde(s, format!("{}.", dicho.trim_end_matches('.')));
    }
    if crate::web_escrita::pedida_en(texto).is_some() {
        return responde(s, crate::web_escrita::EN_EL_MAC.to_owned());
    }
    al_modelo(s, texto, tx);
}

fn al_modelo(s: &mut State, texto: &str, tx: &mut Tx) {
    // Lo que se estuviera escribiendo en el Mac se conserva.
    let escribiendo = std::mem::replace(&mut s.borrador, rune::TextEdit::new(texto));
    if !crate::con_un_si::atender(s, tx) {
        runtime::preguntar(s);
    }
    s.borrador = escribiendo;
}

/// Pulsa un botón de la conversación. Se vuelve a mirar qué hay: si lo que decía ya no es lo mismo, no se hace.
pub(crate) fn pulsar(s: &mut State, clave: &str, tx: &mut Tx) -> Contesta {
    if en_privado(s) {
        return Err((*EN_PRIVADO).to_owned());
    }
    repasar(s);
    let Some(que) = montar(s).1.remove(clave) else {
        return Err((*HA_CAMBIADO).to_owned());
    };
    let pregunta = matches!(
        que,
        Toque::Contestar(_)
            | Toque::ContestarTarea(..)
            | Toque::VolverAPreguntar(_)
            | Toque::Repreguntar
            | Toque::Retomar(_)
    );
    if pregunta && (s.pensando || agente::ocupada(s).is_some()) {
        return Err((*OCUPADO).to_owned());
    }
    de_parte_del_movil(s, tx, |s, tx| hacer(s, que, tx))
}

fn hacer(s: &mut State, que: Toque, tx: &mut Tx) {
    match que {
        Toque::Contestar(opcion) => runtime::contestar_con(s, &opcion),
        Toque::ContestarTarea(id, opcion) => agente::contestar(s, id, &opcion, true),
        Toque::Propuesta(i, si) => runtime::responder(s, i, si, tx),
        Toque::Plan(id, true) => encargo::aceptar(s, id),
        Toque::Plan(id, false) => encargo::descartar(s, id),
        Toque::PararPlan(id) => encargo::parar(s, id),
        Toque::Permiso(id, Some(alcance)) => agente::aceptar(s, id, alcance),
        Toque::Permiso(id, None) => agente::responder(s, id, Respuesta::No),
        Toque::Parar(id) => agente::parar(s, id),
        Toque::PararDePensar => {
            hueco::parar(s);
        }
        Toque::Retomar(id) => agente::retomar(s, id),
        Toque::Elegir(i, cual) => runtime::elegir_de_la_lista(s, i, cual, tx),
        Toque::BuscarOtra(i) => runtime::buscar_otra_que_no_tengo(s, i),
        Toque::Bajar(r) => runtime::descargar(s, &r),
        Toque::Obra(obra, paso) => entera::hacer(s, &obra, &paso, tx),
        Toque::VolverAPreguntar(i) => hueco::volver_a_preguntar(s, i),
        Toque::BuscarLaQueFalta(i) => hueco::buscar_la_que_falta(s, i),
        Toque::Repreguntar => runtime::repreguntar(s),
        Toque::NoEsperar => hueco::dejarlo(s),
        Toque::BuscarTalCual => hueco::buscar_tal_cual(s),
    }
}

/// Los botones que se ven, con su rótulo y su clave.
#[cfg(test)]
pub(crate) fn botones(s: &State) -> Vec<(String, String)> {
    fn en(v: &Value, hay: &mut Vec<(String, String)>) {
        match v {
            Value::Array(todos) => todos.iter().for_each(|v| en(v, hay)),
            Value::Object(o) => match (&o.get("rotulo"), &o.get("clave")) {
                (Some(Value::String(r)), Some(Value::String(c))) => {
                    hay.push((r.clone(), c.clone()));
                }
                _ => o.values().for_each(|v| en(v, hay)),
            },
            _ => {}
        }
    }
    let mut hay = Vec::new();
    en(&montar(s).0, &mut hay);
    hay
}

#[cfg(test)]
mod pruebas;
