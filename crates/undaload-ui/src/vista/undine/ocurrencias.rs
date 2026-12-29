//! Lo que le viene bien saber a la persona de lo que ya tiene: lo que bajó y no ha abierto, el capítulo que acaba de salir,
//! la película que cabe esta noche. Cada una sale de un dato que consta, y al pulsarla lleva a ello. Recorre la
//! Biblioteca, así que solo se pregunta cuando de verdad le toca hablar.

use super::costumbres::Costumbres;
use super::dichos;
use super::emocion::{Emocion, Fuerza};
use super::iniciativa::{Accion, Ocurrencia, corto};
use super::siente;
use crate::biblioteca::{self, Clase, Ficha, repetidos};
use crate::continuar::{self, Que, Tarjeta};
use crate::formato;
use crate::hoy::{a_mano, en_privado, titulo};
use crate::state::State;

const DIA: i64 = 86_400;
/// Días sin abrir algo para echarlo de menos, y a partir de los que ya es que no se quiere.
const OLVIDADA: std::ops::Range<i64> = 20..400;
/// A partir de esta hora se piensa en qué ver, y antes de esta otra, en minutos del día, tiene que acabar.
const DE_NOCHE: std::ops::Range<i64> = 19 * 60..23 * 60;
const A_DORMIR: i64 = 24 * 60 + 30;
/// Más corto que esto no llena una noche.
const PELICULA: i64 = 50;
/// Lo que se lleva visto de algo que está casi acabado, y lo que como poco le queda.
const CASI: std::ops::Range<f32> = 0.80..0.97;
/// Con menos en la Papelera no merece la pena decirlo.
const PESA: u64 = 5 << 30;
/// Terminadas sin mirar que ya son unas cuantas.
const MUCHAS: usize = 3;

/// Con qué se cuenta una: qué es, para no repetirla, y lo que va en los huecos.
struct Hallada {
    que: String,
    /// Otra cosa que tampoco se repite: la película que ya se propuso otra noche.
    ademas: Option<String>,
    frases: &'static [&'static str],
    titulo: String,
    n: String,
    d: String,
    emocion: Emocion,
    accion: Accion,
    de: Option<&'static str>,
}

impl Hallada {
    fn nueva(
        que: String,
        frases: &'static [&'static str],
        titulo: &str,
        emocion: Emocion,
        accion: impl FnOnce(String) -> Accion,
    ) -> Self {
        let corto = corto(titulo);
        Self {
            que,
            ademas: None,
            frases,
            n: String::new(),
            d: String::new(),
            emocion: siente::de_texto(titulo).unwrap_or(emocion),
            accion: accion(corto.clone()),
            titulo: corto,
            de: None,
        }
    }
}

impl Hallada {
    /// La clase va delante de los dos puntos.
    fn de_que(&self) -> (&str, &str) {
        self.que.split_once(':').unwrap_or((&self.que, ""))
    }
}

type Busca = fn(&State, i64, &Costumbres) -> Option<Hallada>;

const TODAS: [Busca; 11] = [
    capitulo,
    olvidada,
    cabe_esta_noche,
    siguiente,
    leyendo,
    repetida,
    casi_acabada,
    manana,
    sin_estrenar,
    hace_un_ano,
    papelera,
];

/// Una que no haya contado hace poco. Cada vez empieza a buscar por otro sitio, para que no sean todas de lo mismo.
pub fn una(
    s: &State,
    ahora: i64,
    vez: usize,
    costumbres: &mut Costumbres,
    elige: &mut dyn FnMut(usize) -> usize,
) -> Option<Ocurrencia> {
    if s.preferencias.privada {
        return None;
    }
    let desde = vez + elige(TODAS.len());
    let h = (0..TODAS.len())
        .map(|i| TODAS[(desde + i) % TODAS.len()])
        .filter_map(|busca| busca(s, ahora, costumbres))
        .find(|h| {
            let (clase, cual) = h.de_que();
            costumbres.puede_proponer(clase, cual, ahora)
        })?;
    let (clase, cual) = h.de_que();
    let propone = Some((clase.to_owned(), cual.to_owned()));
    for que in std::iter::once(&h.que).chain(&h.ademas) {
        costumbres.contar(que, ahora);
    }
    let frase = undaload_idioma::rotulo(costumbres.una(h.frases, ahora, elige));
    Some(Ocurrencia {
        texto: frase
            .replace("{n}", &h.n)
            .replace("{d}", &h.d)
            .replace("{t}", &h.titulo),
        accion: Some(h.accion),
        emocion: h.emocion,
        fuerza: Fuerza::Normal,
        de: h.de,
        titulo: h.titulo,
        propone,
    })
}

/// Lo que se mira o se lee de una sentada. Un capítulo suelto se ofrece por su serie.
fn se_estrena(f: &Ficha) -> bool {
    matches!(
        f.l.clase,
        Clase::Peliculas | Clase::Videos | Clase::Libros | Clase::Comics
    )
}

fn olvidada(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |f: &Ficha| format!("olvidada:{}", f.e.id);
    let f = a_mano(s)
        .filter(|f| f.e.bajado && se_estrena(f))
        .filter(|f| OLVIDADA.contains(&((ahora - f.e.anadido) / DIA)))
        .filter(|f| !c.contado(&que(f)) && biblioteca::avance(s, f).is_none())
        .max_by_key(|f| f.e.anadido)?;
    let id = f.e.id;
    Some(Hallada {
        n: formato::cantidad(((ahora - f.e.anadido) / DIA).unsigned_abs()),
        de: Some("hace semanas que la persona bajó {t} y no lo ha abierto"),
        ..Hallada::nueva(
            que(f),
            &dichos::OLVIDADA,
            titulo(f),
            Emocion::Curiosa,
            |t| Accion::Abrir(id, t),
        )
    })
}

fn capitulo(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |r: &crate::state::Resultado| format!("capitulo:{}", r.clave());
    let r = crate::novedades::episodios(s, ahora)
        .filter(|r| !c.contado(&que(r)) && !crate::avisos_del_mac::es_de_adultos(&r.hit.title))
        .find(|r| continuar::identificar(r.hit.title.as_ref()).de_serie())?;
    let serie = continuar::identificar(r.hit.title.as_ref());
    Some(Hallada {
        de: Some("ha salido un capítulo nuevo de la serie {t}, que la persona sigue"),
        ..Hallada::nueva(
            que(r),
            &dichos::CAPITULO,
            &serie.titulo,
            Emocion::Fiesta,
            |_| Accion::Descargas,
        )
    })
}

fn manana(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let manana = formato::dia_y_hora(ahora + DIA).0;
    let que = |nombre: &str| format!("manana:{manana}:{nombre}");
    let seguidas = crate::proximos::seguidas(s);
    let una = seguidas.iter().find(|x| {
        x.sale.as_ref().is_some_and(|sale| sale.fecha == manana)
            && !c.contado(&que(&x.nombre))
            && !crate::avisos_del_mac::es_de_adultos(&x.nombre)
    })?;
    let clave = s.biblioteca.clave_de_serie(&una.nombre);
    Some(Hallada {
        de: Some("mañana sale un capítulo nuevo de la serie {t}, que la persona sigue"),
        ..Hallada::nueva(
            que(&una.nombre),
            &dichos::MANANA,
            &una.nombre,
            Emocion::Animo,
            |t| match clave {
                Some(clave) => Accion::Obra(clave, t),
                None => Accion::Descargas,
            },
        )
    })
}

fn cabe_esta_noche(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let (dia, hora) = formato::dia_y_hora(ahora);
    let (h, m) = hora.split_once(':')?;
    let ya = h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?;
    if !DE_NOCHE.contains(&ya) {
        return None;
    }
    let que = |f: &Ficha| format!("cabe:{}", f.e.id);
    let dura = |f: &Ficha| {
        let minutos = s
            .biblioteca
            .saber
            .detalle(&f.obra.as_ref()?.clave)?
            .minutos?;
        let minutos = i64::from(minutos);
        (minutos >= PELICULA && ya + minutos <= A_DORMIR).then_some(minutos)
    };
    // Una por noche es una propuesta; dos, una cartelera.
    let esta = format!("cabe:{dia}");
    if c.contado(&esta) {
        return None;
    }
    let (f, minutos) = a_mano(s)
        .filter(|f| f.l.clase == Clase::Peliculas && !c.contado(&que(f)))
        .filter_map(|f| Some((f, dura(f)?)))
        .filter(|(f, _)| biblioteca::avance(s, f).is_none())
        .max_by_key(|(f, _)| f.e.anadido)?;
    let id = f.e.id;
    Some(Hallada {
        d: formato::duracion(minutos.unsigned_abs() * 60),
        ademas: Some(que(f)),
        de: Some("es de noche y a la persona le da tiempo a ver entera la película {t}"),
        ..Hallada::nueva(esta, &dichos::CABE, titulo(f), Emocion::Espera, |t| {
            Accion::Abrir(id, t)
        })
    })
}

fn repetida(s: &State, _: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |id: i64| format!("repetida:{id}");
    repetidos::vigentes(s).into_iter().find_map(|g| {
        let f = s.biblioteca.ficha(g.elementos.first()?.id)?;
        if f.adulta || en_privado(s, f) || c.contado(&que(f.e.id)) {
            return None;
        }
        Some(Hallada {
            n: g.elementos.len().to_string(),
            de: Some("la persona tiene {t} repetido y ocupa sitio de más"),
            ..Hallada::nueva(
                que(f.e.id),
                &dichos::REPETIDA,
                titulo(f),
                Emocion::Doble,
                |_| Accion::Repetidos,
            )
        })
    })
}

/// Las que se pueden seguir viendo, con su archivo a mano.
fn tarjetas(s: &State) -> impl Iterator<Item = &Tarjeta> {
    s.continuar
        .tarjetas
        .iter()
        .filter(|t| !t.adulta && !t.de_audio)
        .filter(|t| {
            let suya = t.sitio.as_ref().map(|x| x.id.as_str());
            suya.is_some_and(|id| !crate::fuera::se_pidio_en_privado(s, id))
        })
}

fn siguiente(s: &State, _: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |t: &Tarjeta| format!("siguiente:{}:{:?}", t.obra, t.capitulo);
    let t = tarjetas(s)
        .find(|t| matches!(t.que, Que::Siguiente { salta: false }) && !c.contado(&que(t)))?;
    Some(Hallada {
        de: Some("la persona ya tiene el siguiente capítulo de la serie {t}"),
        ..Hallada::nueva(
            que(t),
            &dichos::SIGUIENTE,
            &t.titulo,
            Emocion::Cine,
            |corto| Accion::Continuar(t.obra.clone(), corto),
        )
    })
}

fn casi_acabada(s: &State, _: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |t: &Tarjeta| format!("casi:{}:{:?}", t.obra, t.capitulo);
    let t = tarjetas(s)
        .find(|t| t.visto().is_some_and(|v| CASI.contains(&v)) && !c.contado(&que(t)))?;
    let Que::AMedias {
        segundo,
        duracion: Some(dura),
    } = t.que
    else {
        return None;
    };
    Some(Hallada {
        // En minutos enteros: nadie cuenta los segundos.
        d: formato::duracion((((dura - segundo) / 60.0).ceil().max(1.0) * 60.0) as u64),
        de: Some("a la persona le queda muy poco para acabar {t}"),
        ..Hallada::nueva(que(t), &dichos::CASI, &t.titulo, Emocion::Animo, |corto| {
            Accion::Continuar(t.obra.clone(), corto)
        })
    })
}

fn leyendo(s: &State, _: i64, c: &Costumbres) -> Option<Hallada> {
    let que = |f: &Ficha| format!("leyendo:{}", f.e.id);
    let f = a_mano(s)
        .filter(|f| matches!(f.l.clase, Clase::Libros | Clase::Comics) && !c.contado(&que(f)))
        .find(|f| biblioteca::avance(s, f).is_some_and(|a| (0.02..0.98).contains(&a)))?;
    let id = f.e.id;
    Some(Hallada {
        de: Some("la persona tiene {t} a medio leer"),
        ..Hallada::nueva(que(f), &dichos::LEYENDO, titulo(f), Emocion::Lectura, |t| {
            Accion::Abrir(id, t)
        })
    })
}

fn hace_un_ano(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let hoy = formato::dia_y_hora(ahora).0;
    let (ano, resto) = hoy.split_once('-')?;
    let entonces = format!("{}-{resto}", ano.parse::<i64>().ok()? - 1);
    let que = |f: &Ficha| format!("ano:{}", f.e.id);
    let f = a_mano(s)
        // Primero lo barato: decir el día de cada una cuesta.
        .filter(|f| f.e.bajado && (364..=367).contains(&((ahora - f.e.anadido) / DIA)))
        .find(|f| formato::dia_y_hora(f.e.anadido).0 == entonces && !c.contado(&que(f)))?;
    let id = f.e.id;
    Some(Hallada {
        de: Some("hoy hace un año que la persona bajó {t}"),
        ..Hallada::nueva(
            que(f),
            &dichos::HACE_UN_ANO,
            titulo(f),
            Emocion::Fiesta,
            |t| Accion::Abrir(id, t),
        )
    })
}

fn sin_estrenar(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let cuantas = crate::sin_ver::cuantas(s);
    let que = format!("sin-estrenar:{}", formato::dia_y_hora(ahora).0);
    (cuantas >= MUCHAS && !c.contado(&que)).then(|| Hallada {
        n: formato::cantidad(cuantas as u64),
        de: Some("han terminado varias descargas y la persona no las ha mirado"),
        ..Hallada::nueva(que, &dichos::SIN_ESTRENAR, "", Emocion::Sorpresa, |_| {
            Accion::Descargas
        })
    })
}

fn papelera(s: &State, ahora: i64, c: &Costumbres) -> Option<Hallada> {
    let (_, bytes) = biblioteca::despejar::en_la_papelera(s);
    // Una vez a la semana.
    let que = format!("papelera:{}", ahora / (7 * DIA));
    (bytes >= PESA && !c.contado(&que)).then(|| Hallada {
        d: formato::tamano(bytes),
        de: Some("la Papelera de la app ocupa mucho y convendría vaciarla"),
        ..Hallada::nueva(que, &dichos::PAPELERA, "", Emocion::Barre, |_| {
            Accion::Papelera
        })
    })
}
