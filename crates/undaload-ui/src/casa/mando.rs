//! Lo que se está viendo en el Mac o en una tele, para manejarlo desde el móvil: lo mismo que cuenta el Centro de
//! control, y por los mismos caminos.
//!
//! De lo que no puede salir de aquí no se dice ni que se está viendo, y tampoco se le puede mandar nada. Lo de una carpeta
//! que solo se ve en este Mac sí se maneja, pero sin decir qué es.

use std::time::Instant;

use serde_json::json;
use undaload_casa::pagina::{DelMando, Opcion, Viendo as Visto};
use undaload_reproductor::Tipo;
use undaload_reproductor::centro::Mando;

use super::charla::Contesta;
use super::movil;
use crate::reproduccion::{self, Fase, FaseTele, Viendo, centro, tele};
use crate::state::State;

/// Lo que se desvía el segundo que calcula el móvil antes de corregírselo.
const DESVIO: f64 = 1.5;
/// Lo más que se salta de una vez.
const SALTO: f64 = 600.0;

textos! { const YA_NO: &str = t!("Eso ya no se está viendo"); }
textos! { /// En vez de su nombre, con lo que solo se ve en este Mac.
const SIN_NOMBRE: &str = t!("Lo que se ve en el Mac"); }
textos! { const MIRALO: &str = t!("Míralo en el Mac."); }

/// Si `texto` dice cómo se llama lo que se ve, o su archivo.
fn lo_nombra(v: &Viendo, titulo: &str, texto: &str) -> bool {
    let en = format!(" {} ", palabras(texto));
    let archivo = v.ruta.file_stem().unwrap_or_default().to_string_lossy();
    let nombres = [palabras(titulo), palabras(&archivo)];
    nombres
        .iter()
        .any(|n| !n.is_empty() && en.contains(&format!(" {n} ")))
}

fn palabras(texto: &str) -> String {
    let llano = crate::formato::llano(texto);
    let suyas = llano.split(|c: char| !c.is_alphanumeric());
    suyas
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lo que se le dice al móvil que lo ha mandado, sin nombrar lo que solo se ve en este Mac.
pub(super) fn sin_nombrar(s: &State, texto: String) -> String {
    let suyo = s
        .viendo
        .as_ref()
        .filter(|v| movil::viendo_solo_de_aqui(s, v));
    match suyo {
        Some(v) if lo_nombra(v, &centro::puesto(s, v).titulo, &texto) => (*MIRALO).to_owned(),
        _ => texto,
    }
}

/// Lo que se ve, si se le puede contar a un móvil.
fn a_la_vista(s: &State) -> Option<&Viendo> {
    let v = s.viendo.as_ref()?;
    let escondida = || {
        let fila = s.fila_por_id(&v.id);
        let ficha = s.biblioteca.fichas.iter().find(|f| f.e.ruta == v.ruta);
        fila.is_some_and(|f| !crate::fuera::se_puede_decir(s, &f))
            || ficha.is_some_and(|f| {
                crate::fuera::se_calla(s, || f.adulta) || crate::fuera::es_reservada(s, f)
            })
    };
    (!s.preferencias.privada && !tele::discreto(s, v) && !escondida()).then_some(v)
}

/// Lo que se está viendo. `antes` es lo último que se contó: si solo ha pasado el tiempo, vale lo de antes, que el
/// móvil sabe contar los segundos.
pub(super) fn que_se_ve(s: &State, antes: Option<&Visto>) -> Option<Visto> {
    let v = a_la_vista(s)?;
    let hay = contar(s, v);
    let Some(antes) = antes else { return Some(hay) };
    let pasado = if antes.va {
        antes.medido.elapsed().as_secs_f64() * antes.velocidad
    } else {
        0.0
    };
    let mismo = Visto {
        segundo: hay.segundo,
        medido: hay.medido,
        ..antes.clone()
    };
    let seguido = (antes.segundo + pasado - hay.segundo).abs() <= DESVIO;
    Some(if mismo == hay && seguido {
        antes.clone()
    } else {
        hay
    })
}

fn contar(s: &State, v: &Viendo) -> Visto {
    let p = centro::puesto(s, v);
    let oculto = movil::viendo_solo_de_aqui(s, v);
    let nombra = |texto: &str| oculto && lo_nombra(v, &p.titulo, texto);
    let sonido = tele::sonido(s);
    let subtitulos = reproduccion::nombradas(v, Tipo::Subtitulos, &s.cine.idiomas);
    let subtitulos = subtitulos.into_iter().enumerate().map(|(i, (p, nombre))| {
        let partes = nombre.split(" · ").filter(|parte| !nombra(parte));
        let nombre = partes.collect::<Vec<_>>().join(" · ");
        Opcion {
            id: p.id.to_string(),
            nombre: if nombre.is_empty() {
                tf!("Subtítulos {}", i + 1)
            } else {
                nombre
            },
            puesta: p.puesta,
        }
    });
    let subtitulos: Vec<Opcion> = subtitulos.collect();
    let dicho = Some(dicho(v)).filter(|d| !nombra(d));
    let teles = v.busca.iter().flat_map(|b| &b.hallazgo.teles);
    let teles = teles.map(|t| Opcion {
        id: t.id.clone(),
        nombre: tele::nombre(t).titulo,
        puesta: v.aparato().is_some_and(|a| a.tele.id == t.id),
    });
    Visto {
        n: v.numero().to_string(),
        titulo: if oculto {
            (*SIN_NOMBRE).to_owned()
        } else {
            p.titulo
        },
        donde: donde(v),
        dicho: dicho.unwrap_or_else(|| (*MIRALO).to_owned()),
        audio: v.de_audio,
        va: p.en_marcha,
        segundo: p.segundo,
        dura: p.duracion.filter(|d| d.is_finite() && *d > 0.0),
        velocidad: p.velocidad,
        volumen: sonido.map(|(cuanto, _)| cuanto.clamp(0.0, 100.0).round() as u8),
        callado: sonido.is_some_and(|(_, callado)| callado),
        siguiente: p.con_siguiente,
        anterior: p.con_anterior,
        subtitulos,
        en_tele: v.tele.is_some(),
        a_la_tele: v.fase == Fase::Abierto && v.para_la_tele(),
        buscando: v.busca.as_ref().is_some_and(|b| !b.por_explicar),
        teles: teles.collect(),
        medido: Instant::now(),
    }
}

fn donde(v: &Viendo) -> String {
    let Some(t) = &v.tele else {
        return t!("En el Mac").to_owned();
    };
    let cual = t.aparato.as_ref().map_or_else(
        || t!("la tele").to_owned(),
        |a| tele::nombre(&a.tele).en_frase,
    );
    if t.fase == FaseTele::Viendose {
        tf!("En {cual}")
    } else {
        tf!("Para {cual}")
    }
}

/// Lo que hay que saber de cómo va; nada, si va bien.
fn dicho(v: &Viendo) -> String {
    if let Some(corte) = &v.corte {
        return format!("{}. {}", corte.que.trim_end_matches('.'), corte.detalle);
    }
    match &v.fase {
        Fase::Abriendo | Fase::Revisando(_) | Fase::Instalando => {
            return t!("Abriéndolo").to_owned();
        }
        Fase::Fallo(_) => return t!("No se ha podido abrir. Míralo en el Mac.").to_owned(),
        Fase::Abierto => {}
    }
    if v.busca.as_ref().is_some_and(|b| b.por_explicar) {
        return t!("La primera vez, la tele se elige en el Mac: macOS te va a pedir permiso.")
            .to_owned();
    }
    match v.tele.as_ref().map(|t| t.fase) {
        Some(FaseTele::Preparando) => t!("Preparándolo para la tele").to_owned(),
        Some(FaseTele::Eligiendo) => t!("Falta elegir la tele en el Mac").to_owned(),
        _ if v.acabado => t!("Ha acabado").to_owned(),
        _ if v.ofrece.is_some() => t!("En pausa. Al seguir, va por donde lo dejaste.").to_owned(),
        _ => String::new(),
    }
}

/// Lo que manda el móvil. `n` es lo que tenía delante: si ya se ve otra cosa, no se le hace a ella.
pub(super) fn mandar(s: &mut State, n: &str, orden: DelMando) -> Contesta {
    let v = a_la_vista(s).filter(|v| v.numero().to_string() == n);
    let v = v.ok_or(*YA_NO)?;
    match orden {
        DelMando::Pausar => centro::recibir_mando(s, Mando::Pausar),
        DelMando::Seguir => centro::recibir_mando(s, Mando::Seguir),
        DelMando::Saltar { segundos } if segundos.is_finite() => {
            centro::recibir_mando(s, Mando::Saltar(segundos.clamp(-SALTO, SALTO)));
        }
        DelMando::Ir { segundo } if segundo.is_finite() && segundo >= 0.0 => {
            centro::recibir_mando(s, Mando::Ir(segundo));
        }
        DelMando::Saltar { .. } | DelMando::Ir { .. } => {
            return Err(t!("No sé a qué momento ir").to_owned());
        }
        DelMando::Volumen { a } => {
            if tele::sonido(s).is_none() {
                return Err(t!("El volumen se cambia con el mando de la tele").to_owned());
            }
            reproduccion::poner_volumen(s, f64::from(a.min(100)), true);
        }
        DelMando::Callar => {
            if tele::sonido(s).is_none() {
                return Err(t!("El sonido se quita con el mando de la tele").to_owned());
            }
            reproduccion::alternar_silencio(s);
        }
        DelMando::Siguiente => centro::recibir_mando(s, Mando::Siguiente),
        DelMando::Anterior => centro::recibir_mando(s, Mando::Anterior),
        DelMando::Subtitulos { id: None } => {
            reproduccion::elegir_pista(s, Tipo::Subtitulos, None);
        }
        DelMando::Subtitulos { id: Some(id) } => {
            let cual = v.de(Tipo::Subtitulos).find(|p| p.id.to_string() == id);
            let cual = cual
                .map(|p| p.id)
                .ok_or(t!("Esos subtítulos ya no están"))?;
            reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(cual));
        }
        DelMando::BuscarTeles => {
            if v.fase != Fase::Abierto || !v.para_la_tele() {
                return Err(t!("Eso no se puede ver en la tele").to_owned());
            }
            if !s.preferencias.red_local_explicada {
                // macOS pregunta delante del Mac, y antes hay que contar para qué.
                return Err(t!(
                    "La primera vez, la tele se elige en el Mac: macOS te va a pedir permiso."
                )
                .to_owned());
            }
            tele::abrir_panel_tele(s);
        }
        DelMando::Tele { id } => {
            // Solo una de las que ha encontrado el Mac: del móvil no vale ninguna dirección.
            let teles = v.busca.iter().flat_map(|b| &b.hallazgo.teles);
            let suya = teles.into_iter().find(|t| t.id == id).cloned();
            tele::elegir_tele(s, suya.ok_or(t!("Esa tele ya no contesta"))?);
        }
        DelMando::Aqui if v.tele.is_some() => reproduccion::volver_de_la_tele(s),
        DelMando::Aqui => reproduccion::cerrar_panel_tele(s),
    }
    Ok(json!({}))
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use undaload_reproductor::Orden;

    use super::*;

    fn escena(cual: &str) -> State {
        let mut s = State::default();
        let suya = crate::escenas::ESCENAS.iter().find(|e| e.0 == cual);
        (suya.expect("la escena").1)(&mut s);
        s
    }

    fn n(s: &State) -> String {
        que_se_ve(s, None).expect("se ve").n
    }

    #[test]
    fn se_maneja_lo_que_se_ve_y_repetir_no_cambia_nada() {
        let mut s = escena("reproductor-subtitulos");
        let ordenes = s.viendo.as_mut().expect("abierto").de_prueba();
        let n = n(&s);
        let va = |s: &State| que_se_ve(s, None).expect("se ve").va;
        for (orden, sigue) in [
            (DelMando::Pausar, false),
            (DelMando::Pausar, false),
            (DelMando::Seguir, true),
            (DelMando::Seguir, true),
        ] {
            mandar(&mut s, &n, orden).expect("se hace");
            assert_eq!(va(&s), sigue);
        }
        mandar(&mut s, &n, DelMando::Ir { segundo: 90.0 }).expect("va");
        mandar(&mut s, &n, DelMando::Saltar { segundos: 30.0 }).expect("salta");
        let hay = que_se_ve(&s, None).expect("se ve");
        assert!((hay.segundo - 120.0).abs() < 0.5, "{}", hay.segundo);
        mandar(&mut s, &n, DelMando::Volumen { a: 250 }).expect("suena");
        assert_eq!(que_se_ve(&s, None).expect("se ve").volumen, Some(100));
        let suyos = hay.subtitulos.last().expect("trae").id.clone();
        mandar(&mut s, &n, DelMando::Subtitulos { id: Some(suyos) }).expect("los pone");
        mandar(&mut s, &n, DelMando::Subtitulos { id: None }).expect("los quita");
        let dadas = ordenes.borrow();
        assert!(
            dadas
                .iter()
                .any(|o| matches!(o, Orden::Subtitulos(Some(_))))
        );
        assert!(matches!(dadas.last(), Some(Orden::Subtitulos(None))));
    }

    #[test]
    fn lo_que_no_existe_o_no_se_entiende_no_hace_nada() {
        let mut s = escena("reproductor-subtitulos");
        let suyo = n(&s);
        let antes = que_se_ve(&s, None).expect("se ve").segundo;
        for mala in ["", "0", "999", "-1", "x"] {
            assert!(mandar(&mut s, mala, DelMando::Pausar).is_err(), "{mala}");
        }
        for orden in [
            DelMando::Ir { segundo: f64::NAN },
            DelMando::Ir { segundo: -5.0 },
            DelMando::Ir {
                segundo: f64::INFINITY,
            },
            DelMando::Saltar { segundos: f64::NAN },
            DelMando::Subtitulos {
                id: Some("../../x".to_owned()),
            },
            DelMando::Tele {
                id: "http://192.0.2.1/".to_owned(),
            },
        ] {
            assert!(mandar(&mut s, &suyo, orden.clone()).is_err(), "{orden:?}");
        }
        assert_eq!(que_se_ve(&s, None).expect("se ve").segundo, antes);
        s.viendo = None;
        assert_eq!(que_se_ve(&s, None), None);
        assert!(mandar(&mut s, &suyo, DelMando::Seguir).is_err());
    }

    /// Ni se dice que se está viendo, ni se puede parar sabiendo su número.
    #[test]
    fn lo_privado_y_lo_de_adultos_ni_se_ve_ni_se_maneja() {
        let mut s = escena("reproductor-subtitulos");
        let suyo = n(&s);
        s.preferencias.privada = true;
        assert_eq!(que_se_ve(&s, None), None);
        assert!(mandar(&mut s, &suyo, DelMando::Pausar).is_err());
        s.preferencias.privada = false;
        assert!(que_se_ve(&s, None).is_some());
        let mut v = Viendo::nuevo(9, "bb", 0, Path::new("/nada/Orgia XXX 1080p.mp4"));
        v.mostrar(60.0, 600.0, 0.5);
        s.viendo = Some(v);
        assert_eq!(que_se_ve(&s, None), None);
        assert!(mandar(&mut s, "9", DelMando::Pausar).is_err());
    }

    /// Lo de una carpeta que solo se ve en este Mac se maneja igual, pero no se dice qué es.
    #[test]
    fn lo_de_una_carpeta_solo_de_aqui_se_maneja_sin_decir_que_es() {
        let mut s = escena("reproductor-subtitulos");
        let ruta = s.viendo.as_ref().expect("abierto").ruta.clone();
        // La muestra es de una descarga: aquí es un archivo de una carpeta suya.
        s.transferencias.clear();
        s.registro.clear();
        let titulo = que_se_ve(&s, None).expect("se ve").titulo;
        assert_ne!(titulo, *SIN_NOMBRE);
        let en_claro = format!("No se ha podido abrir «{titulo}»");
        assert_eq!(sin_nombrar(&s, en_claro.clone()), en_claro);
        let carpeta = ruta.parent().expect("carpeta").to_owned();
        s.preferencias.biblioteca.solo_aqui.insert(carpeta);
        let hay = que_se_ve(&s, None).expect("se sigue pudiendo manejar");
        assert_eq!(hay.titulo, *SIN_NOMBRE);
        assert!(!hay.subtitulos.is_empty(), "se siguen pudiendo elegir");
        let todo = serde_json::to_string(&hay).expect("se manda");
        let archivo = ruta.file_stem().expect("nombre").to_string_lossy();
        assert!(
            !todo.contains(&titulo) && !todo.contains(&*archivo),
            "{todo}"
        );
        assert_eq!(sin_nombrar(&s, en_claro), *MIRALO);
        mandar(&mut s, &hay.n, DelMando::Pausar).expect("se para");
        assert!(!que_se_ve(&s, None).expect("se ve").va);
    }

    /// El segundo lo cuenta el móvil: si no ha pasado nada más, no hay nada nuevo que mandar.
    #[test]
    fn que_pase_el_tiempo_no_es_una_novedad() {
        let mut s = escena("reproductor-subtitulos");
        let suyo = n(&s);
        mandar(&mut s, &suyo, DelMando::Seguir).expect("sigue");
        let antes = que_se_ve(&s, None).expect("se ve");
        assert_eq!(que_se_ve(&s, Some(&antes)), Some(antes.clone()));
        mandar(&mut s, &suyo, DelMando::Saltar { segundos: 60.0 }).expect("salta");
        let luego = que_se_ve(&s, Some(&antes)).expect("se ve");
        assert!(luego.segundo - antes.segundo > 50.0);
    }

    #[test]
    fn la_tele_se_elige_entre_las_halladas_y_la_primera_vez_en_el_mac() {
        let mut s = escena("tele-muchas");
        let hay = que_se_ve(&s, None).expect("se ve");
        assert!(hay.teles.len() > 1 && hay.buscando);
        assert!(hay.teles.iter().any(|t| t.nombre == "Tele del salón"));
        mandar(&mut s, &hay.n, DelMando::Aqui).expect("deja de buscar");
        assert!(!que_se_ve(&s, None).expect("se ve").buscando);
        s.preferencias.red_local_explicada = false;
        let dicho = mandar(&mut s, &hay.n, DelMando::BuscarTeles).expect_err("en el Mac");
        assert!(dicho.contains("en el Mac"), "{dicho}");
        assert!(s.viendo.as_ref().is_some_and(|v| v.busca.is_none()));
        let en_ella = escena("reproductor-en-la-tele");
        let hay = que_se_ve(&en_ella, None).expect("se ve");
        assert!(
            hay.en_tele && hay.donde.starts_with("En la tele"),
            "{}",
            hay.donde
        );
    }
}
