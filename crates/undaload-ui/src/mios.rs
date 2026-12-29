//! Seguir aquí lo que se dejó a medias en otro Mac de la persona, y al revés.
//!
//! Lo de cada Mac se guarda aparte en la base. Aquí se elige cuál vale y, mientras valga lo de otro, ocupa en la memoria el
//! sitio de lo de aquí: así lo ven igual la portada, la Biblioteca y el reproductor. En la base no se toca: en cuanto se
//! sigue viendo, el punto nuevo ya es de este Mac.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use undaload_casa::vecindad::{Conocido, Vecindad};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::mios::{AProposito, Archivo, Punto, Sitio, elegir};
use undaload_engines::store::{Contado, De, Mirada, Store};
use undaload_sources::rank;

use crate::casa;
use crate::continuar::{self, MINIMO};
use crate::reproduccion::Clase;
use crate::runtime::Evento;
use crate::state::State;

/// Mientras se ve algo, cada cuánto se cuenta como mucho. Al pausar o al cerrar, en el acto.
const ENTRE_AVISOS: Duration = Duration::from_secs(60);

/// Lo que ha llegado de un aparato.
#[derive(Clone, Debug)]
struct Llegado {
    aparato: String,
    punto: Punto,
    /// Cuándo llegó, en segundos Unix y con el reloj de aquí.
    cuando: i64,
}

/// Lo de otro Mac, puesto en el sitio de lo de aquí.
#[derive(Clone, Debug, PartialEq)]
struct Puesto {
    aparato: String,
    parte: Option<String>,
    segundo: f64,
    duracion: Option<f64>,
    acabado: bool,
    /// Por dónde se iba aquí, si ninguno de los dos sabía del otro.
    aqui: Option<f64>,
    /// Lo que había en su sitio.
    antes: Option<Mirada>,
}

#[derive(Debug, Default)]
pub(crate) struct LosMios {
    llegado: HashMap<String, Vec<Llegado>>,
    /// De cada obra, hasta qué número de cada aparato se conocía aquí.
    sabido: HashMap<String, BTreeMap<String, u64>>,
    /// Lo último que se contó de aquí.
    mia: HashMap<String, Punto>,
    puestos: HashMap<String, Puesto>,
    avisado: Option<Instant>,
}

/// Se va a abrir algo por donde se iba en otro Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct DeOtro {
    /// Cómo se llama ese Mac.
    pub nombre: String,
    pub segundo: f64,
    /// Lo que dura allí. Si aquí dura otra cosa es otro montaje, y el segundo no vale.
    pub(crate) duracion: Option<f64>,
    /// Por dónde se iba aquí, para poder volver.
    pub aqui: Option<f64>,
    /// Ya se ha comprobado que dura lo mismo.
    pub(crate) comprobado: bool,
}

/// Duran lo mismo, y no es otro montaje.
fn cuadra(una: f64, otra: f64) -> bool {
    (una - otra).abs() <= (una * 0.01).min(30.0)
}

impl DeOtro {
    pub(crate) fn cuadra_con(&self, dura: f64) -> bool {
        self.duracion.is_some_and(|d| cuadra(d, dura))
    }
}

fn los_que_son(s: &State) -> impl Iterator<Item = &Conocido> {
    let todos = s.casa.recuerdo.conocidos.iter();
    todos.filter(|c| c.mio && c.comprobado)
}

/// La persona ha dicho que alguno de los otros es suyo.
pub(crate) fn hay_alguno(s: &State) -> bool {
    los_que_son(s).next().is_some()
}

/// Va el que abarca más adelante. De dos que no se puedan comparar, da igual cuál.
fn partes(una: &str, otra: &str) -> Ordering {
    match (continuar::leer_parte(una), continuar::leer_parte(otra)) {
        (Some(una), Some(otra)) => una.cmp(&otra),
        _ => Ordering::Equal,
    }
}

/// Lo que se cuenta de una obra; nada de lo que no debe salir o no se reconocería en otro Mac.
fn punto_de(s: &State, m: &Mirada, empezado: bool) -> Option<Punto> {
    if m.adulta || !continuar::se_reconoce(&m.obra) || rank::insinua_adultos(&m.obra) {
        return None;
    }
    let identidad = continuar::identificar(Path::new(&m.ruta));
    if identidad.insinua() {
        return None;
    }
    let acabado = continuar::acabada(m);
    Some(Punto {
        // Se lo pone la base.
        numero: 0,
        obra: m.obra.clone(),
        parte: identidad.parte.map(continuar::escribir_parte),
        sitio: Sitio::Segundo(m.segundo),
        archivo: Archivo {
            // Lo marcado a mano sin abrirlo lleva un segundo.
            duracion: m.duracion.filter(|d| *d > 1.0),
            ..Archivo::default()
        },
        a_proposito: if acabado {
            Some(AProposito::Acabado)
        } else {
            empezado.then_some(AProposito::Empezado)
        },
        sabe: s
            .continuar
            .mios
            .sabido
            .get(&m.obra)
            .cloned()
            .unwrap_or_default(),
    })
}

/// Lo que hay que contar, para apuntarlo en la base detrás de lo que se está guardando.
#[derive(Default)]
pub(crate) struct Envio {
    puntos: Vec<Punto>,
    calla: Vec<String>,
    avisa: Option<Vecindad>,
}

impl Envio {
    /// En el hilo que escribe en la base.
    pub(crate) fn apuntar(self, almacen: &Store) {
        if self.puntos.is_empty() && self.calla.is_empty() {
            return;
        }
        for obra in &self.calla {
            let _ = almacen.callar_a_los_mios(obra).ha_fallado("los míos");
        }
        let _ = almacen
            .contar_a_los_mios(De::Miradas, self.puntos)
            .ha_fallado("los míos");
        if let Some(vecindad) = self.avisa {
            vecindad.hay_que_contar();
        }
    }
}

/// Esto se ha visto aquí: desde ahora es lo que vale, y lo que se sabía de los otros queda atrás. Con `ya`, se cuenta en
/// cuanto se apunte; si no, cuando toque.
pub(crate) fn envio(s: &mut State, miradas: &[Mirada], empezado: bool, ya: bool) -> Envio {
    for m in miradas {
        al_apuntar(s, &m.obra);
    }
    if miradas.is_empty() || !hay_alguno(s) {
        return Envio::default();
    }
    let (mut puntos, mut calla) = (Vec::new(), Vec::new());
    for m in miradas {
        match punto_de(s, m, empezado) {
            Some(punto) => puntos.push(punto),
            // Si se contó antes de saber que era de Adultos, que lo olviden.
            None => calla.push(m.obra.clone()),
        }
    }
    let avisado = &mut s.continuar.mios.avisado;
    let toca = ya || avisado.is_none_or(|a| a.elapsed() >= ENTRE_AVISOS);
    if toca {
        *avisado = Some(Instant::now());
    }
    Envio {
        puntos,
        calla,
        avisa: s.casa.vecindad.clone().filter(|_| toca),
    }
}

/// Lo que hay de esa obra es lo de aquí, y se conocía lo que habían contado los otros.
pub(crate) fn al_apuntar(s: &mut State, obra: &str) {
    let mios = &mut s.continuar.mios;
    mios.puestos.remove(obra);
    let Some(llegado) = mios.llegado.get(obra) else {
        return;
    };
    let sabido = mios.sabido.entry(obra.to_owned()).or_default();
    for l in llegado {
        let hasta = sabido.entry(l.aparato.clone()).or_default();
        *hasta = l.punto.numero.max(*hasta);
    }
}

/// Se marca como no vista: también se cuenta, o volvería desde los otros.
pub(crate) fn al_olvidar(s: &mut State, obra: &str) -> Envio {
    let antes = s.continuar.miradas.get(obra).cloned();
    let sin_ver = antes.map(|m| Mirada { segundo: 0.0, ..m });
    envio(s, sin_ver.as_slice(), false, true)
}

/// Se ha sabido que una descarga es de Adultos: lo suyo que ya se hubiera contado, que lo olviden.
pub(crate) fn callar_la_descarga(s: &State, id: &str) {
    let miradas = s.continuar.miradas.values();
    let suyas = miradas.filter(|m| m.descarga.as_deref() == Some(id));
    callar_obras(s, suyas.map(|m| m.obra.clone()).collect());
}

/// Lo mismo de unos archivos.
pub(crate) fn callar(s: &State, rutas: &[PathBuf]) {
    let obras = rutas.iter().map(|r| continuar::identificar(r).obra(""));
    callar_obras(s, obras.filter(|o| continuar::se_reconoce(o)).collect());
}

fn callar_obras(s: &State, calla: Vec<String>) {
    if calla.is_empty() || !hay_alguno(s) {
        return;
    }
    let envio = Envio {
        calla,
        avisa: s.casa.vecindad.clone(),
        ..Envio::default()
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || envio.apuntar(&almacen));
}

/// Uno pasa a ser suyo: se le cuenta por dónde va todo lo que puede salir.
pub(crate) fn contar_todo(s: &mut State) {
    devolver(s);
    let todas = s.continuar.miradas.values();
    let puntos: Vec<Punto> = todas.filter_map(|m| punto_de(s, m, false)).collect();
    s.continuar.sucia = true;
    let envio = Envio {
        puntos,
        calla: Vec::new(),
        avisa: s.casa.vecindad.clone(),
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || envio.apuntar(&almacen));
}

/// Vuelve a leer lo que han contado los otros. En fila, para no leer antes de que se escriba lo último de aquí.
pub(crate) fn leer(s: &State) {
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno
        .en_fila(move || match almacen.contado_por_los_mios() {
            Ok(contado) => {
                let contado = casa::Suceso::DeLosMios(Box::new(contado));
                buzon.enviar(Evento::DeCasa(contado));
            }
            Err(e) => undaload_sistema::diario::anotar("los míos", e),
        });
}

pub(crate) fn recibir(s: &mut State, contado: Contado) {
    let mios = &mut s.continuar.mios;
    mios.llegado.clear();
    for (aparato, punto, cuando) in contado.llegado {
        let suyos = mios.llegado.entry(punto.obra.clone()).or_default();
        suyos.push(Llegado {
            aparato,
            punto,
            cuando,
        });
    }
    // Lo que se ha apuntado mientras se leía aún no estaba ahí: se queda con lo mayor.
    for (obra, aparato, numero) in contado.sabido {
        let hasta = mios.sabido.entry(obra).or_default();
        let hasta = hasta.entry(aparato).or_default();
        *hasta = numero.max(*hasta);
    }
    let mia = contado.mia.into_iter().map(|p| (p.obra.clone(), p));
    mios.mia = mia.collect();
    poner(s);
}

/// Pone lo de aquí donde esté lo de otro.
pub(crate) fn devolver(s: &mut State) {
    for (obra, puesto) in std::mem::take(&mut s.continuar.mios.puestos) {
        match puesto.antes {
            Some(m) => s.continuar.miradas.insert(obra, m),
            None => s.continuar.miradas.remove(&obra),
        };
    }
}

/// Lo de aquí, como si lo contara este Mac.
fn lo_de_aqui(mios: &LosMios, obra: &str, mirada: Option<&Mirada>) -> Option<Punto> {
    let contada = mios.mia.get(obra);
    let sabe = mios.sabido.get(obra).cloned().unwrap_or_default();
    let Some(m) = mirada else {
        // Se marcó como no vista: vale mientras los otros no cuenten nada nuevo.
        return (!sabe.is_empty()).then(|| Punto {
            numero: contada.map_or(u64::MAX, |p| p.numero),
            obra: obra.to_owned(),
            parte: None,
            sitio: Sitio::Segundo(0.0),
            archivo: Archivo::default(),
            a_proposito: None,
            sabe,
        });
    };
    let parte = continuar::identificar(Path::new(&m.ruta)).parte;
    let parte = parte.map(continuar::escribir_parte);
    let misma = contada.filter(|p| p.parte == parte);
    let igual =
        misma.is_some_and(|p| matches!(p.sitio, Sitio::Segundo(t) if (t - m.segundo).abs() < 1.0));
    Some(Punto {
        // Lo que no se ha contado no lo conoce nadie.
        numero: contada.filter(|_| igual).map_or(u64::MAX, |p| p.numero),
        obra: obra.to_owned(),
        parte,
        sitio: Sitio::Segundo(m.segundo),
        archivo: Archivo {
            duracion: m.duracion,
            ..Archivo::default()
        },
        a_proposito: if continuar::acabada(m) {
            Some(AProposito::Acabado)
        } else {
            misma
                .and_then(|p| p.a_proposito)
                .filter(|a| *a == AProposito::Empezado)
        },
        sabe,
    })
}

/// Elige en cada obra entre lo de aquí y lo de los otros, y pone lo de otro donde gane, si esa parte también está aquí.
pub(crate) fn poner(s: &mut State) {
    let antes = s.continuar.mios.puestos.clone();
    devolver(s);
    if hay_alguno(s) && !s.continuar.mios.llegado.is_empty() {
        let yo = s.casa.vecindad.as_ref().map(|v| v.huella().to_string());
        elegir_en_cada_una(s, &yo.unwrap_or_default());
    }
    if s.continuar.mios.puestos != antes {
        s.continuar.sucia = true;
        s.biblioteca.ensuciar();
    }
}

fn elegir_en_cada_una(s: &mut State, yo: &str) {
    let mios = &s.continuar.mios;
    let obras: HashSet<String> = mios.llegado.keys().cloned().collect();
    let mut copias: HashMap<String, Vec<continuar::Suya>> = HashMap::new();
    for copia in continuar::las_de(s, &obras) {
        copias.entry(copia.obra.clone()).or_default().push(copia);
    }
    let mut ganan = Vec::new();
    for (obra, llegado) in &mios.llegado {
        let Some(copias) = copias.get(obra) else {
            continue;
        };
        let local = s.continuar.miradas.get(obra);
        let aqui = lo_de_aqui(mios, obra, local);
        let mut hay: Vec<(&str, &Punto)> = Vec::new();
        hay.extend(aqui.as_ref().map(|p| (yo, p)));
        hay.extend(llegado.iter().map(|l| (l.aparato.as_str(), &l.punto)));
        let Some(elegido) = elegir(&hay, partes).filter(|e| e.de != yo) else {
            continue;
        };
        let suyo = llegado.iter().find(|l| l.aparato == elegido.de);
        let (Some(suyo), Sitio::Segundo(segundo)) = (suyo, &elegido.punto.sitio) else {
            continue;
        };
        let parte = &elegido.punto.parte;
        let Some(copia) = copias.iter().find(|c| c.parte == *parte && !c.reservada) else {
            continue;
        };
        let duracion = elegido.punto.archivo.duracion;
        let misma = aqui.as_ref().filter(|p| p.parte == *parte);
        let dura_aqui = misma.and_then(|p| p.archivo.duracion).filter(|d| *d > 1.0);
        let acabado = elegido.punto.a_proposito == Some(AProposito::Acabado);
        // De otro montaje vale que se acabó, y no el segundo. Sin saber lo que dura, tampoco.
        let otro_montaje = match (duracion, dura_aqui) {
            (Some(d), Some(aqui)) => !cuadra(d, aqui),
            (None, _) => true,
            (Some(_), None) => false,
        };
        if !acabado && otro_montaje {
            continue;
        }
        let vuelve = elegido.volver.filter(|(de, _)| *de == yo).and(misma);
        let vuelve = vuelve.and_then(|p| match p.sitio {
            Sitio::Segundo(t) if t >= MINIMO && p.a_proposito != Some(AProposito::Acabado) => {
                Some(t)
            }
            _ => None,
        });
        let entero = duracion.or(dura_aqui).unwrap_or(1.0);
        let mirada = Mirada {
            obra: obra.clone(),
            descarga: Some(copia.id.clone()),
            indice: copia.indice,
            ruta: copia.ruta.to_string_lossy().into_owned(),
            titulo: copia.titulo.clone(),
            segundo: if acabado { entero } else { *segundo },
            duracion: Some(entero),
            de_audio: Clase::de(&copia.ruta) == Some(Clase::Audio),
            adulta: false,
            cuando: local.map_or(0, |m| m.cuando).max(suyo.cuando),
            oculta: false,
        };
        let puesto = Puesto {
            aparato: suyo.aparato.clone(),
            parte: parte.clone(),
            segundo: *segundo,
            duracion,
            acabado,
            aqui: vuelve,
            antes: local.cloned(),
        };
        ganan.push((mirada, puesto));
    }
    for (mirada, puesto) in ganan {
        let obra = mirada.obra.clone();
        s.continuar.miradas.insert(obra.clone(), mirada);
        s.continuar.mios.puestos.insert(obra, puesto);
    }
}

/// Por dónde se iba en otro Mac con ese archivo, si es lo que vale.
pub(crate) fn de_otro(s: &State, id: &str, ruta: &Path) -> Option<DeOtro> {
    let identidad = continuar::identificar(ruta);
    let puesto = s.continuar.mios.puestos.get(&identidad.obra(id))?;
    if puesto.acabado || puesto.parte != identidad.parte.map(continuar::escribir_parte) {
        return None;
    }
    let mut suyos = los_que_son(s);
    Some(DeOtro {
        nombre: suyos.find(|c| c.huella == puesto.aparato)?.nombre.clone(),
        segundo: puesto.segundo,
        duracion: puesto.duracion,
        aqui: puesto.aqui,
        comprobado: false,
    })
}

#[cfg(test)]
mod pruebas;
