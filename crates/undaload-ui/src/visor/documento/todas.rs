//! Las notas, los subrayados y las señales de todos los libros y los PDF, juntos: un apartado del panel de siempre. Se
//! buscan por lo que dicen, y al pulsar uno se abre su libro por ahí.
//!
//! De cada uno se sabe el nombre desde que se guarda con él; de los de antes, si su archivo sigue en la Biblioteca. Lo
//! de adultos no sale: aquí se mezcla con lo demás.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rune::{Color, El, Tx, col, el, row};
use rune_kit::{Button, TextInput};
use undaload_engines::taller::lectura::Sitio;

use super::apuntes::{Apuntes, Rotulador};
use super::papel::Notas;
use super::piezas::nada;
use super::traidos;
use crate::errores::Sujeto;
use crate::formato;
use crate::idioma::text;
use crate::runtime::Evento;
use crate::state::{State, Tono};
use crate::visor::{Visor, clave_de, con};
use crate::vista::Lienzo;
use crate::vista::tira::{self, Cabida};

/// Las que se enseñan de una vez. Con más, se busca.
const A_LA_VISTA: usize = 150;

/// Dónde está una nota dentro de su libro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Donde {
    Libro(Sitio),
    /// La página de un PDF.
    Pagina(u32),
    /// Vino de otra app y su libro aún no se ha abierto aquí: su número.
    Traida(i64),
}

/// Una nota de un libro cualquiera.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Una {
    dice: String,
    nota: String,
    /// Sin color, es una señal.
    color: Option<Rotulador>,
    donde: Donde,
}

/// Un libro con sus notas.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Suyo {
    clave: String,
    titulo: String,
    autor: String,
    /// Dónde está su archivo, si se sabe.
    ruta: Option<PathBuf>,
    /// Cuál es de la Biblioteca, si está en ella.
    id: Option<i64>,
    notas: Vec<Una>,
}

/// El apartado con las de todos.
#[derive(Debug, Default)]
pub(super) struct Todas {
    /// Se están viendo, y no las de este libro.
    pub abierto: bool,
    /// Nada mientras se leen.
    pub libros: Option<Vec<Suyo>>,
}

/// Las de todos los libros, ya leídas.
pub(super) struct Llega(Vec<Suyo>);

/// Un visor que enseña también las de los demás.
pub(super) trait ConTodas: Visor {
    fn todas(&mut self) -> &mut Todas;
    /// Con qué se guardan las suyas.
    fn clave(&self) -> &str;
    /// Va a una de las suyas. `articulo` es cuál, si es de una enciclopedia.
    fn ir_a_la_nota(&mut self, s: &mut State, articulo: Option<&str>, donde: Donde);
}

/// Lo que sabe la Biblioteca del archivo de unas notas.
struct Sabido {
    id: i64,
    ruta: PathBuf,
    titulo: String,
    adulta: bool,
}

/// Lee las de un libro, guardadas como libro o como PDF. Nada si no hay ninguna.
fn leer(clave: &str, datos: &str) -> Option<Suyo> {
    let (titulo, autor, ruta, notas) = if datos.contains("\"marcas\":") {
        let n: Notas = serde_json::from_str(datos).ok()?;
        let marcas = n.marcas.into_iter().map(|m| Una {
            dice: m.dice,
            nota: m.nota,
            color: Some(m.color),
            donde: Donde::Pagina(m.pagina),
        });
        let senales = n.senales.into_iter().map(|p| Una {
            dice: tf!("Página {}", p + 1),
            nota: String::new(),
            color: None,
            donde: Donde::Pagina(p),
        });
        (n.titulo, None, n.ruta, marcas.chain(senales).collect())
    } else {
        let a: Apuntes = serde_json::from_str(datos).ok()?;
        let rayas = a.subrayados.into_iter().map(|x| Una {
            dice: x.dice.replace('\n', " "),
            nota: x.nota,
            color: Some(x.color),
            donde: match x.vino.filter(|_| traidos::es_de_otra(clave)) {
                Some(id) => Donde::Traida(id),
                None => Donde::Libro(x.de),
            },
        });
        let senales = a.senales.into_iter().map(|x| Una {
            dice: x.dice,
            nota: String::new(),
            color: None,
            donde: Donde::Libro(x.sitio),
        });
        let notas: Vec<Una> = rayas.chain(senales).collect();
        // De los guardados antes de apuntar su nombre quedan sus palabras, sin tildes ni mayúsculas.
        let titulo = a.titulo.or_else(|| Some(a.obra?.en_palabras()));
        (titulo, a.autor, a.ruta, notas)
    };
    let notas: Vec<Una> = notas;
    (!notas.is_empty()).then(|| Suyo {
        clave: clave.to_owned(),
        titulo: titulo.unwrap_or_default().trim().to_owned(),
        autor: autor.unwrap_or_default(),
        ruta,
        id: None,
        notas,
    })
}

/// Junta lo guardado con lo que sabe la Biblioteca, lo último primero.
fn juntar(guardadas: Vec<(String, String)>, sabe: &HashMap<String, Sabido>) -> Vec<Suyo> {
    let mut salen = Vec::new();
    for (clave, datos) in guardadas {
        let Some(mut x) = leer(&clave, &datos) else {
            continue;
        };
        // De los de otra app no se sabe el archivo: se busca el que se llame igual.
        let suyo = if traidos::es_de_otra(&clave) {
            let titulo = formato::llano(&x.titulo);
            sabe.values().find(|y| formato::llano(&y.titulo) == titulo)
        } else {
            // Un artículo de una enciclopedia lleva detrás cuál es.
            sabe.get(partir(&clave).0)
        };
        if suyo.is_some_and(|x| x.adulta) {
            continue;
        }
        if let Some(sabido) = suyo {
            x.ruta = Some(sabido.ruta.clone());
            x.id = Some(sabido.id);
            if x.titulo.is_empty() {
                x.titulo.clone_from(&sabido.titulo);
            }
        }
        if crate::avisos_del_mac::es_de_adultos(&x.titulo) {
            continue;
        }
        if x.titulo.is_empty() {
            x.titulo = t!("Un libro que ya no está").to_owned();
        }
        salen.push(x);
    }
    salen
}

/// Las que dicen lo que se busca, por su texto, su nota, su libro o su autor.
fn buscar<'a>(libros: &'a [Suyo], que: &str) -> Vec<(&'a Suyo, Vec<&'a Una>)> {
    let palabras: Vec<String> = formato::llano(que)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let esta = |donde: &str| palabras.iter().all(|p| donde.contains(p.as_str()));
    libros
        .iter()
        .filter_map(|x| {
            let suyo = formato::llano(&format!("{} {}", x.titulo, x.autor));
            let notas: Vec<&Una> = x
                .notas
                .iter()
                .filter(|n| {
                    esta(&format!(
                        "{suyo} {}",
                        formato::llano(&format!("{} {}", n.dice, n.nota))
                    ))
                })
                .collect();
            (!notas.is_empty()).then_some((x, notas))
        })
        .collect()
}

/// Todas en Markdown, un libro detrás de otro.
fn en_markdown(libros: &[Suyo]) -> String {
    let mut sale = format!("# {}\n", t!("Mis notas"));
    for x in libros {
        sale.push_str(&format!("\n## {}\n", x.titulo));
        if !x.autor.is_empty() {
            sale.push_str(&format!("\n{}\n", x.autor));
        }
        for n in &x.notas {
            sale.push_str(&format!("\n> {}\n", n.dice));
            if !n.nota.is_empty() {
                sale.push_str(&format!("\n{}\n", n.nota));
            }
        }
    }
    sale
}

/// Pasa de las de este libro a las de todos, o vuelve.
fn alternar<V: ConTodas>(v: &mut V, s: &mut State, abierto: bool) {
    v.todas().abierto = abierto;
    s.visor.busca = rune::TextEdit::default();
    if !abierto {
        return;
    }
    v.todas().libros = None;
    let sabe: HashMap<String, Sabido> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| f.e.tirado == 0 && !f.e.falta)
        .map(|f| {
            let sabido = Sabido {
                id: f.e.id,
                ruta: f.e.ruta.clone(),
                titulo: f.l.titulo.clone(),
                adulta: f.adulta,
            };
            (clave_de(&f.e.ruta, f.e.tamano, f.e.modificado), sabido)
        })
        .collect();
    let (motores, buzon, numero) = (s.entorno.motores(), s.entorno.buzon(), s.visor.numero);
    // Detrás de lo que aún se esté guardando: la que se acaba de escribir también sale.
    s.entorno.en_fila(move || {
        let guardadas = motores
            .store()
            .todos_los_apuntes()
            .inspect_err(|e| undaload_sistema::diario::anotar("visor", e))
            .unwrap_or_default();
        let llega = Llega(juntar(guardadas, &sabe));
        buzon.enviar(Evento::DeVisor(numero, Box::new(llega)));
    });
}

impl Todas {
    pub fn recibir(&mut self, llega: Llega) {
        self.libros = Some(llega.0);
    }
}

/// Va a una nota: aquí mismo si es de este libro, o abriendo el suyo.
fn abrir<V: ConTodas>(
    s: &mut State,
    tx: &mut Tx,
    x: &(String, Option<PathBuf>, Option<i64>),
    donde: Donde,
) {
    let (clave, ruta, id) = x;
    con::<V>(s, tx, |v, s, _, tx| {
        let (archivo, articulo) = partir(clave);
        if v.clave() == archivo {
            v.ir_a_la_nota(s, articulo, donde);
            return;
        }
        let Some(ruta) = ruta.as_ref().filter(|r| r.is_file()) else {
            let dicho = if traidos::es_de_otra(clave) {
                t!("Ese libro no está en tu Biblioteca. Cuando lo abras, lo verás subrayado")
            } else {
                t!("Ese libro ya no está donde estaba")
            };
            s.avisar(
                Tono::Mal(ruta.as_ref().map_or(Sujeto::LaApp, Sujeto::archivo)),
                dicho,
            );
            return;
        };
        s.visor.por_nota = Some((ruta.clone(), articulo.map(str::to_owned), donde));
        // Por donde se abre siempre: lo que el análisis no da por bueno tampoco se abre desde aquí.
        match id {
            Some(id) => crate::biblioteca::acciones::abrir(s, &[*id], tx),
            None => crate::llegar::abrir::del_finder(s, std::slice::from_ref(ruta), tx),
        }
    });
}

/// Con qué se guarda un archivo y, si es una enciclopedia, de qué artículo son.
fn partir(clave: &str) -> (&str, Option<&str>) {
    clave
        .split_once('#')
        .map_or((clave, None), |(archivo, articulo)| {
            (archivo, Some(articulo))
        })
}

/// Si este archivo se abre por una nota, va a ella.
pub(super) fn ir_a_la_que_se_pide(v: &mut impl ConTodas, s: &mut State, ruta: &Path) {
    if let Some((suya, articulo, donde)) = s.visor.por_nota.take()
        && suya == ruta
    {
        v.ir_a_la_nota(s, articulo.as_deref(), donde);
    }
}

/// El mando de arriba: las de este o las de todos.
pub(super) fn mando<V: ConTodas>(l: &Lienzo, todas: &Todas, este: &'static str) -> El {
    tira::elegir(
        l,
        t!("De qué libros"),
        &[este, t!("Todos")],
        None,
        Some(usize::from(todas.abierto)),
        Cabida::Todo(if l.compacto { l.ancho - 44.0 } else { 296.0 }),
        |s, i, tx| {
            con::<V>(s, tx, |v, s, _, _| alternar(v, s, i == 1));
        },
    )
    .key("notas-de-cuales")
}

/// Las de todos.
pub(super) fn ver<V: ConTodas>(s: &State, l: &Lienzo, todas: &Todas) -> El {
    let caja = col().w_full().gap(10.0);
    let Some(libros) = &todas.libros else {
        return caja.child(
            row()
                .gap(10.0)
                .px(8.0)
                .py(16.0)
                .items_center()
                .child(crate::vista::marea::olita(l))
                .child(text(t!("Buscándolas")).font(l.k.ty.ui).color(l.tk.tinta[1])),
        );
    };
    if libros.is_empty() {
        return caja.child(nada(
            l,
            t!("Aún no has subrayado ni apuntado nada en ningún libro"),
        ));
    }
    let caja = caja.child(
        TextInput::new(&crate::visor::otras::este(s).busca)
            .label(t!("Buscar en tus notas"))
            .placeholder(t!("Buscar en tus notas"))
            .width(None)
            .on_edit(crate::visor::otras::campo(s, |v| &mut v.busca))
            .build(&l.k)
            .key("busca-en-notas"),
    );
    let hay = buscar(libros, &crate::visor::otras::este(s).busca.text);
    if hay.is_empty() {
        return caja.child(nada(l, t!("Ninguna nota dice eso")));
    }
    let cuantas: usize = hay.iter().map(|(_, n)| n.len()).sum();
    let mut quedan = A_LA_VISTA;
    let mut lista = col()
        .w_full()
        .gap(2.0)
        .role("list")
        .label(t!("Notas de todos los libros"));
    for (x, notas) in hay {
        if quedan == 0 {
            break;
        }
        lista = lista.child(
            col()
                .w_full()
                .px(8.0)
                .pt(12.0)
                .pb(2.0)
                .child(
                    rune::text(x.titulo.clone())
                        .role("heading")
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .max_lines(2),
                )
                .children((!x.autor.is_empty()).then(|| {
                    rune::text(x.autor.clone())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate()
                })),
        );
        for (i, n) in notas.iter().take(quedan).enumerate() {
            lista = lista.child(una::<V>(l, x, i, n));
        }
        quedan = quedan.saturating_sub(notas.len());
    }
    let sobran = cuantas.saturating_sub(A_LA_VISTA);
    caja.child(lista)
        .children((sobran > 0).then(|| {
            text(tf!("Y {sobran} más: busca para verlas"))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .px(8.0)
        }))
        .child(
            row().child(
                Button::new(t!("Guardar todas en un archivo…"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<V>(s, tx, |v, _, _, tx| {
                            let texto =
                                en_markdown(v.todas().libros.as_deref().unwrap_or_default());
                            super::guardar_donde_diga(
                                tx,
                                format!("{}.md", t!("Mis notas")),
                                move |ruta| {
                                    std::fs::write(ruta, texto)
                                        .map_err(|e| undaload_engines::fallos::causa(&e))
                                },
                            );
                        });
                    })
                    .build(&l.k)
                    .key("exportar-todas"),
            ),
        )
}

fn una<V: ConTodas>(l: &Lienzo, x: &Suyo, i: usize, n: &Una) -> El {
    let color = n.color.map_or(l.tk.accent, |r| {
        let [r, g, b] = r.color();
        Color::srgb_u8(r, g, b)
    });
    let (suyo, donde) = ((x.clave.clone(), x.ruta.clone(), x.id), n.donde);
    let mut textos = col().grow(1.0).min_w(0.0).gap(3.0).child(
        rune::text(n.dice.clone())
            .font(l.k.ty.ui)
            .color(l.tk.tinta[0])
            .wrap()
            .max_lines(3),
    );
    if !n.nota.is_empty() {
        textos = textos.child(
            rune::text(n.nota.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap()
                .max_lines(4),
        );
    }
    row()
        .key(format!("nota-de-{}-{i}", x.clave))
        .w_full()
        .gap(10.0)
        .px(8.0)
        .py(8.0)
        .items_start()
        .radius(l.tk.r_ctl)
        .role("button")
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State, tx: &mut Tx| {
            abrir::<V>(s, tx, &suyo, donde);
        })
        .child(el().w(3.0).h(30.0).radius(1.5).fill(color))
        .child(textos)
}

/// Unas de muestra, para las escenas.
pub(super) fn de_muestra() -> Todas {
    let una = |dice: &str, nota: &str, color| Una {
        dice: dice.to_owned(),
        nota: nota.to_owned(),
        color,
        donde: Donde::Libro(Sitio::default()),
    };
    let suyo = |titulo: &str, autor: &str, notas| Suyo {
        clave: titulo.to_owned(),
        titulo: titulo.to_owned(),
        autor: autor.to_owned(),
        ruta: None,
        id: None,
        notas,
    };
    Todas {
        abierto: true,
        libros: Some(vec![
            suyo(
                "Veinte mil leguas de viaje submarino",
                "Julio Verne",
                vec![
                    una(
                        "El mar lo es todo. Cubre las siete décimas partes del globo.",
                        "Para el prólogo",
                        Some(Rotulador::Agua),
                    ),
                    una("Capítulo X. El hombre de las aguas", "", None),
                ],
            ),
            suyo(
                "Meditaciones",
                "Marco Aurelio",
                vec![una(
                    "Pronto lo habrás olvidado todo; pronto todos te habrán olvidado.",
                    "",
                    Some(Rotulador::Violeta),
                )],
            ),
            suyo(
                "Manual de la radio de onda corta",
                "",
                vec![una(
                    "La antena debe quedar a media longitud de onda del suelo",
                    "Medir la del tejado: 21 m",
                    Some(Rotulador::Sol),
                )],
            ),
        ]),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const LIBRO: &str = r#"{"subrayados":[{"de":{"capitulo":2,"bloque":1,"byte":0},"a":{"capitulo":2,"bloque":1,"byte":9},
        "color":"sol","dice":"La mar\nen calma","nota":"Volver aquí","cuando":5}],"titulo":"El faro","autor":"Ana Ría"}"#;
    const DE_ANTES: &str = r#"{"senales":[{"sitio":{"capitulo":0,"bloque":3,"byte":0},"dice":"Era invierno","cuando":1}],
        "obra":{"titulo":["los","pazos"],"autores":["pardo"]}}"#;
    const PDF: &str = r#"{"marcas":[{"pagina":4,"de":0,"a":9,"cajas":[],"como":"resaltar","color":"agua","dice":"onda corta","nota":""}],
        "senales":[7]}"#;

    fn guardadas() -> Vec<(String, String)> {
        [
            ("epub:9:9", LIBRO),
            ("epub:1:1", DE_ANTES),
            ("pdf:3:3", PDF),
            ("pdf:4:4", PDF),
            ("epub:2:2", "{}"),
        ]
        .map(|(c, d)| (c.to_owned(), d.to_owned()))
        .to_vec()
    }

    fn sabe() -> HashMap<String, Sabido> {
        let uno = |titulo: &str, adulta| Sabido {
            id: 1,
            ruta: PathBuf::from(format!("/libros/{titulo}.pdf")),
            titulo: titulo.to_owned(),
            adulta,
        };
        HashMap::from([
            ("pdf:3:3".to_owned(), uno("Manual de radio", false)),
            ("pdf:4:4".to_owned(), uno("Otra cosa", true)),
        ])
    }

    #[test]
    fn salen_las_de_todos_con_su_libro_y_sin_lo_de_adultos() {
        let hay = juntar(guardadas(), &sabe());
        let titulos: Vec<&str> = hay.iter().map(|x| x.titulo.as_str()).collect();
        assert_eq!(titulos, ["El faro", "Los pazos", "Manual de radio"]);
        assert_eq!(hay[0].notas[0].dice, "La mar en calma");
        assert_eq!(
            (hay[2].notas.len(), hay[2].notas[0].donde),
            (2, Donde::Pagina(4))
        );
        assert_eq!(
            hay[2].ruta.as_deref(),
            Some(Path::new("/libros/Manual de radio.pdf"))
        );
        let md = en_markdown(&hay);
        assert!(
            md.contains("## El faro\n\nAna Ría\n\n> La mar en calma\n\nVolver aquí\n"),
            "{md}"
        );
    }

    #[test]
    fn se_encuentran_por_lo_que_dicen_o_por_su_libro() {
        let hay = juntar(guardadas(), &sabe());
        let quedan = |que: &str| -> Vec<&str> {
            buscar(&hay, que)
                .into_iter()
                .map(|(x, _)| x.titulo.as_str())
                .collect()
        };
        assert_eq!(quedan("volver aqui"), ["El faro"]);
        assert_eq!(
            quedan("ria calma"),
            ["El faro"],
            "de su autor y de lo que dice"
        );
        assert_eq!(quedan("RADIO"), ["Manual de radio"]);
        assert_eq!(quedan("").len(), 3);
        assert!(quedan("submarino").is_empty());
    }
}
