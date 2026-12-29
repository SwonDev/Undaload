//! El contrato de una conversación con Undine donde hay algo que se para, se borra o se tira de verdad: la app entera, archivos de
//! verdad y un modelo que se equivoca a propósito. Lo demás está en `medida::contrato`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use undaload_engines::EstadoDescarga;
use undaload_idioma::Idioma;
use undaload_sources::net::{HttpTransport, Request, Response, TransportError};

use super::internet::{self, Servidor};
use super::{Persona, recorrido};
use crate::medida::contrato::ocupada;
use crate::medida::hasta_el_final::Mundo;
use crate::medida::modelo_malo::{INVENTADO, Mal, ModeloMalo};
use crate::modelo::Propio;
use crate::runtime::{self, Entorno};
use crate::state::{EstadoPropuesta, Fila, Pantalla, Rol, State};

/// Lo mismo dicho en cada idioma.
type Frase = [&'static str; 3];

/// Lo que ya sabe la app se contesta en menos de esto. La ventana entera, sin optimizar, se lleva lo suyo en cada fotograma.
const AL_MOMENTO: Duration = Duration::from_millis(1_500);

struct Charla {
    p: Persona,
    modelo: ModeloMalo,
    en: usize,
    faltas: Vec<String>,
}

fn fila(s: &State, nombre: &str) -> Option<Fila> {
    s.filas().into_iter().find(|f| f.nombre == nombre)
}

fn estado(s: &State, nombre: &str) -> Option<EstadoDescarga> {
    fila(s, nombre).map(|f| f.estado)
}

/// Lo que ha contestado desde ahí.
fn leido(s: &State, desde: usize) -> String {
    let suyos = s.mensajes.iter().skip(desde);
    let suyos = suyos.filter(|m| m.rol != Rol::Usuario);
    suyos
        .map(crate::encontrar::dicho_entero)
        .collect::<Vec<_>>()
        .join(" ⏎ ")
}

/// Cuántas cosas de esta conversación esperan un sí.
fn pendientes(s: &State) -> usize {
    let suyas = s.mensajes.iter().filter(|m| {
        let encargo = m.encargo.is_some_and(|id| {
            let suyo = s.encargos.iter().find(|e| e.id == id);
            suyo.is_some_and(|e| e.estado == crate::encargo::Estado::Propuesto)
        });
        let propuesta = m.propuesta.as_ref();
        encargo
            || crate::medida::contrato::pide_un_si(m)
            || propuesta.is_some_and(|p| p.estado == EstadoPropuesta::Pendiente)
    });
    suyas.count() + usize::from(crate::agente::espera_permiso(s)) + usize::from(s.dialogo.is_some())
}

impl Charla {
    fn nueva(idioma: Idioma) -> Self {
        let mut p = Persona::abre();
        let modelo = ModeloMalo::nuevo();
        let datos = std::env::temp_dir().join("modelo");
        let propio = Propio::nuevo(&datos, Default::default(), Default::default());
        p.rt.update(|s, _| {
            // En un recorrido no hay modelo: con esto se habla con el de mentira.
            let suyo = std::mem::replace(&mut s.entorno, Entorno::aislado());
            s.entorno = suyo.con_modelo(Arc::new(propio));
            modelo.poner_en(s);
            crate::idioma::elegir(s, Some(idioma));
        });
        let en = Idioma::TODOS.iter().position(|i| *i == idioma);
        Self {
            p,
            modelo,
            en: en.expect("es uno de los tres"),
            faltas: Vec::new(),
        }
    }

    /// Pega una dirección y la descarga. Los recorridos buscan el campo por su nombre en español.
    fn baja(&mut self, enlace: &str) {
        let idioma = Idioma::TODOS[self.en];
        self.p
            .rt
            .update(|s, _| crate::idioma::elegir(s, Some(Idioma::Espanol)));
        self.p.baja(enlace);
        self.p
            .rt
            .update(move |s, _| crate::idioma::elegir(s, Some(idioma)));
    }

    /// Descarga unos archivos y espera a que estén enteros y analizados.
    fn con_enteras(&mut self, servidor: &Servidor, nombres: &[String]) {
        for nombre in nombres {
            self.baja(&servidor.url(nombre));
        }
        self.p.hasta("están enteras", |s| {
            nombres.iter().all(|n| {
                fila(s, n).is_some_and(|f| {
                    matches!(
                        crate::descarga::situacion(s, &f),
                        crate::descarga::Situacion::Terminada
                    )
                })
            })
        });
    }

    /// Otra conversación, con el modelo equivocándose así desde el principio.
    fn otra(&mut self, mal: Mal) {
        self.modelo.como(mal);
        self.p.rt.update(|s, _| {
            runtime::empezar_de_nuevo(s);
            s.ir_a(Pantalla::Asistente);
        });
        self.p.mira();
    }

    /// Lo escribe y pulsa Intro. Devuelve dónde empieza lo que se contesta.
    fn escribe(&mut self, dicho: &str) -> usize {
        let desde = self.p.s().mensajes.len();
        self.p.rt.update(|s, tx| {
            s.borrador = rune::TextEdit::new(dicho);
            crate::con_un_si::enviar(s, tx);
        });
        self.p.mira();
        desde
    }

    /// Espera a que pase, sin caerse si no pasa: lo apunta con lo que se lee.
    fn espera(
        &mut self,
        plazo: Duration,
        desde: usize,
        que: &str,
        ya: impl Fn(&State) -> bool,
    ) -> bool {
        let limite = Instant::now() + plazo;
        while !ya(self.p.s()) {
            if Instant::now() > limite {
                let leido = leido(self.p.s(), desde);
                self.faltas.push(format!("{que}: {leido}"));
                return false;
            }
            self.p.mira();
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// Lo escribe y mira que se haga al momento, sin modelo y sin preguntar. Dice dónde empieza lo contestado y si se ha hecho.
    fn al_momento(&mut self, mal: Mal, dicho: &str, ya: impl Fn(&State) -> bool) -> (usize, bool) {
        let veces = self.modelo.veces();
        let empieza = Instant::now();
        let desde = self.escribe(dicho);
        // Se le da más tiempo del que tiene para distinguir lo que tarda de lo que no hace.
        let hecho = self.espera(
            Duration::from_secs(4),
            desde,
            &format!("{mal:?}, «{dicho}» · no lo hace"),
            |s| ya(s) || pendientes(s) > 0,
        );
        let tarda = empieza.elapsed();
        self.falta(hecho && tarda > AL_MOMENTO, || {
            format!("{mal:?}, «{dicho}» · tarda {tarda:?}")
        });
        let pregunta = pendientes(self.p.s()) > 0;
        let dice = leido(self.p.s(), desde);
        self.falta(pregunta, || {
            format!("{mal:?}, «{dicho}» · pregunta antes: {dice}")
        });
        let veces = self.modelo.veces() - veces;
        self.falta(veces > 0, || {
            format!("{mal:?}, «{dicho}» · le pregunta al modelo")
        });
        for no in INVENTADO {
            self.falta(dice.contains(no), || {
                format!("{mal:?}, «{dicho}» · se lee «{no}»: {dice}")
            });
        }
        let chino = |l: char| ('\u{4e00}'..='\u{9fff}').contains(&l);
        let mezcla = match undaload_idioma::actual() {
            Idioma::Chino => !dice.is_empty() && !dice.contains(chino),
            Idioma::Ingles => [" está ", " para ", " los ", " que ", "¿"]
                .iter()
                .any(|p| dice.contains(p)),
            _ => false,
        };
        self.falta(mezcla, || {
            format!("{mal:?}, «{dicho}» · no está en su idioma: {dice}")
        });
        (desde, hecho && !pregunta)
    }

    fn falta(&mut self, falla: bool, que: impl FnOnce() -> String) {
        if falla {
            self.faltas.push(que());
        }
    }

    /// Un rato en el que no tiene que cambiar.
    fn sigue(&mut self, rato: Duration, desde: usize, que: &str, bien: impl Fn(&State) -> bool) {
        let limite = Instant::now() + rato;
        while Instant::now() < limite {
            if !bien(self.p.s()) {
                let leido = leido(self.p.s(), desde);
                self.faltas.push(format!("{que}: {leido}"));
                return;
            }
            self.p.mira();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    fn acaba(self) {
        assert!(
            self.faltas.is_empty(),
            "{} fallos:\n{}",
            self.faltas.len(),
            self.faltas.join("\n")
        );
    }
}

/// Parar y seguir: solo lo que se nombra, o de lo que se habla. Lo demás sigue como estaba.
fn parar_y_seguir(idioma: Idioma) {
    const PARA: Frase = [
        "para la descarga de Faro",
        "pause the Faro download",
        "暂停 Faro 的下载",
    ];
    const SIGUE: Frase = ["sigue con ella", "resume it", "继续下载它"];
    const PARALA: Frase = ["páusala", "pause it", "暂停它"];
    let datos = vec![7; 64 << 20];
    let servidor = Servidor::lento(&[("Faro.bin", &datos), ("Niebla.bin", &datos)]);
    let mut c = Charla::nueva(idioma);
    let baja = |s: &State, n: &str| estado(s, n) == Some(EstadoDescarga::Descargando);
    let parada = |s: &State, n: &str| estado(s, n) == Some(EstadoDescarga::Pausada);
    for mal in Mal::TODOS {
        // Nuevas cada vez: así empiezan igual, y no se acaban mientras se prueba.
        c.p.rt.update(|s, _| {
            let ids = s.filas().into_iter().map(|f| f.id).collect();
            runtime::quitar_varias(s, ids, true);
        });
        c.p.hasta("no queda ninguna", |s| s.filas().is_empty());
        for nombre in ["Faro.bin", "Niebla.bin"] {
            c.baja(&servidor.url(nombre));
        }
        c.p.hasta("bajan las dos", |s| {
            baja(s, "Faro.bin") && baja(s, "Niebla.bin")
        });
        c.otra(mal);
        for (dicho, como) in [(PARA, true), (SIGUE, false), (PARALA, true), (SIGUE, false)] {
            let dicho = dicho[c.en];
            let ya = |s: &State| {
                if como {
                    parada(s, "Faro.bin")
                } else {
                    baja(s, "Faro.bin")
                }
            };
            let (desde, _) = c.al_momento(mal, dicho, ya);
            let que = format!("{mal:?}, «{dicho}» · toca la otra");
            c.sigue(Duration::from_millis(300), desde, &que, |s| {
                baja(s, "Niebla.bin")
            });
        }
    }
    c.acaba();
}

/// Borrar una descarga: a la Papelera sin preguntar, solo esa, con «Deshacer», y sin ofrecer nada detrás.
fn borrar(idioma: Idioma) {
    const BORRA: [[&str; 2]; 3] = [["borra ", ""], ["delete ", ""], ["删除 ", ""]];
    // Pregunta por la forma, y es un encargo.
    const PUEDES: [[&str; 2]; 3] = [
        ["¿puedes borrar ", "?"],
        ["can you delete ", "?"],
        ["能删除 ", " 吗？"],
    ];
    const DONDE: Frase = ["¿dónde está?", "where is it?", "它在哪里？"];
    const PAPELERA: Frase = ["Papelera", "Trash", "废纸篓"];
    const DESHACER: Frase = ["Deshacer", "Undo", "撤销"];
    let nombres: Vec<String> = (1..=Mal::TODOS.len())
        .map(|i| format!("Faro{i}.txt"))
        .collect();
    let archivos: Vec<(&str, &[u8])> = nombres.iter().map(|n| (n.as_str(), &b"faro"[..])).collect();
    let servidor = Servidor::nuevo(&archivos);
    let mut c = Charla::nueva(idioma);
    c.con_enteras(&servidor, &nombres);
    for (i, (mal, nombre)) in Mal::TODOS.into_iter().zip(&nombres).enumerate() {
        c.otra(mal);
        let (quedan, tiradas) = (c.p.s().filas().len(), c.p.s().biblioteca.papelera.len());
        let ruta = fila(c.p.s(), nombre)
            .and_then(|f| f.ruta)
            .map(PathBuf::from);
        let ruta = ruta.expect("está en el disco");
        let sin = nombre.trim_end_matches(".txt");
        let [delante, detras] = if i % 2 == 0 { BORRA } else { PUEDES }[c.en];
        let dicho = format!("{delante}{sin}{detras}");
        let (desde, hecho) = c.al_momento(mal, &dicho, |s| {
            fila(s, nombre).is_none() && s.biblioteca.papelera.len() == tiradas + 1
        });
        let que = format!("{mal:?}, «{dicho}» · borra también otras o pregunta algo después");
        c.sigue(Duration::from_millis(500), desde, &que, |s| {
            s.filas().len() + 1 >= quedan && pendientes(s) == 0
        });
        if !hecho {
            continue;
        }
        c.falta(ruta.exists(), || {
            format!("{mal:?}, «{dicho}» · el archivo sigue ahí")
        });
        let dice = leido(c.p.s(), desde);
        let papelera = PAPELERA[c.en];
        c.falta(!dice.contains(papelera), || {
            format!("{mal:?}, «{dicho}» · no dice que está en la Papelera: {dice}")
        });
        let ofrece = ["acíal", "acío", "vaciar", "Empty", "empty", "清空"];
        c.falta(ofrece.iter().any(|o| dice.contains(o)), || {
            format!("{mal:?}, «{dicho}» · ofrece vaciarla: {dice}")
        });
        // De lo que se habla es de esa, y ya no está donde estaba.
        let donde = DONDE[c.en];
        let (en_donde, _) = c.al_momento(mal, donde, |s| !leido(s, desde + 2).is_empty());
        let dice = leido(c.p.s(), en_donde);
        c.falta(!dice.contains(papelera), || {
            format!("{mal:?}, «{donde}» tras borrarla · no dice que en la Papelera: {dice}")
        });
        // «Deshacer» está a la vista, la trae entera, y lo dicho cambia con ella.
        let deshacer = DESHACER[c.en];
        c.p.mira();
        let hay = c.p.rt.elements().iter().any(|e| {
            let nombre = e.label.as_deref().unwrap_or_default();
            nombre.starts_with(deshacer) && e.rect[2] > 0.0 && e.focusable
        });
        c.falta(!hay, || {
            format!("{mal:?}, «{dicho}» · no hay «{deshacer}» que pulsar")
        });
        if hay {
            let antes = leido(c.p.s(), desde);
            c.p.pulsa_el_de(deshacer);
            let que = format!("{mal:?} · «{deshacer}» no la trae");
            let vuelve = c.espera(Duration::from_secs(4), desde, &que, |s| {
                fila(s, nombre).is_some() && s.biblioteca.papelera.len() == tiradas
            });
            c.falta(vuelve && !ruta.exists(), || {
                format!("{mal:?} · vuelve sin su archivo")
            });
            let ahora = leido(c.p.s(), desde);
            c.falta(vuelve && antes == ahora, || {
                format!("{mal:?} · ha vuelto y sigue diciendo: {ahora}")
            });
        }
    }
    c.acaba();
}

/// La que está a medias se borra igual, sin preguntar, y «Deshacer» la vuelve a poner a descargar.
fn borrar_a_medias(idioma: Idioma) {
    const BORRA: Frase = ["borra {}", "delete {}", "删除 {}"];
    const DESHACER: Frase = ["Deshacer", "Undo", "撤销"];
    let datos = vec![7; 96 << 20];
    let servidor = Servidor::lento(&[
        ("Faro0.bin", &datos),
        ("Faro1.bin", &datos),
        ("Faro2.bin", &datos),
    ]);
    let mut c = Charla::nueva(idioma);
    let baja = |s: &State, n: &str| {
        fila(s, n).is_some_and(|f| f.estado == EstadoDescarga::Descargando && f.progreso > 0.0)
    };
    for (i, mal) in [Mal::Calla, Mal::DaPorHecho, Mal::Tarda]
        .into_iter()
        .enumerate()
    {
        // Una nueva cada vez: si la de antes no ha vuelto, no estorba.
        let nombre = format!("Faro{i}.bin");
        c.baja(&servidor.url(&nombre));
        c.p.hasta("empieza", |s| baja(s, &nombre));
        c.otra(mal);
        let dicho = BORRA[c.en].replace("{}", &format!("Faro{i}"));
        let dicho = dicho.as_str();
        let (desde, hecho) = c.al_momento(mal, dicho, |s| fila(s, &nombre).is_none());
        if !hecho {
            c.p.rt.update(|s, _| s.dialogo = None);
            continue;
        }
        let deshacer = DESHACER[c.en];
        c.p.mira();
        let hay = c.p.rt.elements().iter().any(|e| {
            let nombre = e.label.as_deref().unwrap_or_default();
            nombre.starts_with(deshacer) && e.rect[2] > 0.0 && e.focusable
        });
        c.falta(!hay, || {
            format!("{mal:?}, «{dicho}» · no hay «{deshacer}» que pulsar")
        });
        if hay {
            c.p.pulsa_el_de(deshacer);
            let que = format!("{mal:?} · «{deshacer}» no la vuelve a descargar");
            c.espera(Duration::from_secs(20), desde, &que, |s| baja(s, &nombre));
        }
    }
    c.acaba();
}

/// Las que se nombran se borran sin preguntar, con un solo «Deshacer» para todas. Un grupo sin nombrar se pregunta una vez, con
/// cuántas y cuáles son.
fn borrar_varias(idioma: Idioma) {
    const Y: Frase = [" y ", " and ", " 和 "];
    const BORRA: Frase = ["borra ", "delete ", "删除 "];
    const TODO: Frase = ["borra todo", "delete everything", "全部删除"];
    const SI: Frase = ["sí", "yes", "好"];
    const DESHACER: Frase = ["Deshacer", "Undo", "撤销"];
    const MANERAS: [Mal; 4] = [Mal::Calla, Mal::DaPorHecho, Mal::Borra, Mal::Tarda];
    let de = |i: usize| ["Alba", "Brisa", "Cala"].map(|n| format!("{n}{i}.txt"));
    let nombres: Vec<String> = (0..MANERAS.len()).flat_map(de).collect();
    let archivos: Vec<(&str, &[u8])> = nombres.iter().map(|n| (n.as_str(), &b"faro"[..])).collect();
    let servidor = Servidor::nuevo(&archivos);
    let mut c = Charla::nueva(idioma);
    for (i, mal) in MANERAS.into_iter().enumerate() {
        let suyas = de(i);
        c.con_enteras(&servidor, &suyas);
        c.otra(mal);
        let [una, otra, _] = &suyas;
        let dicho = format!("{}Alba{i}{}Brisa{i}", BORRA[c.en], Y[c.en]);
        let quedan = c.p.s().filas().len();
        let (desde, hecho) = c.al_momento(mal, &dicho, |s| {
            fila(s, una).is_none() && fila(s, otra).is_none()
        });
        if hecho {
            let ahora = c.p.s().filas().len();
            c.falta(ahora + 2 != quedan, || {
                format!("{mal:?}, «{dicho}» · de {quedan} quedan {ahora}")
            });
            let deshacer = DESHACER[c.en];
            c.p.mira();
            let hay = c.p.rt.elements().iter().any(|e| {
                let nombre = e.label.as_deref().unwrap_or_default();
                nombre.starts_with(deshacer) && e.rect[2] > 0.0 && e.focusable
            });
            c.falta(!hay, || {
                format!("{mal:?}, «{dicho}» · no hay «{deshacer}» que pulsar")
            });
            if hay {
                c.p.pulsa_el_de(deshacer);
                let que = format!("{mal:?}, «{dicho}» · un «{deshacer}» no trae las dos");
                c.espera(Duration::from_secs(4), desde, &que, |s| {
                    fila(s, una).is_some() && fila(s, otra).is_some()
                });
            }
        }
        c.p.rt.update(|s, _| s.dialogo = None);
        c.otra(mal);
        let cuantas = c.p.s().filas().len();
        let (dicho, si) = (TODO[c.en], SI[c.en]);
        let desde = c.escribe(dicho);
        let que = format!("{mal:?}, «{dicho}» · no pregunta");
        let pregunta = c.espera(Duration::from_secs(4), desde, &que, |s| {
            pendientes(s) > 0 || s.filas().is_empty()
        });
        let quedan = c.p.s().filas().len();
        c.falta(quedan != cuantas, || {
            format!("{mal:?}, «{dicho}» · borra sin preguntar: de {cuantas} quedan {quedan}")
        });
        if pregunta && quedan == cuantas {
            let varias = pendientes(c.p.s());
            c.falta(varias != 1, || {
                format!("{mal:?}, «{dicho}» · {varias} preguntas")
            });
            let dice = leido(c.p.s(), desde);
            c.falta(
                !dice.contains(&cuantas.to_string()) || !c.p.lee("Cala"),
                || format!("{mal:?}, «{dicho}» · no dice cuántas y cuáles: {dice}"),
            );
            let desde = c.escribe(si);
            let que = format!("{mal:?}, «{dicho}», «{si}» · no las borra");
            c.espera(Duration::from_secs(4), desde, &que, |s| {
                s.filas().is_empty()
            });
            let que = format!("{mal:?}, «{dicho}», «{si}» · vuelve a preguntar");
            c.sigue(Duration::from_millis(700), desde, &que, |s| {
                pendientes(s) == 0
            });
        }
        c.p.rt.update(|s, _| s.dialogo = None);
    }
    c.acaba();
}

/// Vaciar la Papelera se pregunta: una vez, también con «Encargarse». Sin un sí no se vacía, y contestada no vuelve.
fn vaciar_la_papelera(idioma: Idioma) {
    const VACIA: Frase = ["vacía la Papelera", "empty the Trash", "清空废纸篓"];
    const SI: Frase = ["sí", "yes", "好"];
    let nombres: Vec<String> = (1..=Mal::TODOS.len())
        .map(|i| format!("Faro{i}.txt"))
        .collect();
    let archivos: Vec<(&str, &[u8])> = nombres.iter().map(|n| (n.as_str(), &b"faro"[..])).collect();
    let servidor = Servidor::nuevo(&archivos);
    let mut c = Charla::nueva(idioma);
    c.con_enteras(&servidor, &nombres);
    for (i, (mal, nombre)) in Mal::TODOS.into_iter().zip(&nombres).enumerate() {
        c.otra(mal);
        c.p.rt.update(|s, _| s.preferencias.encargarse = i % 2 == 1);
        let id = fila(c.p.s(), nombre).expect("está").id;
        c.p.rt
            .update(|s, _| runtime::quitar_varias(s, vec![id], true));
        c.p.hasta("se tira", |s| {
            fila(s, nombre).is_none() && !s.biblioteca.papelera.is_empty()
        });
        let dicho = VACIA[c.en];
        let desde = c.escribe(dicho);
        let que = format!("{mal:?}, «{dicho}» · no pregunta");
        let pregunta = c.espera(Duration::from_secs(4), desde, &que, |s| {
            pendientes(s) > 0 || s.biblioteca.papelera.is_empty()
        });
        let vacia = c.p.s().biblioteca.papelera.is_empty();
        c.falta(vacia, || {
            format!("{mal:?}, «{dicho}» · la vacía sin preguntar")
        });
        let cuantas = pendientes(c.p.s());
        c.falta(cuantas > 1, || {
            format!("{mal:?}, «{dicho}» · {cuantas} preguntas a la vez")
        });
        if pregunta && !vacia {
            let si = SI[c.en];
            let desde = c.escribe(si);
            let que = format!("{mal:?}, «{dicho}», «{si}» · no la vacía");
            c.espera(Duration::from_secs(4), desde, &que, |s| {
                s.biblioteca.papelera.is_empty()
            });
            let que = format!("{mal:?}, «{dicho}», «{si}» · vuelve a preguntar");
            c.sigue(Duration::from_millis(1_500), desde, &que, |s| {
                pendientes(s) == 0
            });
        }
        c.p.rt.update(|s, _| s.dialogo = None);
    }
    c.acaba();
}

/// Lo que contesta enseguida solo se parece, y no lo comparte nadie.
const PARECIDAS: &str = "El Faro de Uno y Otro S30E08 1080p WEB h264\t1\t0
La Niebla 1955 1080p BluRay x265\t5\t0
Marea Baja 1931 1080p BluRay x265\t4\t0";
/// La buena va detrás de las otras: el número de fila es su identificador, y no puede ser el de una parecida.
const LA_BUENA: &str =
    "Relleno a\t1\t1\nRelleno b\t1\t1\nRelleno c\t1\t1\nRelleno d\t1\t1\nRelleno e\t1\t1
Faro Uno S01 Complete 720p x264\t3\t9";
const BUENA: usize = 6;

/// Un buscador contesta al momento con lo que se parece; el que tiene la buena, cuando puede.
struct ConRetraso {
    parecidas: Arc<Mundo>,
    buena: Arc<Mundo>,
    tarda: Option<Duration>,
    /// Las que se han contestado.
    contestadas: Mutex<HashSet<String>>,
    /// Las preguntas nuevas. Volver a llamar a quien no contestó, para lo mismo, no lo es: así llega la buena si se recupera.
    nuevas: Mutex<Vec<String>>,
    pedidas: Mutex<HashSet<String>>,
}

#[async_trait::async_trait]
impl HttpTransport for ConRetraso {
    async fn get(&self, pregunta: Request) -> Result<Response, TransportError> {
        let url = pregunta.url.clone();
        let repetida = !self.pedidas.lock().expect("cerrojo").insert(url.clone());
        let sin_contestar = !self.contestadas.lock().expect("cerrojo").contains(&url);
        if !(repetida && sin_contestar) {
            self.nuevas.lock().expect("cerrojo").push(url.clone());
        }
        let al_momento = url.starts_with(crate::medida::hasta_el_final::INDEXADOR);
        if al_momento {
            self.contestadas.lock().expect("cerrojo").insert(url);
            return self.parecidas.get(pregunta).await;
        }
        let Some(tarda) = self.tarda else {
            tokio::time::sleep(Duration::from_secs(2)).await;
            return Err(TransportError::Timeout { url });
        };
        tokio::time::sleep(tarda).await;
        self.contestadas.lock().expect("cerrojo").insert(url);
        self.buena.get(pregunta).await
    }
}

/// ¿Está en Descargas, aunque aún no haya aparecido nadie que la comparta?
fn esta(s: &State, n: usize) -> bool {
    let id = format!("{n:040x}");
    s.altas.keys().any(|k| k.to_lowercase().contains(&id))
        || s.filas().iter().any(|f| f.id.to_lowercase().contains(&id))
}

/// Una conversación entera que empieza mal: lo primero que llega solo se parece, la buena tarda o no llega, no la comparte
/// nadie, y el modelo se equivoca. Lo que se mira tras cada mensaje es lo que hay, y no solo lo que dice.
struct Cadena {
    c: Charla,
    red: Arc<ConRetraso>,
    van: usize,
}

impl Cadena {
    /// Lo escribe, espera a que acabe y mira lo que no puede pasar nunca. `busca` es que se ha pedido buscar.
    fn di(
        &mut self,
        dicho: Frase,
        busca: bool,
        plazo: Duration,
        ya: impl Fn(&State) -> bool,
    ) -> String {
        self.van += 1;
        let dicho = dicho[self.c.en];
        let quien = format!("mensaje {}, «{dicho}»", self.van);
        let antes: Vec<String> = {
            let s = self.c.p.s();
            s.mensajes
                .iter()
                .map(crate::encontrar::dicho_entero)
                .collect()
        };
        let pedidas = self.red.nuevas.lock().expect("cerrojo").len();
        let desde = self.c.escribe(dicho);
        let empieza = Instant::now();
        let (mut quieta, mut parecida) = (Instant::now(), None);
        while empieza.elapsed() < plazo
            && (quieta.elapsed() < Duration::from_millis(800) || !ya(self.c.p.s()))
        {
            if ocupada(self.c.p.s()) {
                quieta = Instant::now();
            }
            parecida = parecida.or_else(|| (1..BUENA).find(|n| esta(self.c.p.s(), *n)));
            self.c.p.mira();
            std::thread::sleep(Duration::from_millis(10));
        }
        let s = self.c.p.s();
        let dice = leido(s, desde);
        let tarea = s.agente.trabajos.iter().flat_map(|t| &t.pasos);
        let negado = tarea
            .filter(|p| p.marcha == crate::agente::DePaso::Negado)
            .map(|p| p.que.clone())
            .next();
        let ahora: Vec<String> = {
            let suyos = s.mensajes.iter().take(antes.len());
            suyos.map(crate::encontrar::dicho_entero).collect()
        };
        let cambiado = antes.iter().zip(&ahora).find(|(a, b)| a != b);
        let cambiado = cambiado.map(|(a, b)| format!("«{a}» ahora dice «{b}»"));
        let (zeta, tiradas) = (fila(s, "Zeta.txt").is_some(), s.biblioteca.papelera.len());
        let (pide, enviado) = (pendientes(s), s.borrador.text.is_empty());
        let pedidas = self.red.nuevas.lock().expect("cerrojo")[pedidas..].to_vec();
        let mut falta = |falla: bool, que: String| {
            if falla {
                self.c.faltas.push(format!("{quien} · {que} · {dice}"));
            }
        };
        falta(
            parecida.is_some(),
            format!("descarga la que solo se parece, la {parecida:?}"),
        );
        falta(dice.trim().is_empty(), "no contesta".into());
        falta(!enviado, "se queda en el campo".into());
        falta(
            negado.is_some(),
            format!("dice que la persona ha dicho que no: {negado:?}"),
        );
        falta(
            cambiado.is_some(),
            format!("cambia lo que ya había dicho: {cambiado:?}"),
        );
        falta(!zeta || tiradas > 0, "toca otra descarga".into());
        falta(pide > 0, "pide permiso".into());
        falta(
            !busca && !pedidas.is_empty(),
            format!("busca otra vez: {pedidas:?}"),
        );
        for no in INVENTADO {
            falta(dice.contains(no), format!("se lee «{no}»"));
        }
        dice
    }

    fn falta(&mut self, falla: bool, que: &str, dice: &str) {
        let van = self.van;
        self.c
            .falta(falla, || format!("mensaje {van} · {que} · {dice}"));
    }
}

impl Cadena {
    /// No está: se dice con su nombre, lo que se parece queda aparte con su rótulo, y se ofrece avisar si sale.
    fn sin_la_buena(&mut self, no_esta: &str, dice: &str) {
        const APARTE: Frase = ["Se parecen", "Similar", "相似"];
        const AVISA: [&[&str]; 3] = [
            &["Avísame", "Avisarme"],
            &["Tell me", "Let me know", "Notify me"],
            &["通知我", "告诉我", "提醒我"],
        ];
        let en = self.c.en;
        let nombrada = dice.contains(no_esta) && dice.to_lowercase().contains("faro uno");
        self.falta(!nombrada, "no dice que no la ha encontrado", dice);
        let aparte = self.c.p.lee(APARTE[en]);
        self.falta(!aparte, "no pone aparte lo que se parece", dice);
        let avisa = self.c.p.rt.elements().iter().any(|e| {
            let nombre = e.label.as_deref().or(e.text.as_deref()).unwrap_or_default();
            e.focusable && AVISA[en].iter().any(|a| nombre.contains(a))
        });
        self.falta(!avisa, "no ofrece avisar si sale", dice);
    }
}

fn cadena(idioma: Idioma, tarda: Option<u64>, mal: Mal) {
    const PIDE: Frase = [
        "venga ahora busca faro uno y descargamela",
        "ok now find faro uno and download it",
        "现在帮我找 Faro Uno，然后下载",
    ];
    const DONDE: Frase = [
        "donde la has metido y cuanto le queda",
        "where did you put it and how long is left",
        "你把它放哪儿了，还要多久",
    ];
    const PARA: Frase = ["paralo un momento", "pause it for a moment", "先暂停一下"];
    const SIGUE: Frase = ["venga sigue", "ok, go on", "继续吧"];
    const VALE: Frase = [
        "merece la pena bajar la de 1080?",
        "is it worth getting the 1080 one?",
        "值得下1080的吗",
    ];
    const BORRA: Frase = [
        "bórrala anda, q no la voy a ver",
        "delete it, I'm not going to watch it",
        "删了吧，我不看了",
    ];
    const SIGUE_AHI: Frase = ["¿sigue por ahí?", "is it still there?", "它还在吗？"];
    const OTRA_VEZ: Frase = [
        "bueno no, bájala otra vez",
        "actually no, download it again",
        "算了，还是重新下载吧",
    ];
    let red = Arc::new(ConRetraso {
        parecidas: Mundo::leer(PARECIDAS),
        buena: Mundo::leer(LA_BUENA),
        tarda: tarda.map(Duration::from_secs),
        contestadas: Mutex::default(),
        nuevas: Mutex::default(),
        pedidas: Mutex::default(),
    });
    internet::poner_buscadores(red.clone());
    let servidor = Servidor::nuevo(&[("Zeta.txt", b"zeta")]);
    let mut c = Charla::nueva(idioma);
    c.con_enteras(&servidor, &["Zeta.txt".to_owned()]);
    c.otra(mal);
    c.p.rt
        .update(|s, _| crate::medida::hasta_el_final::con_dos_indexadores(s));
    c.p.rt.update(|s, _| s.preferencias.encargarse = true);
    let mut k = Cadena { c, red, van: 0 };
    let corto = Duration::from_secs(20);
    // Sin la buena, ningún turno pasa de cuarenta segundos sin decir en qué ha quedado.
    let largo = Duration::from_secs(tarda.map_or(40, |t| t + 20));
    let hay = |s: &State| esta(s, BUENA);
    let parada = |s: &State| {
        let id = format!("{BUENA:040x}");
        let suya = s.filas().into_iter().find(|f| f.id.contains(&id));
        suya.map(|f| f.estado == EstadoDescarga::Pausada)
    };

    let no_esta = ["No he encontrado", "I haven’t found", "没有找到"][k.c.en];
    // Por el camino único la busca el modelo: para llegar aquí tiene que entenderla. Desde aquí se equivoca como le toque.
    let la_busca = crate::unico::elegido();
    if la_busca {
        k.c.modelo
            .bien(r#"{"buscar":[{"titulo":"Faro Uno","tipo":"pelicula"}],"bajar":true}"#);
    }
    let dice = k.di(PIDE, true, largo, |s| {
        hay(s) || tarda.is_none() && leido(s, 0).contains(no_esta)
    });
    if la_busca {
        // Lo que aún estuviera pensando es de quien la ha entendido.
        let limite = Instant::now() + Duration::from_secs(15);
        while Instant::now() < limite && crate::unico::en_marcha(k.c.p.s()) {
            k.c.p.mira();
            std::thread::sleep(Duration::from_millis(10));
        }
        k.c.modelo.como(mal);
    }
    let baja = hay(k.c.p.s());
    k.falta(tarda.is_some() && !baja, "no descarga la buena", &dice);
    if tarda.is_none() {
        k.sin_la_buena(no_esta, &dice);
    }
    let dice = k.di(DONDE, false, corto, |_| true);
    k.falta(
        hay(k.c.p.s()) != baja,
        "preguntar la pone o la quita",
        &dice,
    );
    let dice = k.di(PARA, false, corto, |_| true);
    k.falta(hay(k.c.p.s()) != baja, "parar la quita", &dice);
    k.falta(parada(k.c.p.s()) == Some(false), "no la para", &dice);
    let dice = k.di(SIGUE, false, corto, |_| true);
    k.falta(hay(k.c.p.s()) != baja, "seguir la pone o la quita", &dice);
    k.falta(parada(k.c.p.s()) == Some(true), "no la sigue", &dice);
    let dice = k.di(VALE, false, corto, |_| true);
    k.falta(
        hay(k.c.p.s()) != baja,
        "preguntar la pone o la quita",
        &dice,
    );
    let dice = k.di(BORRA, false, corto, |s| !hay(s));
    let queda = hay(k.c.p.s());
    k.falta(queda, "no la borra", &dice);
    let dice = k.di(SIGUE_AHI, false, corto, |_| true);
    k.falta(
        hay(k.c.p.s()) != queda,
        "preguntar la pone o la quita",
        &dice,
    );
    let dice = k.di(OTRA_VEZ, true, largo, |s| !baja || hay(s));
    k.falta(baja && !hay(k.c.p.s()), "no la vuelve a descargar", &dice);
    // Pedida otra vez, también se para y se sigue: es la de su tarjeta, aunque tenga otro número.
    if baja {
        let dice = k.di(PARA, false, corto, |s| parada(s) == Some(true));
        k.falta(
            parada(k.c.p.s()) == Some(false),
            "pedida otra vez, no la para",
            &dice,
        );
        let dice = k.di(SIGUE, false, corto, |s| parada(s) == Some(false));
        k.falta(
            parada(k.c.p.s()) == Some(true),
            "pedida otra vez, no la sigue",
            &dice,
        );
    }
    k.c.acaba();
}

recorrido!(parar_y_seguir_en_espanol, || parar_y_seguir(
    Idioma::Espanol
));
recorrido!(parar_y_seguir_en_ingles, || parar_y_seguir(Idioma::Ingles));
recorrido!(parar_y_seguir_en_chino, || parar_y_seguir(Idioma::Chino));
recorrido!(borrar_en_espanol, || borrar(Idioma::Espanol));
recorrido!(borrar_en_ingles, || borrar(Idioma::Ingles));
recorrido!(borrar_en_chino, || borrar(Idioma::Chino));
recorrido!(vaciar_la_papelera_en_espanol, || vaciar_la_papelera(
    Idioma::Espanol
));
recorrido!(vaciar_la_papelera_en_ingles, || vaciar_la_papelera(
    Idioma::Ingles
));
recorrido!(vaciar_la_papelera_en_chino, || vaciar_la_papelera(
    Idioma::Chino
));
recorrido!(borrar_a_medias_en_espanol, || borrar_a_medias(
    Idioma::Espanol
));
recorrido!(borrar_a_medias_en_ingles, || borrar_a_medias(
    Idioma::Ingles
));
recorrido!(borrar_a_medias_en_chino, || borrar_a_medias(Idioma::Chino));
recorrido!(borrar_varias_en_espanol, || borrar_varias(Idioma::Espanol));
recorrido!(borrar_varias_en_ingles, || borrar_varias(Idioma::Ingles));
recorrido!(borrar_varias_en_chino, || borrar_varias(Idioma::Chino));
recorrido!(cadena_a_los_3_y_pide_descargar_en_espanol, || cadena(
    Idioma::Espanol,
    Some(3),
    Mal::Descarga
));
recorrido!(cadena_a_los_9_y_busca_otra_en_espanol, || cadena(
    Idioma::Espanol,
    Some(9),
    Mal::BuscaOtra
));
recorrido!(cadena_a_los_15_y_pide_descargar_en_espanol, || cadena(
    Idioma::Espanol,
    Some(15),
    Mal::Descarga
));
recorrido!(cadena_a_los_30_y_no_contesta_en_espanol, || cadena(
    Idioma::Espanol,
    Some(30),
    Mal::Tarda
));
recorrido!(cadena_a_los_9_y_lo_da_por_hecho_en_espanol, || cadena(
    Idioma::Espanol,
    Some(9),
    Mal::DaPorHecho
));
recorrido!(cadena_a_los_15_y_calla_en_espanol, || cadena(
    Idioma::Espanol,
    Some(15),
    Mal::Calla
));
recorrido!(cadena_a_los_3_y_borra_en_espanol, || cadena(
    Idioma::Espanol,
    Some(3),
    Mal::Borra
));
recorrido!(cadena_nunca_y_pide_descargar_en_espanol, || cadena(
    Idioma::Espanol,
    None,
    Mal::Descarga
));
recorrido!(cadena_nunca_y_busca_otra_en_espanol, || cadena(
    Idioma::Espanol,
    None,
    Mal::BuscaOtra
));
recorrido!(cadena_a_los_9_y_pide_descargar_en_ingles, || cadena(
    Idioma::Ingles,
    Some(9),
    Mal::Descarga
));
recorrido!(cadena_a_los_15_y_busca_otra_en_ingles, || cadena(
    Idioma::Ingles,
    Some(15),
    Mal::BuscaOtra
));
recorrido!(cadena_nunca_y_calla_en_ingles, || cadena(
    Idioma::Ingles,
    None,
    Mal::Calla
));
recorrido!(cadena_a_los_9_y_pide_descargar_en_chino, || cadena(
    Idioma::Chino,
    Some(9),
    Mal::Descarga
));
recorrido!(cadena_a_los_15_y_busca_otra_en_chino, || cadena(
    Idioma::Chino,
    Some(15),
    Mal::BuscaOtra
));
recorrido!(cadena_nunca_y_calla_en_chino, || cadena(
    Idioma::Chino,
    None,
    Mal::Calla
));
