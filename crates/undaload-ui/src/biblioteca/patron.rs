//! Un nombre con huecos para unas cuantas a la vez: «{titulo} {t}x{ee}». Lo usan Undine y el cuadro de cambiar varios nombres.

use std::collections::BTreeSet;
use std::path::Path;

use super::Ficha;
use crate::formato;

/// Lo que se puede poner entre llaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hueco {
    /// El que tiene ahora.
    Nombre,
    Titulo,
    Temporada,
    Capitulo,
    /// El puesto en la lista.
    Numero,
}

impl Hueco {
    pub const TODOS: [Self; 5] = [
        Self::Nombre,
        Self::Titulo,
        Self::Temporada,
        Self::Capitulo,
        Self::Numero,
    ];

    /// Como se escribe, en el idioma de la app. Repetida la letra, con ceros delante: «{ee}» es «03».
    pub fn escrito(self) -> &'static str {
        use undaload_idioma::Idioma;
        match (self, undaload_idioma::actual()) {
            (Self::Nombre, Idioma::Ingles) => "{name}",
            (Self::Nombre, Idioma::Chino) => "{名称}",
            (Self::Nombre, _) => "{nombre}",
            (Self::Titulo, Idioma::Ingles) => "{title}",
            (Self::Titulo, Idioma::Chino) => "{标题}",
            (Self::Titulo, _) => "{titulo}",
            (Self::Temporada, _) => "{t}",
            (Self::Capitulo, _) => "{ee}",
            (Self::Numero, _) => "{nn}",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Nombre => t!("Nombre de ahora"),
            Self::Titulo => t!("Título"),
            Self::Temporada => t!("Temporada"),
            Self::Capitulo => t!("Capítulo"),
            Self::Numero => t!("Número"),
        }
    }
}

/// Por qué no vale un patrón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoVale {
    /// Alguno de los nombres que salen no lo admite el disco.
    Nombre,
    /// Dos de la misma carpeta se llamarían igual.
    Iguales,
    /// De alguna no se sabe el capítulo o la temporada.
    SinCapitulo,
}

impl NoVale {
    pub fn dicho(self) -> &'static str {
        match self {
            Self::Nombre => {
                t!("Ese nombre no vale: no puede llevar «/» ni «:», ni empezar por un punto")
            }
            Self::Iguales => t!("Dos se llamarían igual. Añade el número o el capítulo"),
            Self::SinCapitulo => t!("De alguna no se sabe la temporada o el capítulo"),
        }
    }

    /// Lo mismo para Undine, con lo que tiene que probar.
    pub(crate) fn para_undine(self) -> &'static str {
        match self {
            Self::Nombre => {
                "Ese nombre no vale: sin barras ni dos puntos, y sin empezar por punto."
            }
            Self::Iguales => {
                "Con ese patrón dos se llamarían igual. Pon {ee}, {t} o {n} para distinguirlas."
            }
            Self::SinCapitulo => "De alguna no se sabe el capítulo: ese patrón no le vale.",
        }
    }
}

/// Su nombre de ahora sin la extensión. El punto de una carpeta es de su nombre, menos el de una app.
fn de_ahora(f: &Ficha) -> String {
    let ruta = &f.e.ruta;
    let app = undaload_sistema::es_app(ruta);
    let nombre = if f.e.paquete && !app {
        ruta.file_name()
    } else {
        ruta.file_stem()
    };
    nombre.unwrap_or_default().to_string_lossy().into_owned()
}

/// El nombre de ahora y el nuevo de cada una, en su orden. Sin dos iguales en una carpeta.
///
/// # Errors
/// Si el patrón no le vale a alguna.
pub fn aplicar(suyas: &[&Ficha], patron: &str) -> Result<Vec<(String, String)>, NoVale> {
    let mut nuevos = Vec::with_capacity(suyas.len());
    let mut ya = BTreeSet::new();
    for (i, f) in suyas.iter().enumerate() {
        let nuevo = uno(patron, f, i + 1)?;
        let nuevo = undaload_brain::acciones::nombre_nuevo(&nuevo).ok_or(NoVale::Nombre)?;
        let carpeta = f.e.ruta.parent().map(Path::to_owned);
        // Dos de distinta clase, como un vídeo y sus subtítulos, sí pueden llamarse igual.
        let clase = f.e.ruta.extension().map(|e| e.to_ascii_lowercase());
        if !ya.insert((carpeta, clase, formato::llano(&nuevo))) {
            return Err(NoVale::Iguales);
        }
        nuevos.push((de_ahora(f), nuevo));
    }
    Ok(nuevos)
}

/// Su temporada y su capítulo, si se saben.
fn que_parte(f: &Ficha) -> (Option<u32>, Option<u32>) {
    match (&f.parte, f.l.puesto) {
        (Some(p), _) => (p.temporada, Some(p.desde)),
        (None, Some((t, e))) => (Some(t), Some(e)),
        _ => (None, None),
    }
}

/// El patrón que sale de corregir el nombre de la primera: de «Silo 1x01», «Silo {t}x{ee}». Nada si ya lleva huecos o no
/// lleva su número.
pub fn de_ejemplo(escrito: &str, primera: &Ficha) -> Option<String> {
    if escrito.contains('{') {
        return None;
    }
    // Dónde está cada número, y cuál es.
    let mut numeros: Vec<(std::ops::Range<usize>, u32)> = Vec::new();
    let mut desde = None;
    for (i, c) in escrito.char_indices().chain([(escrito.len(), ' ')]) {
        match (c.is_ascii_digit(), desde) {
            (true, None) => desde = Some(i),
            (false, Some(d)) => {
                if let Ok(n) = escrito[d..i].parse()
                    && i - d <= 4
                {
                    numeros.push((d..i, n));
                }
                desde = None;
            }
            _ => {}
        }
    }
    let (temporada, episodio) = que_parte(primera);
    let (cual, letra) = episodio.map_or((1, "n"), |e| (e, "e"));
    let suyo = numeros.iter().rposition(|(_, n)| *n == cual)?;
    let hueco =
        |donde: &std::ops::Range<usize>, letra: &str| format!("{{{}}}", letra.repeat(donde.len()));
    let mut patron = escrito.to_owned();
    patron.replace_range(numeros[suyo].0.clone(), &hueco(&numeros[suyo].0, letra));
    // La temporada va delante: cambiarla después no mueve lo de detrás.
    let suya = numeros[..suyo].iter().rfind(|(_, n)| Some(*n) == temporada);
    if let Some((donde, _)) = suya.filter(|_| episodio.is_some()) {
        patron.replace_range(donde.clone(), &hueco(donde, "t"));
    }
    Some(patron)
}

fn uno(patron: &str, f: &Ficha, n: usize) -> Result<String, NoVale> {
    let (temporada, episodio) = que_parte(f);
    let numero = u32::try_from(n).ok();
    let titulo = f.obra.as_ref().map_or(f.l.titulo.as_str(), |o| o.nombre());
    let mut nombre = String::with_capacity(patron.len() + titulo.len());
    let mut resto = patron;
    // De izquierda a derecha y una vez: un título que lleve llaves no es otro hueco.
    while let Some(abre) = resto.find('{') {
        nombre.push_str(&resto[..abre]);
        let Some(cierra) = resto[abre..].find('}') else {
            break;
        };
        let hueco = &resto[abre + 1..abre + cierra];
        let ancho = hueco.len();
        let valor = match hueco {
            "titulo" | "título" | "title" | "标题" => Some(titulo.to_owned()),
            "nombre" | "name" | "名称" => Some(de_ahora(f)),
            _ if (1..=4).contains(&ancho) => {
                let de = |letra: char| hueco.chars().all(|c| c == letra);
                let cifra = match () {
                    () if de('t') => Some(temporada),
                    () if de('e') => Some(episodio),
                    () if de('n') => Some(numero),
                    () => None,
                };
                match cifra {
                    Some(valor) => {
                        let v = valor.ok_or(NoVale::SinCapitulo)?;
                        Some(format!("{v:0ancho$}"))
                    }
                    None => None,
                }
            }
            _ => None,
        };
        match valor {
            Some(v) => nombre.push_str(&v),
            // Lo que no es un hueco se queda como está escrito.
            None => nombre.push_str(&resto[abre..=abre + cierra]),
        }
        resto = &resto[abre + cierra + 1..];
    }
    nombre.push_str(resto);
    Ok(nombre)
}

/// Por dónde empezar: si todas son capítulos, como se suelen llamar; si no, como están.
pub fn de_partida(suyas: &[&Ficha]) -> String {
    let capitulo = |f: &&Ficha| f.parte.as_ref().is_some_and(|p| p.temporada.is_some());
    if !suyas.is_empty() && suyas.iter().all(capitulo) {
        format!("{} {{t}}x{{ee}}", Hueco::Titulo.escrito())
    } else {
        Hueco::Nombre.escrito().to_owned()
    }
}

/// En el orden en que se numeran: por capítulo y, si no lo son, por su nombre, con el 2 delante del 10.
pub fn en_orden(suyas: &mut [&Ficha]) {
    suyas.sort_by_cached_key(|f| {
        let parte = f.parte.as_ref().map(|p| (p.temporada, p.desde));
        (
            parte,
            crate::reproduccion::natural(&formato::llano(&de_ahora(f))),
        )
    });
}

#[cfg(test)]
mod tests {
    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::Lectura;

    fn ficha(ruta: &str) -> Ficha {
        let e = Elemento {
            ruta: ruta.into(),
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[]);
        Ficha::nueva(e, l)
    }

    fn con(rutas: &[&str], patron: &str) -> Result<Vec<String>, NoVale> {
        let fichas: Vec<Ficha> = rutas.iter().map(|r| ficha(r)).collect();
        let mut suyas: Vec<&Ficha> = fichas.iter().collect();
        en_orden(&mut suyas);
        Ok(aplicar(&suyas, patron)?
            .into_iter()
            .map(|(_, n)| n)
            .collect())
    }

    #[test]
    fn se_numeran_en_su_orden_y_con_los_ceros_que_se_pidan() {
        let fotos = ["/f/playa 10.jpg", "/f/playa 2.jpg", "/f/playa 1.jpg"];
        let hecho = con(&fotos, "Verano {nnn}").expect("vale");
        assert_eq!(hecho, ["Verano 001", "Verano 002", "Verano 003"]);
        assert_eq!(
            con(&fotos, "{n} · {nombre}").expect("vale")[2],
            "3 · playa 10"
        );
        assert_eq!(con(&fotos, "Verano"), Err(NoVale::Iguales));
        assert_eq!(con(&fotos, "a/{n}"), Err(NoVale::Nombre));
        assert_eq!(con(&fotos, "{t}x{ee}"), Err(NoVale::SinCapitulo));
        // Lo que no es un hueco no se toca.
        assert_eq!(con(&fotos, "{x} {n}").expect("vale")[0], "{x} 1");
    }

    #[test]
    fn una_serie_empieza_por_como_se_suele_llamar() {
        let rutas = [
            "/s/Caminandes.S01E02.1080p.mkv",
            "/s/Caminandes.S01E10.1080p.mkv",
        ];
        let fichas: Vec<Ficha> = rutas.iter().map(|r| ficha(r)).collect();
        let suyas: Vec<&Ficha> = fichas.iter().collect();
        let patron = de_partida(&suyas);
        let hecho = aplicar(&suyas, &patron).expect("vale");
        let nuevos: Vec<&str> = hecho.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(nuevos, ["Caminandes 1x02", "Caminandes 1x10"]);
        assert_eq!(de_partida(&[]), "{nombre}");
        // En los otros idiomas se escribe de otra manera y sale lo mismo.
        for idioma in [
            undaload_idioma::Idioma::Ingles,
            undaload_idioma::Idioma::Chino,
        ] {
            let otro = undaload_idioma::con(idioma, || aplicar(&suyas, &de_partida(&suyas)));
            assert_eq!(otro.as_ref(), Ok(&hecho));
        }
    }

    /// Se corrige el primero y los demás salen de él.
    #[test]
    fn de_uno_de_ejemplo_salen_los_demas() {
        let serie = ficha("/s/Caminandes.S01E02.1080p.mkv");
        for (escrito, patron) in [
            ("Caminandes 1x02", "Caminandes {t}x{ee}"),
            ("Caminandes S01E02", "Caminandes S{tt}E{ee}"),
            ("02 Llamigos", "{ee} Llamigos"),
            ("Caminandes 2013 - 2", "Caminandes 2013 - {e}"),
        ] {
            assert_eq!(de_ejemplo(escrito, &serie).as_deref(), Some(patron));
        }
        // Sin su número, o ya con huecos, no hay ejemplo que seguir.
        assert_eq!(de_ejemplo("Caminandes", &serie), None);
        assert_eq!(de_ejemplo("Caminandes {e} 2", &serie), None);
        let foto = ficha("/f/playa.jpg");
        assert_eq!(
            de_ejemplo("Verano 01", &foto).as_deref(),
            Some("Verano {nn}")
        );
    }

    #[test]
    fn el_video_y_sus_subtitulos_pueden_llamarse_igual() {
        let hecho = con(&["/s/a.mkv", "/s/a.srt"], "Boda").expect("no se pisan");
        assert_eq!(hecho, ["Boda", "Boda"]);
    }
}
