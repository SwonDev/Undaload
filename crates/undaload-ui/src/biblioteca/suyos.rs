//! «Corregir título y autor…»: un libro, un cómic o un disco que el archivo dice mal. Lo escrito se apunta aparte y manda
//! sobre lo que diga el archivo, que no se toca; quitarlo lo deja como estaba.

use rune::TextEdit;
use undaload_engines::store::Apuntada;
use undaload_sources::fichas::ediciones::{self, Edicion};

use super::acciones::{Cuadro, Vuelta, apilar, cuadro};
use super::averiguar::{self, apuntar};
use super::lectura::{DeSi, Grupo};
use super::obras::clave_de_archivo;
use super::{Clase, Ficha, Noticia};
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Lo que se está corrigiendo.
#[derive(Clone, Debug)]
pub struct Correccion {
    pub ids: Vec<i64>,
    pub clase: Clase,
    /// El título de un libro o de un disco; de un cómic, el de su serie.
    pub titulo: TextEdit,
    pub autor: TextEdit,
    /// La serie de un libro.
    pub saga: TextEdit,
    pub numero: TextEdit,
    /// Lo que se ha buscado, y lo que ha salido cuando llega.
    pub buscado: Option<String>,
    pub hallados: Option<Result<Vec<Edicion>, String>>,
}

/// ¿Se corrige por aquí?
pub fn es_de(clase: Clase) -> bool {
    matches!(clase, Clase::Libros | Clase::Comics | Clase::Musica)
}

/// Propone lo que ya se sabe.
pub fn proponer(s: &mut State, ids: &[i64]) {
    let Some(f) = ids.first().and_then(|id| s.biblioteca.ficha(*id)) else {
        return;
    };
    let dice = f.l.dice.clone().unwrap_or_default();
    let clase = f.l.clase;
    let titulo = match clase {
        Clase::Libros => f.l.titulo.clone(),
        Clase::Comics => {
            let suya = f.l.grupo.as_ref().map(|g| g.titulo.clone());
            suya.unwrap_or_else(|| f.l.titulo.clone())
        }
        _ => {
            let disco = f.l.grupo.as_ref().map(|g| g.titulo.clone());
            dice.serie.clone().or(disco).unwrap_or_default()
        }
    };
    let saga = dice.serie.filter(|_| clase == Clase::Libros);
    let numero = match clase {
        Clase::Comics => f.l.puesto.map(|(_, n)| n),
        Clase::Libros => dice.numero,
        _ => None,
    };
    let c = Correccion {
        ids: ids.to_vec(),
        clase,
        titulo: TextEdit::new(titulo),
        autor: TextEdit::new(dice.autor.unwrap_or_default()),
        saga: TextEdit::new(saga.unwrap_or_default()),
        numero: TextEdit::new(numero.map(|n| n.to_string()).unwrap_or_default()),
        buscado: None,
        hallados: None,
    };
    cuadro(s, Cuadro::Suyo(Box::new(c)));
}

fn abierta(s: &mut State) -> Option<&mut Correccion> {
    match &mut s.dialogo {
        Some(Dialogo::Biblioteca(Cuadro::Suyo(c))) => Some(c),
        _ => None,
    }
}

/// Busca cómo se llama de verdad. Solo aquí, y porque lo pide la persona, sale su título.
pub fn buscar(s: &mut State) {
    let puede = averiguar::se_puede(s);
    let privada = s.preferencias.privada;
    let Some(c) = abierta(s) else { return };
    let (titulo, autor) = (
        c.titulo.text.trim().to_owned(),
        c.autor.text.trim().to_owned(),
    );
    let de_discos = c.clase == Clase::Musica;
    if titulo.is_empty() {
        return;
    }
    let pedido = format!("{titulo}\n{autor}");
    c.buscado = Some(pedido.clone());
    c.hallados = None;
    if !puede {
        let no = t!("Ahora mismo no hay conexión para buscarlo").to_owned();
        c.hallados = Some(Err(no));
        return;
    }
    let vale = averiguar::otra_busqueda(s);
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let pregunta = || {
            let (infra, titulo, autor) = (infra.clone(), titulo.clone(), autor.clone());
            async move {
                let red = infra
                    .transporte_de_obras()
                    .ok_or_else(|| "la búsqueda privada no está lista".to_owned())?;
                let suyas = async {
                    if de_discos {
                        ediciones::discos(red.as_ref(), &titulo, &autor).await
                    } else {
                        ediciones::libros(red.as_ref(), &titulo, &autor).await
                    }
                };
                tokio::time::timeout(averiguar::plazo(privada), suyas)
                    .await
                    .unwrap_or_else(|tarda| Err(tarda.to_string()))
            }
        };
        let llega = |fin| buzon.enviar(Evento::Biblioteca(Noticia::Ediciones(pedido.clone(), fin)));
        let aun_no = || llega(Err(t!("Sigo buscando").to_owned()));
        if let Some(hay) = averiguar::insistir(vale, averiguar::calma, pregunta, aun_no).await {
            llega(Ok(hay));
        }
    });
}

/// Ha llegado lo buscado. Si se ha buscado otra cosa o se ha cerrado, ya no vale.
pub(super) fn recibir(s: &mut State, pedido: &str, fin: Result<Vec<Edicion>, String>) {
    if let Some(c) = abierta(s).filter(|c| c.buscado.as_deref() == Some(pedido)) {
        c.hallados = Some(fin);
    }
}

/// Pone en los campos lo que dice una de las halladas: se ve antes de guardarlo.
pub fn elegir(s: &mut State, e: &Edicion) {
    if let Some(c) = abierta(s) {
        c.titulo = TextEdit::new(e.titulo.clone());
        c.autor = TextEdit::new(e.autor.clone());
    }
}

/// Guarda lo escrito. Un campo vacío es lo que diga el archivo.
pub fn guardar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Suyo(c))) = s.dialogo.take() else {
        return;
    };
    let de = |t: &TextEdit| Some(t.text.trim().to_owned()).filter(|t| !t.is_empty());
    let numero = de(&c.numero).and_then(|n| n.parse::<u32>().ok());
    let (titulo, saga) = match c.clase {
        Clase::Libros => (de(&c.titulo), de(&c.saga)),
        // De un cómic y de un disco, lo que se escribe es con qué va.
        _ => (None, de(&c.titulo)),
    };
    let autor = de(&c.autor);
    // Dos números de una serie no son el mismo: de varios se corrige la serie y cada uno sigue con el suyo.
    let uno = c.ids.len() == 1;
    cambiar(s, &c.ids, |a| {
        a.titulo.clone_from(&titulo);
        a.saga.clone_from(&saga);
        a.autor.clone_from(&autor);
        a.numero = numero.filter(|_| uno);
    });
    s.avisar_con_vuelta(
        t!("Corregido"),
        t!("Tus archivos no se han tocado").to_owned(),
    );
}

/// Olvida lo corregido: vuelve lo que dice el archivo.
pub fn quitar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Suyo(c))) = s.dialogo.take() else {
        return;
    };
    cambiar(s, &c.ids, |a| {
        (a.titulo, a.saga, a.autor, a.numero) = (None, None, None, None);
    });
    s.avisar(Tono::Bien, t!("Vuelve a decir lo que dice el archivo"));
}

/// ¿Hay algo corregido en ellos?
pub fn corregidos(s: &State, ids: &[i64]) -> bool {
    let b = &s.biblioteca;
    ids.iter()
        .filter_map(|id| b.ficha(*id))
        .filter_map(|f| b.saber.apuntadas.get(&clave_de_archivo(f)))
        .any(Apuntada::corrige_lo_suyo)
}

fn cambiar(s: &mut State, ids: &[i64], cambio: impl Fn(&mut Apuntada)) {
    let mut claves: Vec<String> = Vec::new();
    for f in ids.iter().filter_map(|id| s.biblioteca.ficha(*id)) {
        let clave = clave_de_archivo(f);
        if !claves.contains(&clave) {
            claves.push(clave);
        }
    }
    let antes = claves
        .iter()
        .map(|c| super::corregir::como_estaba(s, c))
        .collect();
    for clave in &claves {
        apuntar(s, clave, &cambio);
    }
    apilar(s, Vuelta::Obras(antes));
    releer(s);
}

/// Lee otra vez el índice cuando lo apuntado ya esté escrito: lo que decía el archivo solo está allí.
pub(crate) fn releer(s: &mut State) {
    if let Some(obrero) = s.biblioteca.obrero.clone() {
        s.entorno.en_fila(move || obrero.releer());
    }
}

/// Pone lo corregido por la persona encima de lo que dice el archivo.
pub(super) fn aplicar(f: &mut Ficha, a: &Apuntada) {
    if !es_de(f.l.clase) || !a.corrige_lo_suyo() {
        return;
    }
    let dice = f.l.dice.get_or_insert_with(DeSi::default);
    if a.autor.is_some() {
        dice.autor.clone_from(&a.autor);
    }
    if a.saga.is_some() {
        dice.serie.clone_from(&a.saga);
    }
    dice.numero = a.numero.or(dice.numero);
    match f.l.clase {
        Clase::Libros => {
            if let Some(t) = &a.titulo {
                f.l.titulo.clone_from(t);
                dice.titulo = Some(t.clone());
            }
        }
        Clase::Comics => {
            // Sin decir el número, el que tuviera.
            dice.numero = dice.numero.or(f.l.puesto.map(|(_, n)| n));
            f.l.con_lo_que_dice();
        }
        _ => {
            if let Some(disco) = &a.saga {
                let de = dice.autor.clone().unwrap_or_default();
                f.l.grupo = Some(Grupo {
                    clave: format!("disco:{}:{}", formato::llano(&de), formato::llano(disco)),
                    titulo: if de.is_empty() {
                        disco.clone()
                    } else {
                        format!("{de} - {disco}")
                    },
                });
            }
        }
    }
    f.poner_llano();
}

#[cfg(test)]
mod pruebas;
