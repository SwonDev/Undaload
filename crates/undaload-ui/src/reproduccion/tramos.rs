//! Lo que se puede saltar de un episodio: la cabecera, el resumen y los créditos.
//!
//! Lo dicen los capítulos, si los trae con nombre. Si no, se compara cómo suena con otro episodio de la misma serie
//! que esté en el Mac: lo que los dos llevan igual es la sintonía. Se hace una vez y se recuerda.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::cabecera::{self, Comun};
use undaload_engines::componentes::Componente;
use undaload_engines::fallos::HaFallado as _;
use undaload_reproductor::{Capitulo, Orden};

use super::detras::Noticia;
use super::{Clase, Fase, SUYO, Viendo, como, ir_a, que_ver, ver_siguiente};
use crate::continuar;
use crate::formato;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que se ofrece al llegar, aunque no se toque nada. Después, solo con los controles a la vista.
const A_LA_VISTA: f64 = 10.0;
/// Con menos por delante no compensa saltar.
const CASI: f64 = 2.0;
/// Lo que tiene que quedar detrás de los créditos para que merezca la pena ir allí.
const DESPUES: f64 = 15.0;
/// Segundos que se dejan pasar antes de buscar: primero, que arranque.
const CALMA: f64 = 2.0;
/// Con cuántos episodios se prueba.
const INTENTOS: usize = 2;
/// Episodios de los que se recuerda.
const MAX_SABIDOS: usize = 2_000;
/// Con qué clave se guarda en la base.
const CLAVE: &str = "cabeceras";

/// Qué es un trozo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Que {
    /// Lo que pasó en los anteriores.
    Resumen,
    Cabecera,
    Creditos,
}

/// Un trozo que se puede saltar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tramo {
    pub que: Que,
    pub desde: f64,
    pub hasta: f64,
}

/// Lo que se sabe de lo que se ve.
#[derive(Debug, Default)]
pub struct Tramos {
    lista: Vec<Tramo>,
    /// Ya se ha mirado, o se está mirando.
    buscado: bool,
    /// En cuál estaba la última vez que se miró, y si se ofrecía.
    estaba: (Option<Que>, bool),
}

/// Lo que se recuerda de un episodio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sabido {
    cabecera: Option<(f64, f64)>,
    creditos: Option<(f64, f64)>,
    /// Con cuáles se ha comparado: con otro nuevo se vuelve a probar.
    con: Vec<String>,
}

/// Lo que se recuerda de todos.
pub type Sabidos = BTreeMap<String, Sabido>;

/// Un episodio con el que comparar: los sitios en los que puede estar.
type Otro = Vec<PathBuf>;

impl Tramos {
    /// Ya sabidos, para las escenas.
    pub(crate) fn sabidos(lista: Vec<Tramo>) -> Self {
        Self {
            lista,
            buscado: true,
            ..Self::default()
        }
    }

    fn poner(&mut self, sabido: &Sabido) {
        for (que, trozo) in [
            (Que::Cabecera, sabido.cabecera),
            (Que::Creditos, sabido.creditos),
        ] {
            // Lo que dicen los capítulos lo escribió quien hizo el archivo: manda.
            if let Some((desde, hasta)) = trozo
                && !self.lista.iter().any(|t| t.que == que)
            {
                self.lista.push(Tramo { que, desde, hasta });
            }
        }
    }
}

/// El trozo en el que está, si queda bastante como para saltarlo.
pub fn actual(v: &Viendo) -> Option<Tramo> {
    let t = v.tiempo;
    v.tramos
        .lista
        .iter()
        .find(|x| t >= x.desde && t < x.hasta - CASI)
        .copied()
}

/// Ya han empezado los créditos: está visto.
pub(super) fn en_los_creditos(v: &Viendo) -> bool {
    v.tramos.lista.iter().any(|t| {
        t.que == Que::Creditos
            && v.tiempo >= t.desde
            && v.duracion.is_some_and(|d| d - t.hasta < DESPUES)
    })
}

/// Lo que hace el botón en el trozo en el que está.
fn que_hacer(v: &Viendo, t: Tramo) -> Option<&'static str> {
    match t.que {
        Que::Cabecera => Some(t!("Saltar la cabecera")),
        Que::Resumen => Some(t!("Saltar el resumen")),
        Que::Creditos if v.siguiente.is_some() => Some(t!("Ver el siguiente")),
        Que::Creditos => v
            .duracion
            .is_some_and(|d| d - t.hasta > DESPUES)
            .then_some(t!("Saltar los créditos")),
    }
}

/// Lo que se puede hacer ahora, para el menú.
pub fn se_puede(v: &Viendo) -> Option<&'static str> {
    if v.ofrece.is_some() || v.acabado {
        return None;
    }
    que_hacer(v, actual(v)?)
}

/// El botón que toca enseñar sobre la imagen.
pub fn a_la_vista(v: &Viendo) -> Option<&'static str> {
    let t = actual(v)?;
    let toca = v.controles || v.tiempo - t.desde < A_LA_VISTA;
    se_puede(v).filter(|_| toca && !v.en_la_tele() && v.arrastre.is_none())
}

/// Salta el trozo en el que está. En los créditos, si hay otro detrás, pasa a él.
pub fn saltar(s: &mut State) {
    let Some(t) = s.viendo.as_ref().filter(|v| se_puede(v).is_some()) else {
        return;
    };
    let Some(tramo) = actual(t) else { return };
    if tramo.que == Que::Creditos && t.siguiente.is_some() {
        ver_siguiente(s);
    } else {
        ir_a(s, tramo.hasta, true);
    }
}

/// En esta obra las cabeceras se saltan solas.
pub fn solas(s: &State) -> bool {
    como::de_la_obra(s).cabeceras_solas
}

/// Que se salten solas en esta obra, o que no.
pub fn alternar_solas(s: &mut State) {
    let solas = !solas(s);
    como::recordar(s, |c| c.cabeceras_solas = solas);
    if let Some(v) = &mut s.viendo {
        v.decir(if solas {
            t!("Las cabeceras se saltarán solas")
        } else {
            t!("Las cabeceras ya no se saltan solas")
        });
    }
    let en_ella = s
        .viendo
        .as_ref()
        .and_then(actual)
        .is_some_and(|t| t.que == Que::Cabecera);
    if solas && en_ella {
        saltar(s);
    }
}

/// Tiene sentido ofrecerlo: es de una serie, o se le conoce una cabecera.
pub fn puede_llevar(v: &Viendo) -> bool {
    !v.de_audio
        && (v.tramos.lista.iter().any(|t| t.que == Que::Cabecera)
            || continuar::identificar(&v.ruta).de_serie())
}

/// Mira en qué trozo está. Dice si cambia lo que se enseña.
pub(super) fn latir(s: &mut State) -> bool {
    buscar(s);
    let solas = solas(s);
    let Some(v) = &mut s.viendo else { return false };
    let tramo = actual(v);
    let ahora = (tramo.map(|t| t.que), a_la_vista(v).is_some());
    let antes = std::mem::replace(&mut v.tramos.estaba, ahora);
    if let Some(t) = tramo
        && solas
        && t.que == Que::Cabecera
        && antes.0 != ahora.0
        // Quien vuelve atrás a verla es que quiere verla.
        && v.tiempo - t.desde < 1.5
        && !v.pausa
        && v.ofrece.is_none()
        && !v.en_la_tele()
    {
        // No lo ha pedido nadie ahora: no cuenta como que la persona sigue ahí.
        v.tiempo = t.hasta;
        v.poner_reloj();
        v.ordenar(Orden::Ir {
            segundo: t.hasta,
            exacto: true,
        });
        v.decir(t!("Cabecera saltada"));
        return true;
    }
    antes != ahora
}

/// Con qué se reconoce un archivo aunque cambie de carpeta.
fn clave(ruta: &Path, tamano: u64) -> String {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    format!("{tamano}:{nombre}")
}

/// Busca lo que se puede saltar de lo que se ve, una vez.
fn buscar(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let listo = v.fase == Fase::Abierto
        && !v.de_audio
        && !v.tramos.buscado
        && v.tiempo - v.desde > CALMA
        && v.duracion.is_some();
    if !listo {
        return;
    }
    v.tramos.buscado = true;
    v.tramos.lista = de_capitulos(&v.capitulos, v.duracion.unwrap_or(0.0));
    let tiene = |que| v.tramos.lista.iter().any(|t| t.que == que);
    if tiene(Que::Cabecera) && tiene(Que::Creditos) || v.en_linea.is_some() || v.disco().is_some() {
        return;
    }
    let Some(este) = v.archivos.iter().find(|a| a.indice == v.indice) else {
        return;
    };
    // De uno a medio bajar no se puede escuchar el final.
    if este.bajado < este.tamano {
        return;
    }
    let suya = clave(&v.ruta, este.tamano);
    let sabido = s.cine.cabeceras.get(&suya).cloned();
    if let Some(sabido) = &sabido {
        v.tramos.poner(sabido);
        if sabido.cabecera.is_some() || sabido.creditos.is_some() {
            return;
        }
    }
    let Some(ruta) = v.en_disco() else { return };
    let ya = sabido.map(|x| x.con).unwrap_or_default();
    let otros = otros_episodios(s, &ruta);
    let componentes = s
        .entorno
        .componentes()
        .filter(|c| c.detectar(Componente::Conversor).is_some())
        .cloned();
    // Por esto no se baja nada.
    let Some(componentes) = componentes.filter(|_| !otros.is_empty()) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let nuevos = tokio::task::spawn_blocking(move || {
            otros
                .into_iter()
                .filter_map(|sitios| {
                    let (ruta, datos) = sitios
                        .into_iter()
                        .find_map(|r| Some((r.clone(), r.metadata().ok()?)))?;
                    let suya = clave(&ruta, datos.len());
                    (datos.is_file() && !ya.contains(&suya)).then_some((ruta, suya))
                })
                .take(INTENTOS)
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        if nuevos.is_empty() {
            return;
        }
        let Ok(esta) = cabecera::escuchar(&ruta, &componentes).await else {
            return;
        };
        let mut este = Sabido::default();
        let mut sabidos = Sabidos::new();
        for (ruta, suya) in nuevos {
            este.con.push(suya.clone());
            let Ok(otra) = cabecera::escuchar(&ruta, &componentes).await else {
                continue;
            };
            let una = esta.clone();
            let comparado =
                tokio::task::spawn_blocking(move || cabecera::comparar(&una, &otra)).await;
            let Ok((a, b)) = comparado else { continue };
            if a != Comun::default() {
                este.apuntar(&a);
                let mut otro = Sabido::default();
                otro.apuntar(&b);
                sabidos.insert(suya, otro);
                break;
            }
        }
        sabidos.insert(suya.clone(), este);
        buzon.enviar(Evento::Cine(Noticia::Cabeceras(suya, sabidos)));
    });
}

impl Sabido {
    fn apuntar(&mut self, c: &Comun) {
        let par = |t: &std::ops::Range<f64>| (t.start, t.end);
        self.cabecera = c.cabecera.as_ref().map(par);
        self.creditos = c.creditos.as_ref().map(par);
    }
}

/// Se ha comparado: se pone en lo que se ve y se recuerda.
pub(super) fn recibir(s: &mut State, suya: &str, nuevos: Sabidos) {
    let de_ella = |v: &Viendo| {
        let este = v.archivos.iter().find(|a| a.indice == v.indice);
        este.is_some_and(|a| clave(&v.ruta, a.tamano) == suya)
    };
    let mut en_privado = s.preferencias.privada;
    if let Some(sabido) = nuevos.get(suya) {
        let otras = s.cine.otras.iter_mut().filter_map(|o| o.viendo_mut());
        for v in s.viendo.iter_mut().chain(otras).filter(|v| de_ella(v)) {
            en_privado |= v.en_privado;
            v.tramos.poner(sabido);
        }
    }
    for cual in nuevos.keys() {
        if en_privado && !s.cine.cabeceras.contains_key(cual) {
            s.cine.cabeceras_privadas.insert(cual.clone());
        } else if !en_privado {
            s.cine.cabeceras_privadas.remove(cual);
        }
    }
    let sabidos = &mut s.cine.cabeceras;
    sabidos.extend(nuevos);
    while sabidos.len() > MAX_SABIDOS {
        sabidos.pop_first();
    }
    // En privado no queda ni el nombre, tampoco cuando ya se ha apagado.
    if en_privado {
        return;
    }
    let mut guardables = sabidos.clone();
    guardables.retain(|cual, _| !s.cine.cabeceras_privadas.contains(cual));
    let Ok(texto) = serde_json::to_string(&guardables) else {
        return;
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen
            .guardar_estado_de_musica(CLAVE, &texto)
            .ha_fallado("reproductor");
    });
}

/// Lee lo que se sabía.
pub(crate) fn empezar(s: &mut State) {
    let texto = s.entorno.motores().store().estado_de_musica(CLAVE);
    let leidos: Sabidos = texto
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let vale = |t: &(f64, f64)| t.0.is_finite() && t.1.is_finite() && t.0 >= 0.0 && t.0 < t.1;
    s.cine.cabeceras = leidos
        .into_iter()
        .map(|(clave, mut x)| {
            x.cabecera = x.cabecera.filter(vale);
            x.creditos = x.creditos.filter(vale);
            (clave, x)
        })
        .collect();
}

/// Los demás episodios de la serie que están enteros en el Mac, los más cercanos primero.
fn otros_episodios(s: &State, este: &Path) -> Vec<Otro> {
    let Some(v) = &s.viendo else {
        return Vec::new();
    };
    let mut otros: Vec<(u32, Otro)> = Vec::new();
    let mut anadir = |ruta: &Path, sitios: Otro| {
        if Clase::de(ruta) == Some(Clase::Video)
            && let Some(lejos) = continuar::distancia(&v.ruta, ruta)
        {
            otros.push((lejos, sitios));
        }
    };
    // Los de su descarga, o los de su carpeta si es de la persona.
    let base = este
        .ancestors()
        .nth(v.ruta.components().count())
        .filter(|_| este.ends_with(&v.ruta));
    for a in v.archivos.iter().filter(|a| a.indice != v.indice) {
        if !a.elegido || a.bajado < a.tamano {
            continue;
        }
        let ruta = match base {
            _ if a.ruta.is_absolute() => a.ruta.clone(),
            Some(base) => base.join(&a.ruta),
            None => continue,
        };
        anadir(&a.ruta, vec![ruta]);
    }
    if !v.id.starts_with(SUYO) || v.archivos.len() < 2 {
        for f in s.filas() {
            if f.id == v.id || !f.terminada() || que_ver(s, &f).is_none() {
                continue;
            }
            let suyo = crate::descarga::a_mano(s, &f).unwrap_or_default();
            let [raiz] = &suyo[..] else { continue };
            for ruta in continuar::rutas_de(s, &f) {
                let mut sitios = vec![raiz.join(&ruta)];
                sitios.extend(raiz.parent().map(|p| p.join(&ruta)));
                sitios.push(raiz.clone());
                anadir(&ruta, sitios);
            }
        }
    }
    otros.sort_by_key(|(lejos, _)| *lejos);
    otros.into_iter().map(|(_, sitios)| sitios).collect()
}

/// Lo que dicen los nombres de los capítulos.
fn de_capitulos(capitulos: &[Capitulo], dura: f64) -> Vec<Tramo> {
    let mut lista: Vec<Tramo> = Vec::new();
    for (i, c) in capitulos.iter().enumerate() {
        let Some(que) = c.titulo.as_deref().and_then(que_es) else {
            continue;
        };
        let hasta = capitulos.get(i + 1).map_or(dura, |s| s.desde);
        // Una «Intro» de diez minutos es el principio de la película, y unos créditos al empezar no son los del final.
        let cabe = match que {
            Que::Creditos => c.desde > dura * 0.5,
            _ => hasta - c.desde <= 300.0 && c.desde < dura * 0.5,
        };
        if hasta - c.desde < 5.0 || !cabe {
            continue;
        }
        match lista.iter_mut().find(|t| t.que == que) {
            // «Créditos 1», «Créditos 2»: es todo lo mismo.
            Some(t) if (t.hasta - c.desde).abs() < 0.5 => t.hasta = hasta,
            Some(_) => {}
            None => lista.push(Tramo {
                que,
                desde: c.desde,
                hasta,
            }),
        }
    }
    lista
}

fn que_es(titulo: &str) -> Option<Que> {
    const RESUMEN: [&str; 7] = [
        "recap",
        "previously",
        "previously on",
        "resumen",
        "anteriormente",
        "en capitulos anteriores",
        "was bisher geschah",
    ];
    const CABECERA: [&str; 16] = [
        "intro",
        "opening",
        "op",
        "cabecera",
        "entrada",
        "intro start",
        "opening titles",
        "opening credits",
        "main title",
        "main titles",
        "title sequence",
        "titles",
        "theme song",
        "generique",
        "vorspann",
        "sigla",
    ];
    const CREDITOS: [&str; 14] = [
        "credits",
        "end credits",
        "closing credits",
        "ending",
        "ed",
        "ending credits",
        "end titles",
        "creditos",
        "creditos finales",
        "titulos de credito",
        "generique de fin",
        "abspann",
        "titoli di coda",
        "credits start",
    ];
    let llano = formato::llano(titulo);
    // «Opening 2», «ED 01»: el número no cambia lo que es.
    let sin_numero = llano.trim_end_matches(|c: char| c.is_ascii_digit() || !c.is_alphanumeric());
    let es = |lista: &[&str]| lista.contains(&sin_numero);
    if es(&CABECERA) {
        Some(Que::Cabecera)
    } else if es(&CREDITOS) {
        Some(Que::Creditos)
    } else if es(&RESUMEN) || llano.starts_with("previously on ") {
        Some(Que::Resumen)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use undaload_reproductor::{Suceso, Tipo};

    use super::*;
    use crate::reproduccion::recibir_suceso;

    fn capitulos(suyos: &[(&str, f64)]) -> Vec<Capitulo> {
        suyos
            .iter()
            .map(|(titulo, desde)| Capitulo {
                titulo: Some((*titulo).into()),
                desde: *desde,
            })
            .collect()
    }

    fn viendo(ruta: &str) -> State {
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new(ruta));
        v.mostrar(10.0, 1_400.0, 0.5);
        v.pistas = vec![crate::escenas::pista(1, Tipo::Imagen, "", "", true)];
        v.tramos.lista = vec![
            Tramo {
                que: Que::Cabecera,
                desde: 60.0,
                hasta: 150.0,
            },
            Tramo {
                que: Que::Creditos,
                desde: 1_300.0,
                hasta: 1_390.0,
            },
        ];
        v.tramos.buscado = true;
        State {
            viendo: Some(v),
            ..State::default()
        }
    }

    fn a(s: &mut State, segundo: f64) -> bool {
        recibir_suceso(s, 7, Suceso::Tiempo(segundo));
        latir(s)
    }

    #[test]
    fn los_capitulos_con_nombre_dicen_donde_esta_cada_cosa() {
        let suyos = capitulos(&[
            ("Prólogo", 0.0),
            ("Opening 2", 95.0),
            ("Parte A", 185.0),
            ("ED", 1_290.0),
            ("Avance", 1_380.0),
        ]);
        let lista = de_capitulos(&suyos, 1_420.0);
        let dicho: Vec<_> = lista.iter().map(|t| (t.que, t.desde, t.hasta)).collect();
        assert_eq!(
            dicho,
            [
                (Que::Cabecera, 95.0, 185.0),
                (Que::Creditos, 1_290.0, 1_380.0)
            ]
        );
        // La «Intro» de una película de dos horas no se salta: es la película.
        let pelicula = capitulos(&[("Intro", 0.0), ("El viaje", 640.0)]);
        assert!(de_capitulos(&pelicula, 7_000.0).is_empty());
        assert_eq!(que_es("Operación rescate"), None);
        assert_eq!(que_es("Créditos finales"), Some(Que::Creditos));
    }

    #[test]
    fn se_ofrece_al_llegar_y_salta_a_donde_acaba() {
        let mut s = viendo("Silo.S01E02.mkv");
        let ordenes = s.viendo.as_mut().expect("abierto").de_prueba();
        assert!(!a(&mut s, 59.0));
        s.viendo.as_mut().expect("abierto").controles = false;
        assert!(a(&mut s, 60.5), "aparece");
        let ofrece = |s: &State| a_la_vista(s.viendo.as_ref().expect("abierto"));
        assert_eq!(ofrece(&s), Some("Saltar la cabecera"));
        assert!(a(&mut s, 75.0) && ofrece(&s).is_none(), "y se aparta");
        s.viendo.as_mut().expect("abierto").controles = true;
        assert!(a(&mut s, 76.0) && ofrece(&s).is_some(), "con los controles");
        saltar(&mut s);
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::Ir {
                segundo: 150.0,
                exacto: true
            })
        );
        // Sin nada detrás, ni episodio ni escena, no hay adónde saltar.
        a(&mut s, 1_310.0);
        assert_eq!(ofrece(&s), None);
        assert!(en_los_creditos(s.viendo.as_ref().expect("abierto")));
    }

    #[test]
    fn se_salta_sola_al_llegar_pero_no_si_se_vuelve_a_ella() {
        let mut s = viendo("Silo.S01E02.mkv");
        alternar_solas(&mut s);
        let ordenes = s.viendo.as_mut().expect("abierto").de_prueba();
        a(&mut s, 59.9);
        a(&mut s, 60.1);
        assert_eq!(s.viendo.as_ref().expect("abierto").tiempo, 150.0);
        assert_eq!(ordenes.borrow().len(), 1);
        a(&mut s, 151.0);
        a(&mut s, 90.0);
        a(&mut s, 91.0);
        assert_eq!(ordenes.borrow().len(), 1, "ha querido verla");
    }

    #[test]
    fn lo_comparado_llega_al_que_se_ve_y_se_recuerda() {
        let mut s = viendo("Silo.S01E02.mkv");
        let v = s.viendo.as_mut().expect("abierto");
        v.tramos.lista.clear();
        v.archivos = vec![undaload_engines::detalle::Archivo {
            indice: 0,
            ruta: "Silo.S01E02.mkv".into(),
            tamano: 10,
            bajado: 10,
            elegido: true,
            prioritario: false,
            recuperable: None,
        }];
        let sabido = Sabido {
            cabecera: Some((30.0, 90.0)),
            ..Sabido::default()
        };
        let suya = "10:Silo.S01E02.mkv";
        recibir(&mut s, suya, [(suya.to_owned(), sabido)].into());
        assert_eq!(s.viendo.as_ref().expect("abierto").tramos.lista.len(), 1);
        assert!(s.cine.cabeceras.contains_key(suya));

        // Lo que se supo en privado no se escribe después, junto con lo demás.
        let guardadas = |s: &State| {
            let _ = s.entorno.fin_de_la_fila().recv();
            let texto = s.entorno.motores().store().estado_de_musica(CLAVE);
            let texto = texto.ok().flatten().unwrap_or_default();
            let hay: Sabidos = serde_json::from_str(&texto).unwrap_or_default();
            hay.into_keys().collect::<Vec<_>>()
        };
        s.viendo.as_mut().expect("abierto").en_privado = true;
        let (otra, normal) = ("11:Privada.mkv", "12:Normal.mkv");
        s.preferencias.privada = true;
        recibir(&mut s, otra, [(otra.to_owned(), Sabido::default())].into());
        s.preferencias.privada = false;
        recibir(
            &mut s,
            normal,
            [(normal.to_owned(), Sabido::default())].into(),
        );
        assert!(s.cine.cabeceras.contains_key(otra));
        assert_eq!(guardadas(&s), [suya, normal]);
    }
}
