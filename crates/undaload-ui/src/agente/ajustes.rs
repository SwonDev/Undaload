//! Los ajustes que llevan un valor: cómo están, qué vale y ponerlos, por el mismo camino que su mando en Ajustes.

use undaload_brain::acciones::casan;
use undaload_engines::fallos::Diciendo as _;

use crate::adultos::Adultos;
use crate::apariencia::{AMPLIACIONES, Densidad, Efectos, Letra};
use crate::formato;
use crate::icono::Icono;
use crate::marcha::{ConAlgo, SinNada};
use crate::noche;
use crate::preferencias::{Cuando, Cuantas, CuantoSeComparte, Horas, Tramo};
use crate::runtime;
use crate::state::State;

/// Un ajuste, visto por el asistente.
pub struct Ajuste {
    pub id: &'static str,
    /// Como se llama en Ajustes.
    pub nombre: fn() -> &'static str,
    /// El campo de las preferencias que cambia: con él se comprueba que no falta ninguno.
    #[cfg(test)]
    pub campo: &'static str,
    /// Lo que admite, dicho para el modelo.
    pub vale: &'static str,
    ahora: fn(&State) -> String,
    /// Cómo se le cuenta al modelo, si lo de `ahora` lleva algún nombre de la persona.
    al_modelo: Option<fn(&State) -> String>,
    poner: fn(&mut State, &str) -> Result<(), String>,
    /// Lo que pasa si se acepta. Nada si no hace falta preguntarlo.
    pub se_pregunta: Option<fn() -> &'static str>,
}

const SI_O_NO: &str = "sí o no";

/// Con el modelo los nombres van siempre en español, que es como se le dice lo que vale cada ajuste.
fn como_lo_dice_el_modelo<T>(nombre: impl FnOnce() -> T) -> T {
    undaload_idioma::con(undaload_idioma::Idioma::Espanol, nombre)
}

fn si_no(valor: &str) -> Result<bool, String> {
    match formato::llano(valor).trim() {
        "si" | "true" | "1" | "on" | "encendido" => Ok(true),
        "no" | "false" | "0" | "off" | "apagado" => Ok(false),
        _ => Err("Ahí va sí o no.".to_owned()),
    }
}

fn dicho(puesto: bool) -> String {
    if puesto { t!("sí") } else { t!("no") }.to_owned()
}

/// Un número, o «automático» como nada.
fn numero(valor: &str, de: u32, a: u32) -> Result<Option<u32>, String> {
    let llano = formato::llano(valor);
    if ["automatico", "sin limite", "nunca", "siempre", "0"].contains(&llano.trim()) {
        return Ok(None);
    }
    let cifras: String = llano
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    match cifras.parse::<u32>() {
        Ok(n) if (de..=a).contains(&n) => Ok(Some(n)),
        _ => Err(format!("Ahí va un número de {de} a {a}.")),
    }
}

/// «9-14», «de 9 a 14», «21:00 a 8:00».
fn horas(valor: &str) -> Result<(u8, u8), String> {
    let sin_minutos = valor.replace(":00", " ");
    let numeros: Vec<u8> = sin_minutos
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect();
    match numeros[..] {
        [a, b] if a <= 24 && b <= 24 && a % 24 != b % 24 => Ok((a % 24, b % 24)),
        _ => {
            Err("Van las dos horas juntas en el mismo valor, como «9-14». O «siempre».".to_owned())
        }
    }
}

fn bajar_de(s: &mut State, desde: u8, hasta: u8) {
    runtime::preferir(s, |p| {
        p.bajar = Cuando::MisHoras;
        p.horas_de_bajar = Tramo {
            desde,
            hasta,
            ..Tramo::default()
        };
    });
    runtime::aplicar_horas(s);
}

fn a_cualquier_hora(s: &mut State) {
    runtime::preferir(s, |p| p.bajar = Cuando::Siempre);
    runtime::aplicar_horas(s);
}

fn es_siempre(valor: &str) -> bool {
    ["siempre", "nunca", "ninguna", "a cualquier hora", "no"]
        .contains(&formato::llano(valor).trim())
}

macro_rules! interruptor {
    ($id:literal, $nombre:literal, $campo:ident) => {
        interruptor!($id, $nombre, $campo, |_| ())
    };
    ($id:literal, $nombre:literal, $campo:ident, $luego:expr) => {
        Ajuste {
            id: $id,
            nombre: || t!($nombre),
            #[cfg(test)]
            campo: stringify!($campo),
            vale: SI_O_NO,
            ahora: |s| dicho(s.preferencias.$campo),
            poner: |s, v| {
                let puesto = si_no(v)?;
                if s.preferencias.$campo != puesto {
                    runtime::preferir(s, |p| p.$campo = puesto);
                    let luego: fn(&mut State) = $luego;
                    luego(s);
                }
                Ok(())
            },
            se_pregunta: None,
            al_modelo: None,
        }
    };
}

/// Uno que se elige de una lista: por su nombre, o por parte de él si no hay dos que lo lleven.
macro_rules! de_lista {
    ($id:literal, $nombre:literal, $campo:literal, $vale:literal, $todos:expr, $ahora:expr, $poner:expr) => {
        Ajuste {
            id: $id,
            nombre: || t!($nombre),
            #[cfg(test)]
            campo: $campo,
            vale: $vale,
            ahora: |s| {
                let ahora: fn(&State) -> _ = $ahora;
                ahora(s).nombre().to_owned()
            },
            poner: |s, v| {
                let nombres: Vec<&str> =
                    como_lo_dice_el_modelo(|| $todos.iter().map(|x| x.nombre()).collect());
                let i =
                    cual_de(&nombres, v).ok_or_else(|| format!("Vale {}.", nombres.join(", ")))?;
                let poner: fn(&mut State, _) = $poner;
                poner(s, $todos[i]);
                Ok(())
            },
            se_pregunta: None,
            al_modelo: None,
        }
    };
}

fn cual_de(nombres: &[&str], valor: &str) -> Option<usize> {
    // «Bajar» y «descargar» valen igual, lo diga la persona o el modelo.
    let llano = |t: &str| crate::llegar::buscar::con_un_verbo(&formato::llano(t));
    let pide = llano(valor);
    let llanos: Vec<String> = nombres.iter().map(|n| llano(n)).collect();
    if let Some(i) = llanos.iter().position(|n| n.trim() == pide.trim()) {
        return Some(i);
    }
    let mut parecidos = (0..llanos.len()).filter(|i| {
        let n = llanos[*i].trim();
        !pide.trim().is_empty() && (n.contains(pide.trim()) || pide.trim().contains(n))
    });
    parecidos.next().filter(|_| parecidos.next().is_none())
}

/// Todos, con el id de [`undaload_brain::agente::orden::CON_VALOR`].
pub static TODOS: &[Ajuste] = &[
    Ajuste {
        id: "cuantas_a_la_vez",
        nombre: || t!("Cuántas a la vez"),
        #[cfg(test)]
        campo: "a_la_vez",
        vale: "automático, 1, 2, 3, 5, 8, 12, 20 o todas",
        ahora: |s| s.preferencias.a_la_vez.nombre(),
        poner: |s, v| {
            let llano = formato::llano(v);
            let igual = |c: &&Cuantas| {
                formato::llano(&como_lo_dice_el_modelo(|| c.nombre())) == llano.trim()
            };
            // De lo que no se ofrece, el que no pasa de lo pedido.
            let cerca = |n: u32| {
                let no_pasa = |c: &&Cuantas| c.nombre().parse::<u32>().is_ok_and(|suyo| suyo <= n);
                Cuantas::OFRECIDAS.iter().rfind(no_pasa)
            };
            let cual = Cuantas::OFRECIDAS
                .iter()
                .find(igual)
                .or_else(|| cerca(llano.trim().parse().ok()?));
            let cual = *cual.ok_or("Vale automático, 1, 2, 3, 5, 8, 12, 20 o todas.")?;
            runtime::preferir(s, |p| p.a_la_vez = cual);
            runtime::aplicar_cuantas(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "horas_de_bajar",
        nombre: || t!("Cuándo se descarga"),
        #[cfg(test)]
        campo: "bajar",
        vale: "«siempre» o las horas en las que se baja: 23-7",
        ahora: |s| match s.preferencias.bajar {
            Cuando::MisHoras => s.preferencias.horas_de_bajar.dicho(),
            otra => otra.nombre().to_owned(),
        },
        poner: |s, v| {
            if es_siempre(v) {
                a_cualquier_hora(s);
            } else {
                let (desde, hasta) = horas(v)?;
                bajar_de(s, desde, hasta);
            }
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "horas_sin_bajar",
        nombre: || t!("Horas sin descargar nada"),
        #[cfg(test)]
        campo: "horas_de_bajar",
        vale: "«ninguna» o las horas en las que no se baja nada: 9-14",
        ahora: |s| match s.preferencias.bajar {
            Cuando::Siempre => t!("ninguna").to_owned(),
            Cuando::DeNoche => t!("de 7:00 a 23:00").to_owned(),
            Cuando::MisHoras => {
                let t = s.preferencias.horas_de_bajar;
                tf!("de {}:00 a {}:00", t.hasta % 24, t.desde % 24)
            }
        },
        // Lo contrario de cuándo se baja, que es lo que guarda la app.
        poner: |s, v| {
            if es_siempre(v) {
                a_cualquier_hora(s);
            } else {
                let (desde, hasta) = horas(v)?;
                bajar_de(s, hasta, desde);
            }
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "horas_lentas",
        nombre: || t!("Horario de descarga lenta"),
        #[cfg(test)]
        campo: "horario",
        vale: "«nunca» o las horas en las que va despacio: 8-18",
        ahora: |s| match s.preferencias.horario {
            Horas::Propias => s.preferencias.horas_lentas.dicho(),
            otra => otra.nombre().to_owned(),
        },
        poner: |s, v| {
            if es_siempre(v) {
                runtime::preferir(s, |p| p.horario = Horas::Nunca);
            } else {
                let (desde, hasta) = horas(v)?;
                runtime::preferir(s, |p| {
                    p.horario = Horas::Propias;
                    p.horas_lentas = Tramo {
                        desde,
                        hasta,
                        ..Tramo::default()
                    };
                });
            }
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "bajada_en_horas_lentas",
        nombre: || t!("Límite de descarga en las horas lentas"),
        #[cfg(test)]
        campo: "lenta_bajada_kib",
        vale: "KB/s, de 1 a 1000000",
        ahora: |s| tf!("{} KB/s", s.preferencias.lenta_bajada_kib),
        poner: |s, v| {
            let kib = numero(v, 1, 1_000_000)?.unwrap_or(0);
            runtime::preferir(s, |p| p.lenta_bajada_kib = kib);
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "subida_en_horas_lentas",
        nombre: || t!("Límite de subida en las horas lentas"),
        #[cfg(test)]
        campo: "lenta_subida_kib",
        vale: "KB/s, de 1 a 1000000",
        ahora: |s| tf!("{} KB/s", s.preferencias.lenta_subida_kib),
        poner: |s, v| {
            let kib = numero(v, 1, 1_000_000)?.unwrap_or(0);
            runtime::preferir(s, |p| p.lenta_subida_kib = kib);
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "adultos",
        nombre: || t!("Contenido para adultos"),
        #[cfg(test)]
        campo: "adultos",
        vale: "en su sección, con todo lo demás o no enseñarlo",
        ahora: |s| s.preferencias.adultos.nombre().to_owned(),
        poner: |s, v| {
            let igual = |a: &&Adultos| !casan(v, a.nombre()).is_empty();
            let cual = *Adultos::TODOS
                .iter()
                .find(igual)
                .ok_or("Vale en su sección, con todo lo demás o no enseñarlo.")?;
            crate::adultos::elegir(s, cual);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "cuanto_se_comparte",
        nombre: || t!("Cuánto se comparte"),
        #[cfg(test)]
        campo: "reparto",
        vale: "lo justo, normal o todo lo posible",
        ahora: |s| s.preferencias.reparto.nombre().to_owned(),
        poner: |s, v| {
            let igual =
                |c: &&CuantoSeComparte| !casan(v, como_lo_dice_el_modelo(|| c.nombre())).is_empty();
            let cual = *CuantoSeComparte::TODOS
                .iter()
                .find(igual)
                .ok_or("Vale lo justo, normal o todo lo posible.")?;
            runtime::preferir(s, |p| p.reparto = cual);
            s.entorno.motores().fijar_reparto(cual.para_el_motor());
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "cuantos_se_comparten_a_la_vez",
        nombre: || t!("Cuántos se comparten a la vez"),
        #[cfg(test)]
        campo: "compartiendo_a_la_vez",
        vale: "«todos» o cuántos torrents terminados se comparten a la vez, de 1 a 1000",
        ahora: |s| crate::preferencias::a_compartir(s.preferencias.compartiendo_a_la_vez),
        poner: |s, v| {
            let todos = formato::llano(v).contains("todos");
            let cuantos = if todos {
                0
            } else {
                numero(v, 1, 1000)?.unwrap_or(0)
            };
            runtime::preferir(s, |p| p.compartiendo_a_la_vez = cuantos);
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "dejar_de_compartir_a_las_veces",
        nombre: || t!("Dejar de compartir según lo subido"),
        #[cfg(test)]
        campo: "ratio",
        vale: "«nunca» o cuántas veces se devuelve lo bajado, de 1 a 100",
        ahora: |s| match s.preferencias.ratio {
            r if r > 0.0 => tf!("al subir {r} veces lo descargado"),
            _ => t!("nunca").to_owned(),
        },
        poner: |s, v| {
            let veces = numero(v, 1, 100)?.map_or(0.0, f64::from);
            runtime::preferir(s, |p| p.ratio = veces);
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "dejar_de_compartir_a_los_dias",
        nombre: || t!("Dejar de compartir a los días"),
        #[cfg(test)]
        campo: "dias_compartiendo",
        vale: "«nunca» o cuántos días, de 1 a 365",
        ahora: |s| match s.preferencias.dias_compartiendo {
            0 => t!("nunca").to_owned(),
            n => tf!("a los {n} días"),
        },
        poner: |s, v| {
            let dias = numero(v, 1, 365)?.unwrap_or(0);
            runtime::preferir(s, |p| p.dias_compartiendo = dias);
            runtime::aplicar_limites(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "puerto_de_escucha",
        nombre: || t!("Puerto de escucha"),
        #[cfg(test)]
        campo: "puerto",
        vale: "automático o un puerto de 1024 a 65535",
        ahora: |s| match s.preferencias.puerto {
            0 => t!("automático").to_owned(),
            n => n.to_string(),
        },
        poner: |s, v| {
            let puerto = numero(v, 1_024, 65_535)?.unwrap_or(0);
            runtime::preferir(s, |p| p.puerto = u16::try_from(puerto).unwrap_or(0));
            crate::a_fondo::aplicar_red(s);
            Ok(())
        },
        se_pregunta: Some(|| {
            t!("Si lo tienes abierto a mano en el router, habrá que cambiarlo también allí.")
        }),
        al_modelo: None,
    },
    Ajuste {
        id: "conexiones_por_torrent",
        nombre: || t!("Conexiones por torrent"),
        #[cfg(test)]
        campo: "conexiones_por_torrent",
        vale: "automático o de 10 a 1000",
        ahora: |s| {
            s.preferencias
                .conexiones_por_torrent
                .map_or(t!("automático").to_owned(), |n| n.to_string())
        },
        poner: |s, v| {
            let n = numero(v, 10, 1_000)?.and_then(|n| u16::try_from(n).ok());
            runtime::preferir(s, |p| p.conexiones_por_torrent = n);
            crate::a_fondo::aplicar_red(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "conexiones_totales",
        nombre: || t!("Conexiones entre todos los torrents"),
        #[cfg(test)]
        campo: "conexiones_totales",
        vale: "automático o de 20 a 5000",
        ahora: |s| {
            s.preferencias
                .conexiones_totales
                .map_or(t!("automático").to_owned(), |n| n.to_string())
        },
        poner: |s, v| {
            let n = numero(v, 20, 5_000)?.and_then(|n| u16::try_from(n).ok());
            runtime::preferir(s, |p| p.conexiones_totales = n);
            crate::a_fondo::aplicar_red(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "carpeta_de_descargas",
        nombre: || t!("Carpeta de descargas"),
        #[cfg(test)]
        campo: "carpeta",
        vale: "el nombre de un disco puesto: lo nuevo irá a su carpeta Undaload",
        ahora: |s| formato::ruta_visible(&s.entorno.carpeta_de_descargas()),
        poner: |s, v| {
            let carpeta = super::lotes::en_el_disco(v)?;
            std::fs::create_dir_all(&carpeta).diciendo(
                "asistente",
                "En ese disco no se puede escribir. Díselo a la persona.",
            )?;
            runtime::cambiar_carpeta(s, carpeta, false);
            Ok(())
        },
        se_pregunta: Some(|| {
            t!(
                "Lo que se descargue desde ahora irá a ese disco. Lo que ya tienes se queda donde está."
            )
        }),
        al_modelo: Some(|s| {
            let carpeta = s.entorno.carpeta_de_descargas();
            if carpeta.starts_with("/Volumes") {
                "una de un disco externo".to_owned()
            } else {
                "una de este Mac".to_owned()
            }
        }),
    },
    interruptor!(
        "cambiar_por_copia_mejor",
        "Cambiar por una copia mejor",
        mejorar
    ),
    interruptor!(
        "quitar_patrocinios",
        "Quitar los patrocinios de los vídeos",
        sin_patrocinios,
        |s| { runtime::aplicar_a_videos(s) }
    ),
    interruptor!(
        "tirar_comprimido_despues",
        "Tirar el comprimido después",
        tirar_comprimido
    ),
    interruptor!(
        "avisar_de_enlace_copiado",
        "Avisar si has copiado un enlace",
        avisar_de_copiado
    ),
    interruptor!("teclas_de_una_letra", "Teclas de una letra", letras_sueltas),
    interruptor!(
        "tapar_titulos_sin_ver",
        "Tapar los títulos de lo que no he visto",
        tapar_titulos
    ),
    interruptor!(
        "guardar_busquedas_recientes",
        "Guardar las búsquedas recientes",
        recordar_busquedas
    ),
    interruptor!(
        "datos_publicos",
        "Datos públicos de lo que buscas",
        datos_publicos,
        |s| {
            if !s.preferencias.datos_publicos {
                crate::entera::fichas::olvidar(s);
            }
        }
    ),
    interruptor!(
        "fichas_de_la_biblioteca",
        "Fichas de tu Biblioteca",
        fichas_de_casa,
        |s| {
            if s.preferencias.fichas_de_casa {
                crate::biblioteca::averiguar::seguir(s);
            } else {
                crate::biblioteca::averiguar::olvidar(s);
            }
        }
    ),
    interruptor!(
        "mantener_id_alta",
        "Mantener la ID alta en eD2k",
        mantener_id_alta
    ),
    interruptor!("icono_en_la_barra", "Icono en la barra de menús", barra),
    interruptor!(
        "paginas_en_undaload",
        "Abrir las páginas en Undaload",
        paginas_aqui
    ),
    interruptor!("undine", "Ver a Undine", undine),
    Ajuste {
        id: "celebrar_fiestas",
        nombre: || t!("Celebrar los días grandes"),
        #[cfg(test)]
        campo: "sin_celebrar",
        vale: "sí, no, solo las grandes, o de qué país: España, Andorra, Argentina, México, Paraguay, Puerto Rico, República Dominicana o Uruguay. Con «sí» son las del país de este Mac",
        ahora: |s| {
            let p = &s.preferencias;
            match crate::celebra::nombre_del_pais(&p.fiestas_de) {
                _ if p.solo_las_grandes && !p.sin_celebrar => "solo las grandes".to_owned(),
                Some(pais) if !p.sin_celebrar => pais.to_owned(),
                _ => dicho(!p.sin_celebrar),
            }
        },
        poner: |s, v| {
            if let Some(pais) = crate::celebra::pais_de_nombre(v) {
                runtime::preferir(s, |p| {
                    (p.sin_celebrar, p.fiestas_de) = (false, pais.to_owned());
                });
                return Ok(());
            }
            if formato::llano(v).contains("grandes") {
                runtime::preferir(s, |p| (p.sin_celebrar, p.solo_las_grandes) = (false, true));
                return Ok(());
            }
            let celebrar = si_no(v)?;
            runtime::preferir(s, |p| {
                p.solo_las_grandes = false;
                // Al volver a encenderlas siguen siendo las que eran.
                if celebrar && !p.sin_celebrar {
                    p.fiestas_de.clear();
                }
                p.sin_celebrar = !celebrar;
            });
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "cumple",
        nombre: || t!("Tu cumpleaños"),
        #[cfg(test)]
        campo: "cumple",
        vale: "mes y día en cifras, como 03-14, o ninguno",
        ahora: |s| match s.preferencias.cumple.as_str() {
            "" => "ninguno".to_owned(),
            suyo => suyo.to_owned(),
        },
        poner: |s, v| {
            let v = v.trim();
            let nuevo = match crate::celebra::cumple(v) {
                Some((mes, dia)) => format!("{mes:02}-{dia:02}"),
                None if ["ninguno", "no", ""].contains(&formato::llano(v).trim()) => String::new(),
                None => return Err("Vale mes y día en cifras, como 03-14.".to_owned()),
            };
            runtime::preferir(s, |p| p.cumple = nuevo);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "ropa_undine",
        nombre: || t!("La ropa de Undine"),
        #[cfg(test)]
        campo: "traje",
        vale: "la que ella quiera, solo su vestido, bufanda y manoplas, una flor en el pelo, gorro de lluvia, gorro de dormir, escafandra, gorra de detective, gafas y lápiz en el moño, gafas de taller, gorra y bolsa de cartera o cascos al cuello",
        ahora: |s| {
            crate::vista::undine::vestuario::PRENDAS[crate::vista::undine::vestuario::elegida(s)]
                .1
                .to_owned()
        },
        poner: |s, v| {
            use crate::vista::undine::vestuario::PRENDAS;
            let nombres: Vec<&str> =
                como_lo_dice_el_modelo(|| PRENDAS.iter().map(|(_, n, _)| *n).collect());
            let i = cual_de(&nombres, v).ok_or_else(|| format!("Vale {}.", nombres.join(", ")))?;
            runtime::preferir(s, |p| PRENDAS[i].0.clone_into(&mut p.traje));
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "habla_undine",
        nombre: || t!("Cuánto habla Undine"),
        #[cfg(test)]
        campo: "habla",
        vale: "mucho, lo justo, nada o nada hasta mañana",
        ahora: |s| {
            let nombre = s.preferencias.habla.nombre();
            if crate::vista::undine::esta_callada(s) {
                "nada hasta mañana".to_owned()
            } else {
                nombre.to_owned()
            }
        },
        poner: |s, v| {
            use crate::vista::undine::freno::Habla;
            // La eñe no la quita `llano`; quien escribe sin ella dice lo mismo.
            let v = &formato::llano(v).replace('ñ', "n");
            if v.contains("manana") {
                crate::vista::undine::callar(s, true);
                return Ok(());
            }
            let nombres: Vec<&str> =
                como_lo_dice_el_modelo(|| Habla::TODAS.iter().map(|h| h.nombre()).collect());
            let i = cual_de(&nombres, v)
                .ok_or_else(|| format!("Vale {} o nada hasta mañana.", nombres.join(", ")))?;
            runtime::preferir(s, |p| p.habla = Habla::TODAS[i]);
            crate::vista::undine::callar(s, false);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "voz_undine",
        nombre: || t!("Voz de Undine"),
        #[cfg(test)]
        campo: "voz_undine",
        vale: "sí, no, o a qué volumen, de 1 a 100",
        ahora: |s| {
            let p = &s.preferencias;
            if p.habla_undine() {
                tf!("{} %", p.volumen_voz)
            } else {
                dicho(false)
            }
        },
        poner: |s, v| {
            let volumen = if si_no(v).is_ok() {
                None
            } else {
                numero(v, 1, 100)?
            };
            let habla = volumen.is_some() || si_no(v)?;
            runtime::preferir(s, |p| {
                p.elegir_sonidos(p.sonidos, habla);
                if let Some(volumen) = volumen {
                    p.volumen_voz = u8::try_from(volumen).unwrap_or(100);
                }
            });
            if habla {
                crate::sonidos::probar(s, crate::sonidos::Prueba::Voz);
            }
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    de_lista!(
        "tamano_del_texto",
        "Tamaño del texto",
        "letra",
        "menor, del Mac, mayor o máximo",
        Letra::TODAS,
        |s| s.apariencia.letra,
        |s, x: Letra| {
            s.apariencia.letra = x;
            runtime::preferir(s, |p| p.letra = x.id().to_owned());
        }
    ),
    Ajuste {
        id: "ampliar_todo",
        nombre: || t!("Ampliar todo"),
        #[cfg(test)]
        campo: "ampliacion",
        vale: "100, 110, 125, 150, 175 o 200, en tantos por ciento",
        ahora: |s| tf!("{} %", s.apariencia.ampliacion),
        poner: |s, v| {
            let cuanto = numero(v, 100, 200)?.unwrap_or(100);
            let cual = AMPLIACIONES
                .into_iter()
                .find(|a| u32::from(*a) == cuanto)
                .ok_or("Ahí va 100, 110, 125, 150, 175 o 200.")?;
            crate::vista::poner_ampliacion(s, cual);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    de_lista!(
        "icono_de_la_app",
        "Icono",
        "icono",
        "ola de puntos u ola lisa",
        Icono::TODOS,
        Icono::de,
        crate::icono::elegir
    ),
    de_lista!(
        "densidad",
        "Densidad",
        "densidad",
        "cómoda, normal o compacta",
        Densidad::TODAS,
        |s| s.apariencia.densidad,
        |s, x: Densidad| {
            s.apariencia.densidad = x;
            runtime::preferir(s, |p| p.densidad = x.id().to_owned());
        }
    ),
    de_lista!(
        "agua_viva_y_transparencias",
        "Agua viva y transparencias",
        "efectos",
        "como el Mac, siempre o nunca",
        Efectos::TODOS,
        |s| s.apariencia.efectos,
        |s, x: Efectos| {
            s.apariencia.efectos = x;
            runtime::preferir(s, |p| p.efectos = x.id().to_owned());
        }
    ),
    Ajuste {
        id: "transparencia",
        nombre: || t!("Transparencia"),
        #[cfg(test)]
        campo: "transparencia",
        vale: "de 0 (nada) a 100",
        ahora: |s| format!("{:.0}", s.apariencia.nivel() * 100.0),
        poner: |s, v| {
            // Al devolverla va su número, que puede ser cero.
            let nivel = numero(v, 1, 100)?.unwrap_or(0) as f32 / 100.0;
            crate::vista::transparentar(s, nivel, true);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    de_lista!(
        "al_cerrar_la_ventana",
        "Al cerrar la ventana sin nada en marcha",
        "al_cerrar",
        "seguir en la barra o salir del todo",
        SinNada::TODOS,
        |s| s.preferencias.al_cerrar,
        |s, x: SinNada| runtime::preferir(s, |p| p.al_cerrar = x)
    ),
    de_lista!(
        "al_salir_con_algo_en_marcha",
        "Al pulsar ⌘Q con algo en marcha",
        "al_salir",
        "preguntar, seguir en la barra o salir del todo",
        ConAlgo::TODOS,
        |s| s.preferencias.al_salir,
        |s, x: ConAlgo| runtime::preferir(s, |p| p.al_salir = x)
    ),
    Ajuste {
        id: "hora_de_esta_noche",
        nombre: || t!("«Esta noche», a las"),
        #[cfg(test)]
        campo: "noche",
        vale: "19, 20, 21, 22 o 23",
        ahora: |s| format!("{}:00", s.preferencias.noche.hora),
        poner: |s, v| {
            let hora = numero(v, 0, 23)?.and_then(|h| u8::try_from(h).ok());
            let hora = hora
                .filter(|h| noche::HORAS.contains(h))
                .ok_or("Esa hora no se ofrece.")?;
            noche::cambiar_hora(s, hora);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    interruptor!(
        "biblioteca_en_spotlight",
        "Tu Biblioteca en Spotlight",
        en_spotlight
    ),
    interruptor!(
        "rastreadores_publicos",
        "Rastreadores públicos",
        rastreadores_publicos,
        |s| { crate::torrents::aplicar_publicos(s) }
    ),
    interruptor!(
        "como_piden_los_rastreadores_privados",
        "Como piden los rastreadores privados",
        solo_rastreadores,
        |s| { crate::a_fondo::aplicar_privados(s) }
    ),
    Ajuste {
        id: "buscar_por_dentro",
        nombre: || t!("Leer por dentro libros y fotos"),
        #[cfg(test)]
        campo: "leer_por_dentro",
        vale: SI_O_NO,
        ahora: |s| dicho(s.preferencias.leer_por_dentro),
        poner: |s, v| {
            let si = si_no(v)?;
            if s.preferencias.leer_por_dentro != si {
                crate::biblioteca::textos::encender(s, si);
            }
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "que_undine_recuerde",
        nombre: || t!("Que Undine te recuerde"),
        #[cfg(test)]
        campo: "que_recuerde",
        vale: SI_O_NO,
        ahora: |s| dicho(s.preferencias.que_recuerde),
        poner: |s, v| {
            if s.preferencias.que_recuerde != si_no(v)? {
                crate::apuntes::alternar(s);
            }
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
    Ajuste {
        id: "fichas_de_lo_que_ya_tenia",
        nombre: || t!("También de lo que ya tenías"),
        #[cfg(test)]
        campo: "fichas_de_lo_mio",
        vale: SI_O_NO,
        ahora: |s| dicho(s.preferencias.fichas_de_lo_mio == Some(true)),
        poner: |s, v| {
            let si = si_no(v)?;
            crate::biblioteca::averiguar::permitir_las_mias(s, si);
            Ok(())
        },
        se_pregunta: Some(|| {
            t!(
                "Undaload pregunta por sus títulos a las fichas públicas, también por los que no descargó con ella."
            )
        }),
        al_modelo: None,
    },
    Ajuste {
        id: "no_bajar_nunca",
        nombre: || t!("No descargar nunca"),
        #[cfg(test)]
        campo: "nunca",
        vale: "«ninguno», o los finales de archivo separados por comas: .nfo, *sample*. Sustituye a los que haya",
        ahora: |s| match &s.preferencias.nunca[..] {
            [] => "ninguno".to_owned(),
            varios => varios.join(", "),
        },
        poner: |s, v| {
            let ninguno = formato::llano(v).trim() == "ninguno";
            s.nunca_escrito = rune::TextEdit::new(if ninguno { "" } else { v });
            crate::a_fondo::guardar_nunca(s);
            Ok(())
        },
        se_pregunta: None,
        al_modelo: None,
    },
];

/// Todos, por su nombre y en español: para que quien pregunta por algo de la app sepa que existe, aunque lo llame de otra manera.
pub(crate) fn como_se_llaman() -> String {
    let todos = TODOS.iter().map(|a| {
        let nombre = como_lo_dice_el_modelo(|| (a.nombre)());
        format!("{}: {nombre}", a.id)
    });
    todos.collect::<Vec<_>>().join(" · ")
}

pub fn el_de(id: &str) -> Result<&'static Ajuste, String> {
    TODOS
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "Ese ajuste no existe.".to_owned())
}

impl Ajuste {
    /// Cómo está y qué admite.
    pub fn como_esta(&self, s: &State) -> String {
        format!("Ahora: {}. Vale: {}.", self.contado(s), self.vale)
    }

    /// Cómo está, para la persona.
    pub fn ahora(&self, s: &State) -> String {
        (self.ahora)(s)
    }

    /// Lo que se va a poner, para la persona: el modelo lo pide en español.
    pub fn quedaria(valor: &str) -> String {
        undaload_idioma::rotulo(valor).into_owned()
    }

    /// Lo que hay que ponerle para dejarlo como está.
    pub(super) fn para_devolver(&self, s: &State) -> String {
        if self.id == "carpeta_de_descargas" {
            return s.entorno.carpeta_de_descargas().display().to_string();
        }
        como_lo_dice_el_modelo(|| self.ahora(s))
    }

    /// Lo pone, y dice cómo ha quedado de verdad.
    ///
    /// # Errors
    /// Si el valor no vale, con lo que vale.
    pub fn cambiar(&self, s: &mut State, valor: &str) -> Result<String, String> {
        (self.poner)(s, valor).map_err(|e| format!("{e} Vale: {}.", self.vale))?;
        Ok(format!("Cambiado. Ha quedado en: {}.", self.contado(s)))
    }

    fn contado(&self, s: &State) -> String {
        como_lo_dice_el_modelo(|| self.al_modelo.unwrap_or(self.ahora)(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estan_los_mismos_que_se_le_ofrecen() {
        let suyos: Vec<&str> = TODOS.iter().map(|a| a.id).collect();
        assert_eq!(suyos, undaload_brain::agente::orden::CON_VALOR);
    }

    #[test]
    fn se_ponen_se_lee_como_han_quedado_y_lo_que_no_vale_no_cambia_nada() {
        let mut s = State::default();
        for (id, valor, queda) in [
            ("cuantas_a_la_vez", "3", "3"),
            ("cuantas_a_la_vez", "4", "3"),
            ("cuantas_a_la_vez", "todas", "Todas"),
            ("horas_sin_bajar", "9-14", "de 9:00 a 14:00"),
            ("horas_sin_bajar", "de 9:00 a 14:00", "de 9:00 a 14:00"),
            ("horas_de_bajar", "siempre", "A cualquier hora"),
            ("horas_lentas", "8 a 18", "de 8:00 a 18:00"),
            ("cuanto_se_comparte", "todo lo posible", "Todo lo posible"),
            ("cuantos_se_comparten_a_la_vez", "4", "4"),
            ("cuantos_se_comparten_a_la_vez", "todos", "Todos"),
            ("adultos", "con todo lo demás", "Con todo lo demás"),
            (
                "dejar_de_compartir_a_las_veces",
                "2",
                "al subir 2 veces lo descargado",
            ),
            ("conexiones_totales", "500", "500"),
            ("puerto_de_escucha", "automático", "automático"),
            ("quitar_patrocinios", "no", "no"),
            ("undine", "sí", "sí"),
            ("celebrar_fiestas", "no", "no"),
            ("celebrar_fiestas", "sí", "sí"),
            ("celebrar_fiestas", "méxico", "México"),
            ("celebrar_fiestas", "no", "no"),
            ("celebrar_fiestas", "sí", "México"),
            ("celebrar_fiestas", "sí", "sí"),
            ("celebrar_fiestas", "solo las grandes", "solo las grandes"),
            ("celebrar_fiestas", "sí", "sí"),
            ("cumple", "3-14", "03-14"),
            ("cumple", "ninguno", "ninguno"),
            ("ropa_undine", "escafandra", "Escafandra"),
            ("ropa_undine", "la que ella quiera", "La que ella quiera"),
            ("habla_undine", "nada hasta mañana", "nada hasta mañana"),
            ("habla_undine", "lo justo", "Lo justo"),
            ("voz_undine", "al 30 %", "30 %"),
            ("voz_undine", "no", "no"),
            ("voz_undine", "sí", "30 %"),
            ("tamano_del_texto", "máximo", "Máximo"),
            ("ampliar_todo", "al 200 %", "200 %"),
            ("densidad", "compacta", "Compacta"),
            ("agua_viva_y_transparencias", "nunca", "Nunca"),
            ("transparencia", "0", "0"),
            ("al_cerrar_la_ventana", "salir", "Salir del todo"),
            (
                "al_salir_con_algo_en_marcha",
                "seguir en la barra",
                "Seguir en la barra",
            ),
            ("biblioteca_en_spotlight", "no", "no"),
            ("que_undine_recuerde", "no", "no"),
            ("fichas_de_lo_que_ya_tenia", "no", "no"),
            ("no_bajar_nunca", ".nfo, *sample*, .nfo", ".nfo, *sample*"),
            ("no_bajar_nunca", "ninguno", "ninguno"),
        ] {
            let ha = el_de(id).expect("está").cambiar(&mut s, valor);
            assert_eq!(
                ha,
                Ok(format!("Cambiado. Ha quedado en: {queda}.")),
                "{id} {valor}"
            );
        }
        let antes = s.preferencias.clone();
        for (id, malo) in [
            ("cuantas_a_la_vez", "muchas"),
            ("horas_sin_bajar", "9"),
            ("horas_sin_bajar", "9-99"),
            ("puerto_de_escucha", "80"),
            ("undine", "quizá"),
            ("celebrar_fiestas", "Marte"),
            ("cumple", "02-31"),
            ("ropa_undine", "armadura"),
            ("habla_undine", "a gritos"),
            ("voz_undine", "300"),
            ("ampliar_todo", "130"),
            ("densidad", ""),
            ("al_salir_con_algo_en_marcha", "apagar el Mac"),
            ("transparencia", "300"),
            ("hora_de_esta_noche", "4"),
            ("carpeta_de_descargas", "../../etc"),
        ] {
            assert!(
                el_de(id).expect("está").cambiar(&mut s, malo).is_err(),
                "{id} {malo}"
            );
        }
        assert!(s.preferencias == antes);
    }

    #[test]
    fn no_bajar_de_nueve_a_dos_es_bajar_de_dos_a_nueve() {
        let mut s = State::default();
        el_de("horas_sin_bajar")
            .expect("está")
            .cambiar(&mut s, "9-14")
            .expect("vale");
        let t = s.preferencias.horas_de_bajar;
        assert_eq!(
            (s.preferencias.bajar, t.desde, t.hasta),
            (Cuando::MisHoras, 14, 9)
        );
    }
}
