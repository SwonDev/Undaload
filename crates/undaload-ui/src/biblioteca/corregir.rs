//! Lo que la persona dice de lo suyo: «no es esta», visto o sin ver, las estrellas. Manda sobre lo que se haya leído
//! o averiguado, y no toca los archivos.

use std::path::Path;
use std::sync::Arc;

use rune::TextEdit;
use undaload_engines::store::Apuntada;
use undaload_sources::fichas::detalle::{Candidata, Que};

use super::acciones::{Cuadro, Vuelta, cuadro};
use super::averiguar::{self, apuntar};
use super::calculo::{MUCHAS, Preparado};
use super::obras::{self, clave_de_archivo, clave_de_marca, clave_dicha};
use super::{Clase, Ficha, Noticia, poner_al_dia};
use crate::errores::Sujeto;
use crate::runtime::Evento;

use crate::state::{Dialogo, State, Tono};

/// Lo que se está corrigiendo.
#[derive(Clone, Debug)]
pub struct Correccion {
    pub ids: Vec<i64>,
    /// Lo que se leyó: lo que venga después con ese nombre se corrige solo.
    pub leida: Option<String>,
    pub titulo: TextEdit,
    pub año: TextEdit,
    /// Solo si es uno: «1x03».
    pub parte: Option<TextEdit>,
    pub serie: bool,
    /// Lo último que se buscó. Nada si su título no sale solo y aún no se ha dicho que se busque.
    pub buscado: Option<(String, bool)>,
}

/// «No es esta…»: propone lo que hay, y busca entre cuáles elegir.
pub fn proponer(s: &mut State, ids: &[i64]) {
    let Some(f) = ids.first().and_then(|id| s.biblioteca.ficha(*id)) else {
        return;
    };
    if super::suyos::es_de(f.l.clase) {
        return super::suyos::proponer(s, ids);
    }
    let serie = f.l.clase == Clase::Series;
    let (titulo, año) = match &f.obra {
        Some(o) => (o.nombre().to_owned(), o.año),
        None => (f.l.titulo.clone(), None),
    };
    let callada = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .any(|f| !averiguar::sale_sola(s, f));
    let parte = (ids.len() == 1).then(|| {
        let dicha = f.parte.map(|p| p.clave());
        TextEdit::new(dicha.unwrap_or_default())
    });
    // De una serie o de todas las copias se corrige el nombre leído, y así lo hereda lo que llegue mañana.
    let leida = (ids.len() > 1)
        .then(|| f.l.obra.as_ref().map(|o| o.clave.clone()))
        .flatten();
    let c = Correccion {
        ids: ids.to_vec(),
        leida,
        titulo: TextEdit::new(titulo),
        año: TextEdit::new(año.map(|a| a.to_string()).unwrap_or_default()),
        parte,
        serie,
        buscado: None,
    };
    cuadro(s, Cuadro::Obra(Box::new(c)));
    if !callada {
        buscar(s);
    }
}

fn abierta(s: &mut State) -> Option<&mut Correccion> {
    match &mut s.dialogo {
        Some(Dialogo::Biblioteca(Cuadro::Obra(c))) => Some(c),
        _ => None,
    }
}

/// Lo escribe en el cuadro que hay abierto, y busca las que se llaman así.
pub(crate) fn escribir(s: &mut State, titulo: &str, año: &str) {
    if titulo.is_empty() && año.is_empty() {
        return;
    }
    if let Some(c) = abierta(s) {
        if !titulo.is_empty() {
            c.titulo = TextEdit::new(titulo);
        }
        if !año.is_empty() {
            c.año = TextEdit::new(año);
        }
        c.buscado = None;
        buscar(s);
    }
}

/// Es una serie, o es una película.
pub fn cambiar_que(s: &mut State, serie: bool) {
    if let Some(c) = abierta(s) {
        c.serie = serie;
        if c.buscado.is_some() {
            buscar(s);
        }
    }
}

/// Lo ha pedido la persona: también si no ha cambiado lo escrito, que antes pudo fallar la red.
pub fn buscar_otra_vez(s: &mut State) {
    if let Some(c) = abierta(s) {
        c.buscado = None;
        buscar(s);
    }
}

/// Busca las que se llaman como se ha escrito.
pub fn buscar(s: &mut State) {
    let Some(c) = abierta(s) else { return };
    let pedido = (c.titulo.text.trim().to_owned(), c.serie);
    if c.buscado.as_ref() == Some(&pedido) {
        return;
    }
    c.buscado = Some(pedido.clone());
    let que = if pedido.1 { Que::Serie } else { Que::Pelicula };
    averiguar::buscar_candidatas(s, &pedido.0, que);
}

/// Se ha elegido una de las públicas.
pub fn elegir(s: &mut State, candidata: &Candidata) {
    let c = candidata.clone();
    aplicar(s, &c.nombre, c.año, Some(c.id));
}

/// Se guarda lo escrito.
pub fn guardar(s: &mut State) {
    let Some(c) = abierta(s) else { return };
    let (titulo, año) = (
        c.titulo.text.trim().to_owned(),
        c.año.text.trim().parse().ok(),
    );
    if titulo.is_empty() {
        return;
    }
    aplicar(s, &titulo, año, None);
}

/// No es ninguna obra: es un vídeo suyo.
pub fn no_es_ninguna(s: &mut State) {
    aplicar(s, "", None, None);
}

fn aplicar(s: &mut State, titulo: &str, año: Option<u16>, elegida: Option<String>) {
    let Some(Dialogo::Biblioteca(Cuadro::Obra(c))) = s.dialogo.take() else {
        return;
    };
    let destino = if titulo.is_empty() {
        String::new()
    } else {
        clave_dicha(titulo, año, c.serie)
    };
    let parte = c
        .parte
        .as_ref()
        .filter(|_| c.serie)
        .and_then(|p| escrita(&p.text));
    if c.serie && c.parte.is_some() && parte.is_none() && !titulo.is_empty() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Di qué episodio es: 1x03, o su número"),
        );
        cuadro(s, Cuadro::Obra(c));
        return;
    }
    let va_con = match &parte {
        Some(p) => format!("{destino}#{p}"),
        None => destino.clone(),
    };
    // Las claves que se corrigen: el nombre leído o, si es uno solo o venían de nombres distintos, cada archivo.
    let mut claves: Vec<String> = Vec::new();
    for id in &c.ids {
        let Some(f) = s.biblioteca.ficha(*id) else {
            continue;
        };
        let suya = f.l.obra.as_ref().map(|o| o.clave.clone());
        let clave = match (c.leida.is_some(), suya) {
            (true, Some(leida)) => leida,
            _ => clave_de_archivo(f),
        };
        if !claves.contains(&clave) {
            claves.push(clave);
        }
    }
    let mut antes = Vec::new();
    for clave in &claves {
        antes.push(como_estaba(s, clave));
        let (va_con, titulo) = (va_con.clone(), titulo.to_owned());
        apuntar(s, clave, |a| {
            a.va_con = Some(va_con);
            a.titulo = (!titulo.is_empty()).then_some(titulo);
            a.año = año;
        });
    }
    if !destino.is_empty() {
        if !claves.contains(&destino) {
            antes.push(como_estaba(s, &destino));
        }
        // Lo averiguado era de la otra.
        Arc::make_mut(&mut s.biblioteca.saber)
            .averiguadas
            .remove(&destino);
        s.biblioteca.averiguando.fallo_olvidado(&destino);
        apuntar(s, &destino, |a| {
            a.elegida = elegida;
            a.ficha = None;
            a.preguntada = 0;
        });
    }
    s.biblioteca.vueltas.push(Vuelta::Obras(antes));
    s.avisar(
        Tono::Bien,
        if titulo.is_empty() {
            t!("Ya no cuenta como una obra").to_owned()
        } else {
            tf!("Ahora va en «{titulo}»")
        },
    );
    juntar(s, &destino);
}

/// «1x03», «s1e3», «12»: qué parte es, como se guarda.
fn escrita(texto: &str) -> Option<String> {
    let llano = texto
        .trim()
        .to_lowercase()
        .replace(['s', 't', ' '], "")
        .replace('e', "x");
    let numero = |n: &str| n.parse::<u32>().ok().filter(|n| *n < 100_000);
    match llano.split_once('x') {
        Some(("", e)) => Some(numero(e)?.to_string()),
        Some((t, e)) => Some(format!("{}x{}", numero(t)?, numero(e)?)),
        None => Some(numero(&llano)?.to_string()),
    }
}

pub(super) fn como_estaba(s: &State, clave: &str) -> Apuntada {
    let suya = s.biblioteca.saber.apuntadas.get(clave).cloned();
    suya.unwrap_or_else(|| Apuntada {
        clave: clave.to_owned(),
        ..Apuntada::default()
    })
}

/// Junta otra vez todo aquí mismo: lo corregido se ve en el acto. Si se estaba dentro de la de antes, se va con ella.
///
/// Con miles se junta aparte, y se ve en cuanto está.
fn juntar(s: &mut State, destino: &str) {
    let b = &s.biblioteca;
    let (de, saber) = (Arc::clone(&b.fichas), Arc::clone(&b.saber));
    let destino = destino.to_owned();
    let hacer = move || {
        let mut fichas: Vec<Ficha> = de.iter().map(|f| Ficha::clone(f)).collect();
        obras::unir(&mut fichas, &saber);
        Juntadas {
            preparado: Preparado::de(fichas),
            de,
            destino,
        }
    };
    if s.biblioteca.fichas.len() <= MUCHAS {
        return poner_juntadas(s, hacer());
    }
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        if let Ok(j) = tokio::task::spawn_blocking(hacer).await {
            buzon.enviar(Evento::Biblioteca(Noticia::Juntadas(Box::new(j))));
        }
    });
}

/// Las fichas, juntadas otra vez.
pub struct Juntadas {
    preparado: Preparado,
    /// De cuáles salen: si ya hay otras, no valen.
    de: Arc<Vec<Arc<Ficha>>>,
    destino: String,
}

pub(super) fn recibir(s: &mut State, j: Juntadas) {
    if Arc::ptr_eq(&j.de, &s.biblioteca.fichas) {
        poner_juntadas(s, j);
    } else {
        juntar(s, &j.destino);
    }
}

fn poner_juntadas(s: &mut State, j: Juntadas) {
    let Juntadas {
        preparado,
        de,
        destino,
    } = j;
    let antes = s.biblioteca.poner(preparado);
    s.entorno.lanzar(async move { drop((antes, de)) });
    let b = &mut s.biblioteca;
    if let Some(g) = &b.dentro
        && g.clave.contains(':')
        && !b.fichas.iter().any(|f| f.es_de(&g.clave))
    {
        b.dentro = b
            .fichas
            .iter()
            .find(|f| {
                f.obra
                    .as_ref()
                    .is_some_and(|o| o.clave == destino && o.serie)
            })
            .and_then(|f| f.junta());
    }
    poner_al_dia(s);
    averiguar::seguir(s);
}

/// Vuelve a dejar lo apuntado como estaba.
pub(super) fn deshacer(s: &mut State, antes: Vec<Apuntada>) {
    for mut a in antes {
        let clave = a.clave.clone();
        let puesta = s.biblioteca.saber.apuntadas.get(&clave);
        if puesta.and_then(|p| p.elegida.as_ref()) != a.elegida.as_ref() {
            // Lo averiguado es de la que se deja: se pregunta otra vez.
            Arc::make_mut(&mut s.biblioteca.saber)
                .averiguadas
                .remove(&clave);
            s.biblioteca.averiguando.fallo_olvidado(&clave);
            a.preguntada = 0;
        }
        apuntar(s, &clave, |x| *x = a);
    }
    juntar(s, "");
    super::suyos::releer(s);
}

/// ¿Están todos vistos?
pub fn vistos(s: &State, ids: &[i64]) -> bool {
    let b = &s.biblioteca;
    ids.iter()
        .filter_map(|id| b.ficha(*id))
        .all(|f| super::avance(s, f).is_some_and(|a| a >= 1.0))
}

/// De una a cinco estrellas; las mismas otra vez, ninguna.
pub fn puntuar(s: &mut State, ids: &[i64], estrellas: u8) {
    let ya = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .all(|f| estrellas_de(s, f) == Some(estrellas));
    let quedan = (!ya && (1..=5).contains(&estrellas)).then_some(estrellas);
    marcar(s, ids, |a| a.estrellas = quedan);
}

pub fn estrellas_de(s: &State, f: &Ficha) -> Option<u8> {
    s.biblioteca.marca(f)?.estrellas
}

/// Con qué se apuntan las estrellas de un archivo y las que tiene, aunque aún no esté en la Biblioteca.
pub(crate) fn clave_y_estrellas(
    s: &State,
    f: Option<&Ficha>,
    ruta: &Path,
    tamano: u64,
) -> (String, Option<u8>) {
    if let Some(f) = f {
        return (clave_de_marca(f), estrellas_de(s, f));
    }
    let clave = obras::clave_de(ruta, tamano);
    let suya = s.biblioteca.saber.apuntadas.get(&clave);
    let estrellas = suya.and_then(|a| a.estrellas);
    (clave, estrellas)
}

/// Pone o quita de golpe las estrellas que se traen de otra app: de cada una, su clave, las que tiene y las que pasa a
/// tener. La que ya no tenga esas se deja como está.
pub(crate) fn traer_estrellas(s: &mut State, cuales: &[(String, Option<u8>, Option<u8>)]) {
    let saber = &s.biblioteca.saber.apuntadas;
    let cambian: Vec<(String, Option<u8>)> = cuales
        .iter()
        .filter(|(clave, tiene, _)| saber.get(clave).and_then(|a| a.estrellas) == *tiene)
        .map(|(clave, _, pasan)| (clave.clone(), *pasan))
        .collect();
    if cambian.is_empty() {
        return;
    }
    averiguar::apuntar_todas(s, &cambian, |a, estrellas| a.estrellas = *estrellas);
    s.biblioteca.sucia = true;
    poner_al_dia(s);
}

fn marcar(s: &mut State, ids: &[i64], cambio: impl Fn(&mut Apuntada)) {
    let mut claves: Vec<String> = Vec::new();
    for f in ids.iter().filter_map(|id| s.biblioteca.ficha(*id)) {
        let clave = clave_de_marca(f);
        // Dos copias del mismo episodio son una sola marca.
        if !claves.contains(&clave) {
            claves.push(clave);
        }
    }
    let antes = claves.iter().map(|c| como_estaba(s, c)).collect();
    for clave in &claves {
        apuntar(s, clave, &cambio);
    }
    s.biblioteca.vueltas.push(Vuelta::Obras(antes));
    s.biblioteca.sucia = true;
    poner_al_dia(s);
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::Lectura;

    #[test]
    fn con_miles_se_corrige_aparte_y_no_se_pierde_lo_pulsado() {
        let mut s = State::default();
        let fichas: Vec<Ficha> = (1..=MUCHAS as i64 + 1)
            .map(|id| {
                let ruta = PathBuf::from(format!("/yo/Silo/Silo.S01E{id:04}.mkv"));
                let l = Lectura::de(&ruta, false, &["/yo".into()]);
                let e = Elemento {
                    id,
                    ruta,
                    ..Elemento::default()
                };
                Ficha::nueva(e, l)
            })
            .collect();
        s.biblioteca.poner_fichas(Arc::new(fichas));
        let titulo = |s: &State| {
            let suya = s.biblioteca.ficha(1).and_then(|f| f.obra.as_ref());
            suya.map(|o| o.titulo.clone())
        };
        assert_eq!(titulo(&s).as_deref(), Some("Silo"));
        let otra = Apuntada {
            clave: "serie:silo".into(),
            va_con: Some("serie:otra".into()),
            titulo: Some("Otra".into()),
            ..Apuntada::default()
        };
        let saber = Arc::make_mut(&mut s.biblioteca.saber);
        saber.apuntadas.insert(otra.clave.clone(), otra);
        juntar(&mut s, "serie:otra");
        assert_eq!(titulo(&s).as_deref(), Some("Silo"), "no se para a juntar");
        s.biblioteca.retocar(&[1], |e| e.favorito = true);
        let limite = Instant::now() + Duration::from_secs(30);
        while titulo(&s).as_deref() != Some("Otra") {
            assert!(Instant::now() < limite, "no acaba de juntarse");
            std::thread::sleep(Duration::from_millis(1));
            crate::runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        }
        assert!(s.biblioteca.ficha(1).is_some_and(|f| f.e.favorito));
    }
}
