//! Lo que a la ficha abierta le falta y su fuente no da: de qué va, quién la hizo, dónde funciona. Se pregunta en las fichas públicas, con
//! el título, el autor y el año ya reconocidos y nada más: el nombre del archivo no sale. De lo de adultos no se pregunta nada.

mod en_la_web;

use std::time::Duration;

use undaload_brain::rellenar::{Hueco, Obra};
use undaload_sources::Category;
use undaload_sources::fichas::detalle::{Cosa, Detalle};
use undaload_sources::fichas::fila::{self, DeLaLista, Sabido};
use undaload_sources::por_dentro::{self, PorDentro, Que};

pub(crate) use en_la_web::EnLaWeb;

use crate::consultor::InfraRed;
use crate::state::{Resultado, State};
use crate::vista::vistazo::Contenido;

/// La ficha ya está abierta con lo suyo: esto llega cuando llega.
const PLAZO: Duration = Duration::from_secs(20);

/// Por qué obras preguntar. Nada si no se ha reconocido ninguna, es de adultos o la persona no deja preguntar qué es cada obra.
pub(crate) fn de(s: &State, r: &Resultado) -> Vec<DeLaLista> {
    let adultos = r.hit.category == Category::Adult
        || s.es_de_busqueda_de_adultos(&r.clave())
        || crate::avisos_del_mac::es_de_adultos(&r.hit.title);
    let se_puede = s.preferencias.datos_publicos && crate::biblioteca::averiguar::hay_salida(s);
    if adultos || !se_puede {
        return Vec::new();
    }
    como_se_llama(r)
}

/// Con qué buscar en la web lo que no digan las fichas.
pub(crate) fn en_la_web(s: &State, obras: &[DeLaLista]) -> Option<EnLaWeb> {
    (!obras.is_empty()).then(|| EnLaWeb::de(s)).flatten()
}

fn como_se_llama(r: &Resultado) -> Vec<DeLaLista> {
    let cosa = match r.hit.category {
        Category::Movies => Cosa::Pelicula,
        Category::Tv | Category::Anime => Cosa::Serie,
        Category::Libros => Cosa::Libro,
        Category::Music => Cosa::Disco,
        Category::Games => Cosa::Juego,
        Category::Programas => Cosa::Programa,
        _ => return Vec::new(),
    };
    // Lo que publica una plataforma de vídeo lo cuenta ella, y no es la obra que se llama igual.
    if r.hit.video.is_some() {
        return Vec::new();
    }
    let titulo = r.ficha.titulo.trim();
    let año = r.ficha.año.and_then(|a| u16::try_from(a).ok());
    let una = |titulo: &str, autor: Option<&str>| DeLaLista {
        titulo: titulo.trim().to_owned(),
        autor: autor.map(|a| a.trim().to_owned()),
        año,
        cosa,
    };
    let autor = crate::procedencia::de(r).autor;
    let salen = match (cosa, autor) {
        (Cosa::Libro | Cosa::Disco, Some(autor)) => vec![una(titulo, Some(&autor))],
        // «Autor - Título» y «Título - Autor» se escriben por igual. Vale la que confirme la ficha.
        (Cosa::Libro | Cosa::Disco, None) => {
            let partes: Vec<&str> = titulo
                .split(" - ")
                .filter(|p| !p.trim().is_empty())
                .collect();
            match partes.as_slice() {
                [] => Vec::new(),
                [sola] => vec![una(sola, None)],
                [primera, .., ultima] => {
                    vec![una(ultima, Some(primera)), una(primera, Some(ultima))]
                }
            }
        }
        _ => vec![una(titulo, None)],
    };
    salen.into_iter().filter(|o| !o.titulo.is_empty()).collect()
}

/// ¿Le falta contar de qué va?
fn le_falta(hay: &PorDentro) -> bool {
    !hay.textos
        .iter()
        .any(|(que, _)| matches!(que, Que::DeQueVa | Que::Cuenta))
}

/// Lo que se va sabiendo.
pub(crate) enum Llega<'a> {
    /// Hay más que enseñar.
    Mas(&'a Contenido),
    /// Su ficha dice que es para adultos.
    EsDeAdultos,
}

/// Pone en lo que se enseña lo que falta, primero de las fichas públicas y, si ninguna lo cuenta, de la web, y lo cuenta con `avisar`.
/// Nada si no se sabe sin duda cuál es. De lo que resulte ser para adultos no se busca en la web.
pub(crate) async fn completar(
    infra: &InfraRed,
    obras: &[DeLaLista],
    en_la_web: Option<&EnLaWeb>,
    mut hay: Contenido,
    avisar: impl Fn(Llega<'_>),
) {
    if obras.is_empty() || !le_falta(&hay.dentro) {
        return;
    }
    let Some(red) = infra.transporte_de_obras() else {
        return;
    };
    let sabido = fila::de_varias(red.as_ref(), obras, PLAZO).await;
    if let Some(d) = la_que_es(&sabido) {
        let lo_dice = crate::por_su_ficha::lo_dice(d);
        let de_adultos = d.para_adultos || lo_dice;
        if lo_dice {
            avisar(Llega::EsDeAdultos);
        }
        if let Some(nuevo) = con(&hay, por_dentro::de_una_obra(d)).await {
            avisar(Llega::Mas(&nuevo));
            hay = nuevo;
        }
        if de_adultos {
            return;
        }
    }
    let Some(web) = en_la_web.filter(|_| le_falta(&hay.dentro)) else {
        return;
    };
    let Some(obra) = la_buscada(obras, &sabido) else {
        return;
    };
    let ya = |cual: &str| hay.dentro.datos.iter().any(|(nombre, _)| *nombre == cual);
    let faltan = [
        Some(Hueco::DeQueVa),
        (!ya("Año")).then_some(Hueco::Fecha),
        (!ya("Autor") && !ya("La dirige")).then_some(Hueco::Quien),
    ];
    let faltan: Vec<Hueco> = faltan.into_iter().flatten().collect();
    let dicho = web.averiguar(&obra, &faltan).await;
    if !dicho.is_empty()
        && let Some(nuevo) = con(&hay, en_la_web::como_ficha(dicho)).await
    {
        avisar(Llega::Mas(&nuevo));
    }
}

async fn con(hay: &Contenido, de_fuera: PorDentro) -> Option<Contenido> {
    let dentro = con_lo_que_falta(hay.dentro.clone(), de_fuera);
    let del_autor = hay.del_autor.clone();
    // Lee lo escrito: fuera del hilo de la interfaz.
    let nuevo = tokio::task::spawn_blocking(move || Contenido::de(dentro, del_autor))
        .await
        .ok()?;
    Some(Contenido {
        texto: hay.texto.clone(),
        archivos: hay.archivos.clone(),
        imagenes: hay.imagenes.clone(),
        audio: hay.audio.clone(),
        video: hay.video.clone(),
        ..nuevo
    })
}

/// Qué obra buscar en la web: la que han reconocido las fichas o, si no hay ninguna que se llame así, la única manera de leer el
/// título. Si se llaman así varias, la web tampoco diría cuál es.
fn la_buscada(obras: &[DeLaLista], sabido: &[Sabido]) -> Option<Obra> {
    let que_es = |cosa: Cosa| {
        match cosa {
            Cosa::Serie => "serie",
            Cosa::Pelicula => "película",
            Cosa::Libro => "libro",
            Cosa::Disco => "disco",
            Cosa::Juego => "videojuego",
            Cosa::Programa => "programa",
        }
        .to_owned()
    };
    let primera = obras.first()?;
    if let Some(d) = la_que_es(sabido) {
        return Some(Obra {
            titulo: d.titulo().to_owned(),
            que_es: que_es(primera.cosa),
            año: d.año,
            autor: d.autores.iter().chain(&d.direccion).next().cloned(),
        });
    }
    let sola = obras.len() == 1 && matches!(sabido, [Sabido::NoConsta | Sabido::SinMirar]);
    sola.then(|| Obra {
        titulo: primera.titulo.clone(),
        que_es: que_es(primera.cosa),
        año: primera.año,
        autor: primera.autor.clone(),
    })
}

/// La única que ha salido. Si las dos maneras de leer el título dan una, no se sabe cuál es.
fn la_que_es(sabido: &[Sabido]) -> Option<&Detalle> {
    let mut suyas = sabido.iter().filter_map(|s| match s {
        Sabido::Es(d) => Some(d.as_ref()),
        _ => None,
    });
    let una = suyas.next()?;
    suyas.all(|otra| otra.id == una.id).then_some(una)
}

/// Lo que ya dice su fuente manda.
fn con_lo_que_falta(mut hay: PorDentro, de_fuera: PorDentro) -> PorDentro {
    if le_falta(&hay) {
        hay.textos.extend(de_fuera.textos);
    }
    if hay.reparto.is_empty() {
        hay.reparto = de_fuera.reparto;
    }
    hay.licencia = hay.licencia.or(de_fuera.licencia);
    for (nombre, valor) in de_fuera.datos {
        if !hay.datos.iter().any(|(ya, _)| *ya == nombre) {
            hay.datos.push((nombre, valor));
        }
    }
    hay.segun.extend(de_fuera.segun);
    hay
}

#[cfg(test)]
mod pruebas {
    use std::sync::Arc;

    use undaload_sources::explorar::Escrito;

    use super::*;

    fn suyas(titulo: &str, categoria: Category) -> Vec<(String, Option<String>, Option<u16>)> {
        let de_muestra = undaload_sources::source::SourceKind::DE_MUESTRA;
        let mut r = crate::escenas::resultado(titulo, de_muestra, categoria, 1, 1);
        r.hit.category = categoria;
        r.ficha = undaload_sources::obra::leer(titulo, categoria);
        let salen = como_se_llama(&r).into_iter();
        salen.map(|o| (o.titulo, o.autor, o.año)).collect()
    }

    #[test]
    fn de_un_libro_se_prueban_las_dos_maneras_de_escribirlo() {
        let salen = suyas("Brandon Sanderson - El imperio final", Category::Libros);
        let como = |t: &str, a: &str| (t.to_owned(), Some(a.to_owned()), None);
        assert_eq!(
            salen,
            [
                como("El imperio final", "Brandon Sanderson"),
                como("Brandon Sanderson", "El imperio final"),
            ]
        );
        assert_eq!(
            suyas("Caligari (1920) 720p", Category::Movies)[0].2,
            Some(1920)
        );
        assert!(suyas("Llama 3", Category::Modelos).is_empty());
    }

    #[test]
    fn lo_de_su_fuente_no_se_pisa() {
        let con = |cuenta: &str, pagina: &str| PorDentro {
            textos: vec![(Que::DeQueVa, Escrito::de_markdown(cuenta))],
            datos: vec![("Páginas", pagina.to_owned())],
            ..PorDentro::default()
        };
        let junto = con_lo_que_falta(con("Lo suyo.", "300"), con("Lo de fuera.", "280"));
        assert_eq!(junto, con("Lo suyo.", "300"));
        let de_nada = con_lo_que_falta(PorDentro::default(), con("Lo de fuera.", "280"));
        assert_eq!(de_nada, con("Lo de fuera.", "280"));
    }

    /// Con dos maneras de leer el título, o varias que se llaman igual, la web no sacaría de dudas.
    #[test]
    fn en_la_web_solo_se_busca_la_que_se_sabe_cual_es() {
        let una = |titulo: &str| DeLaLista {
            titulo: titulo.to_owned(),
            autor: Some("Nadie".to_owned()),
            año: None,
            cosa: Cosa::Libro,
        };
        let sale = la_buscada(&[una("Mareas")], &[Sabido::NoConsta]).expect("esa");
        assert_eq!(
            (sale.titulo.as_str(), sale.que_es.as_str()),
            ("Mareas", "libro")
        );
        assert_eq!(
            la_buscada(&[una("Mareas")], &[Sabido::Varias(Vec::new())]),
            None
        );
        let dos = [una("Mareas"), una("Nadie")];
        assert_eq!(
            la_buscada(&dos, &[Sabido::NoConsta, Sabido::NoConsta]),
            None
        );
    }

    #[test]
    fn si_salen_dos_distintas_no_vale_ninguna() {
        let una = |id: &str| {
            Sabido::Es(Arc::new(Detalle {
                id: id.to_owned(),
                ..Detalle::default()
            }))
        };
        assert!(la_que_es(&[una("wd:Q1"), Sabido::NoConsta]).is_some());
        assert!(la_que_es(&[una("wd:Q1"), una("wd:Q2")]).is_none());
        assert!(la_que_es(&[Sabido::SinMirar]).is_none());
    }
}
