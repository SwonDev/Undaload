//! Lo que enseñan las escenas y usan las pruebas: libros y documentos inventados, sin abrir ningún archivo.

use undaload_engines::taller::lectura::{
    Alinea, Bloque, Capitulo, Celda, Clase, Dato, Destino, Enlace, Ficha as Sabido, Frase, Hoja,
    Json, Libro as Texto, Medio, Nudo, Parrafo, Punto, Recurso, Sitio, Subtitulos, Tabla,
    Texto as Plano, Tramo, Valor, estilo,
};

use super::apuntes::{Apuntes, Rotulador, Senal, Subrayado};
use super::arbol::Arbol;
use super::ficha::Ficha;
use super::gusto::{FONDOS, Papel, Reparto};
use super::libro::Lector;
use super::tablas::Tablas;
use super::texto::{DeVideo, Texto as Tal};
use crate::state::State;
use crate::visor::{Especie, Pase, poner_muestra};

/// Qué se enseña del lector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Libro {
    Pagina,
    Letra,
    Mio,
    Indice,
    Buscar,
    Apuntes,
    /// Con algo que se subrayó en otra edición y en esta no está.
    OtraEdicion,
    Nota,
    Escribir,
    Seleccion,
    Seguido,
    Lamina,
    /// Con un vídeo y un sonido suyos, que se está oyendo.
    Medio,
    Ficha,
    /// Con OpenDyslexic y algo de aire entre las letras.
    Dislexia,
    /// Con las letras y las palabras muy separadas.
    Separadas,
    /// Las notas de todos los libros.
    Todas,
    /// Una pregunta ya contestada.
    Preguntar,
    /// Sin asistente que conteste.
    SinCargar,
    Traducir,
    /// macOS no tiene bajado ese idioma.
    FaltaTraducir,
    /// Pasada la última página.
    Fin,
    /// A medio pasar.
    Curva,
    Desliza,
    /// En japonés, de arriba abajo.
    Vertical,
}

/// Qué se enseña de una enciclopedia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tomo {
    Articulo,
    Buscar,
    Indice,
    Ficha,
}

const OCHO: [&str; 9] = [
    "En esto, descubrieron treinta o cuarenta molinos de viento que hay en aquel campo; y, así como don Quijote \
     los vio, dijo a su escudero:",
    "—La ventura va guiando nuestras cosas mejor de lo que acertáramos a desear, porque ves allí, amigo Sancho \
     Panza, donde se descubren treinta, o pocos más, desaforados gigantes, con quien pienso hacer batalla y \
     quitarles a todos las vidas, con cuyos despojos comenzaremos a enriquecer.",
    "—¿Qué gigantes? —dijo Sancho Panza.",
    "—Aquellos que allí ves —respondió su amo— de los brazos largos, que los suelen tener algunos de casi dos \
     leguas.1",
    "—Mire vuestra merced —respondió Sancho— que aquellos que allí se parecen no son gigantes, sino molinos de \
     viento, y lo que en ellos parecen brazos son las aspas, que, volteadas del viento, hacen andar la piedra \
     del molino.",
    "—Bien parece —respondió don Quijote— que no estás cursado en esto de las aventuras: ellos son gigantes; y \
     si tienes miedo, quítate de ahí, y ponte en oración en el espacio que yo voy a entrar con ellos en fiera y \
     desigual batalla.",
    "Y, diciendo esto, dio de espuelas a su caballo Rocinante, sin atender a las voces que su escudero Sancho \
     le daba, advirtiéndole que, sin duda alguna, eran molinos de viento, y no gigantes, aquellos que iba a \
     acometer. Pero él iba tan puesto en que eran gigantes, que ni oía las voces de su escudero Sancho ni \
     echaba de ver, aunque estaba ya bien cerca, lo que eran; antes, iba diciendo en voces altas:",
    "—Non fuyades, cobardes y viles criaturas, que un solo caballero es el que os acomete.",
    "Levantóse en esto un poco de viento y las grandes aspas comenzaron a moverse, lo cual visto por don \
     Quijote, dijo: —Pues, aunque mováis más brazos que los del gigante Briareo, me lo habéis de pagar.",
];

fn parrafo(texto: &str, clase: Clase) -> Parrafo {
    Parrafo {
        clase,
        texto: texto.split_whitespace().collect::<Vec<_>>().join(" "),
        ..Parrafo::default()
    }
}

fn en(capitulo: u32, bloque: u32, byte: usize) -> Sitio {
    Sitio {
        capitulo,
        bloque,
        byte: byte as u32,
    }
}

/// Cómo empieza «Soy un gato», de Natsume Sōseki (1905), del dominio público.
const NEKO: [&str; 4] = [
    "吾輩は猫である。名前はまだ無い。",
    "どこで生れたかとんと見当がつかぬ。何でも薄暗いじめじめした所でニャーニャー泣いていた事だけは記憶している。\
     吾輩はここで始めて人間というものを見た。しかもあとで聞くとそれは書生という人間中で一番獰悪な種族であったそうだ。",
    "この書生というのは時々我々を捕えて煮て食うという話である。しかしその当時は何という考もなかったから別段恐しいとも\
     思わなかった。ただ彼の掌に載せられてスーと持ち上げられた時何だかフワフワした感じがあったばかりである。",
    "「どうも御苦労さま」と主人が云う。明治38年1月の『ホトトギス』に出た話で、Londonから帰って2年目の事だ。",
];

/// Los mismos capítulos, con el texto de «Soy un gato».
fn neko() -> Texto {
    let mut libro = quijote();
    for (i, c) in libro.capitulos.iter_mut().enumerate() {
        let mut van = 0;
        for b in &mut c.bloques {
            let Bloque::Parrafo(p) = b else { continue };
            let texto = match p.clase {
                Clase::Titulo(5) => format!("第{i}章"),
                Clase::Titulo(_) => "名前はまだ無い".to_owned(),
                _ => {
                    van += 1;
                    NEKO[(van - 1) % NEKO.len()].to_owned()
                }
            };
            *p = Parrafo {
                clase: p.clase,
                texto,
                ..Parrafo::default()
            };
        }
    }
    libro.indice.retain(|p| p.nivel > 0);
    for p in &mut libro.indice {
        p.titulo = format!("第{}章", p.sitio.capitulo);
    }
    Texto {
        titulo: Some("吾輩は猫である".to_owned()),
        autores: vec!["夏目漱石".to_owned()],
        idioma: Some("ja".to_owned()),
        resumen: None,
        editorial: None,
        fecha: Some("1905".to_owned()),
        al_reves: true,
        ..libro
    }
}

/// Unos capítulos del Quijote, con una nota y una lámina.
pub(crate) fn quijote() -> Texto {
    let titulo = |t: &str, n| {
        Bloque::Parrafo(Parrafo {
            alinea: Alinea::Suya,
            ..parrafo(t, Clase::Titulo(n))
        })
    };
    let nombres = [
        "Que trata de la condición y ejercicio del famoso hidalgo",
        "Que trata de la primera salida que de su tierra hizo",
        "Donde se cuenta la graciosa manera que tuvo en armarse caballero",
        "De lo que le sucedió a nuestro caballero cuando salió de la venta",
        "Donde se prosigue la narración de la desgracia de nuestro caballero",
        "Del donoso y grande escrutinio que el cura y el barbero hicieron",
        "De la segunda salida de nuestro buen caballero",
        "Del buen suceso que el valeroso don Quijote tuvo",
    ];
    let romanos = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"];
    let mut capitulos = vec![Capitulo {
        bloques: vec![Bloque::Imagen {
            recurso: 0,
            descripcion: "Portada: un molino frente al mar".to_owned(),
        }],
    }];
    let mut indice = Vec::new();
    for (i, nombre) in nombres.iter().enumerate() {
        let capitulo = capitulos.len() as u32;
        let mut bloques = vec![
            titulo(&format!("Capítulo {}", romanos[i]), 5),
            titulo(nombre, 2),
        ];
        for vuelta in 0..=usize::from(i != 7) * 2 {
            for (n, texto) in OCHO.iter().enumerate() {
                let mut p = parrafo(texto, Clase::Normal);
                p.sin_sangria = n == 0 && vuelta == 0;
                if n == 3 {
                    let fin = p.texto.len() as u32;
                    p.tramos = vec![Tramo {
                        de: fin - 1,
                        a: fin,
                        estilo: estilo::SUBIDO,
                    }];
                    p.enlaces = vec![Enlace {
                        de: fin - 1,
                        a: fin,
                        destino: Destino::Dentro(en(9, 1, 0)),
                        nota: true,
                    }];
                }
                if n == 6 {
                    let de = p.texto.find("Rocinante").unwrap_or(0) as u32;
                    p.tramos = vec![Tramo {
                        de,
                        a: de + 9,
                        estilo: estilo::CURSIVA,
                    }];
                }
                bloques.push(Bloque::Parrafo(p));
            }
            if i == 1 && vuelta == 0 {
                bloques.push(Bloque::Raya);
            }
        }
        indice.push(Punto {
            titulo: format!("{}. {nombre}", romanos[i]),
            nivel: 1,
            sitio: en(capitulo, 0, 0),
        });
        capitulos.push(Capitulo { bloques });
    }
    indice.insert(
        0,
        Punto {
            titulo: "Primera parte".to_owned(),
            nivel: 0,
            sitio: en(1, 0, 0),
        },
    );
    capitulos.push(Capitulo {
        bloques: vec![
            titulo("Notas", 2),
            Bloque::Parrafo(parrafo(
                "1. La legua castellana medía unos cinco kilómetros y medio: el brazo de un gigante de estos \
                 llegaría de un pueblo a otro.",
                Clase::Nota,
            )),
        ],
    });
    Texto {
        titulo: Some("Don Quijote de la Mancha".to_owned()),
        autores: vec!["Miguel de Cervantes Saavedra".to_owned()],
        idioma: Some("es".to_owned()),
        resumen: Some(
            "Un hidalgo que ha leído demasiados libros de caballerías sale a los caminos a deshacer entuertos, \
             con un rocín flaco y un vecino que se fía de él."
                .to_owned(),
        ),
        editorial: Some("Proyecto Gutenberg".to_owned()),
        fecha: Some("1605".to_owned()),
        formato: "EPUB 3".to_owned(),
        capitulos,
        indice,
        recursos: vec![Recurso {
            nombre: "portada.png".to_owned(),
            medida: Some((600, 900)),
        }],
        portada: Some(0),
        ..Texto::default()
    }
}

/// Un molino en puntos, para tener una lámina que enseñar.
fn lamina() -> crate::visor::lamina::Cuadro {
    const ANCHO: usize = 600;
    const ALTO: usize = 900;
    let mut puntos = Vec::with_capacity(ANCHO * ALTO * 4);
    for y in 0..ALTO {
        for x in 0..ANCHO {
            let (cx, cy) = ((x / 12 * 12 + 6) as f32, (y / 12 * 12 + 6) as f32);
            let mar = 640.0 + (cx / 60.0).sin() * 18.0;
            let torre =
                (cx - 300.0).abs() < 40.0 + (cy - 330.0) * 0.12 && (330.0..700.0).contains(&cy);
            let (dx, dy) = (cx - 300.0, cy - 340.0);
            let aspa = (dx.abs() - dy.abs()).abs() < 16.0 && dx.hypot(dy) < 230.0;
            let radio = if torre || aspa {
                5.4
            } else if cy > mar {
                2.0 + (cy - mar) * 0.012
            } else {
                0.0
            };
            let dentro = (x as f32 - cx).hypot(y as f32 - cy) < radio;
            let color: [u8; 4] = match (dentro, torre || aspa) {
                (true, true) => [58, 64, 30, 255],
                (true, false) => [146, 154, 11, 255],
                _ => [224, 236, 240, 255],
            };
            puntos.extend(color);
        }
    }
    crate::visor::lamina::Cuadro::inventado(ANCHO as u32, ALTO as u32, puntos)
}

/// Un Mac que traduce entre unos cuantos idiomas.
fn que_traduce() -> crate::lengua::DelMac {
    crate::lengua::DelMac::de_muestra(undaload_engines::lengua::Idiomas {
        oye: Vec::new(),
        traduce: ["en", "es", "fr", "zh", "zh-TW"]
            .map(str::to_owned)
            .to_vec(),
    })
}

pub(crate) fn libro(s: &mut State, que: Libro) {
    s.lengua = que_traduce();
    match que {
        Libro::Mio => {
            s.preferencias.lectura.papel = Papel::Propio;
            s.preferencias.lectura.poner_fondo(FONDOS[6].1);
        }
        Libro::Seguido => s.preferencias.lectura.reparto = Reparto::Seguido,
        Libro::Pagina | Libro::Letra | Libro::Lamina => {
            s.preferencias.lectura.papel = Papel::Crudo;
        }
        Libro::Curva | Libro::Desliza if s.preferencias.lectura.papel == Papel::App => {
            s.preferencias.lectura.papel = Papel::Crudo;
        }
        _ => {}
    }
    poner_muestra(
        s,
        Especie::Libro,
        "Don Quijote de la Mancha.epub",
        |s, pase| {
            let mut libro = if que == Libro::Vertical {
                neko()
            } else {
                quijote()
            };
            if que == Libro::Medio {
                let medio = |video, nombre: &str| {
                    Bloque::Medio(Box::new(Medio {
                        recurso: 1 + u32::from(video),
                        video,
                        foto: video.then_some(0),
                        nombre: nombre.to_owned(),
                        ..Default::default()
                    }))
                };
                let suyos = [
                    medio(false, "El capítulo, leído en voz alta"),
                    medio(true, "Los molinos de Consuegra"),
                ];
                // Detrás del primer párrafo.
                libro.capitulos[8].bloques.splice(3..3, suyos);
                libro
                    .recursos
                    .extend(["voz.mp3", "molinos.mp4"].map(|n| Recurso {
                        nombre: n.to_owned(),
                        medida: None,
                    }));
            }
            let largo = |b: usize| libro.capitulos[8].bloques[b].texto().map_or(0, str::len);
            let subrayado = |bloque: u32, de: usize, a: usize, color, nota: &str| Subrayado {
                de: en(8, bloque, de),
                a: en(8, bloque, a),
                color,
                dice: libro.capitulos[8].bloques[bloque as usize]
                    .texto()
                    .and_then(|t| t.get(de..a))
                    .unwrap_or_default()
                    .to_owned(),
                nota: nota.to_owned(),
                cuando: 0,
                alrededor: None,
                vino: None,
            };
            let mut apuntes = Apuntes::default();
            if que == Libro::Vertical {
                let fin = NEKO[1].find('。').unwrap_or(0) + '。'.len_utf8();
                apuntes.subrayados = vec![subrayado(3, 0, fin, Rotulador::Agua, "")];
            } else if !matches!(que, Libro::Ficha | Libro::Seguido | Libro::Medio) {
                apuntes.subrayados = vec![
                    subrayado(6, 0, 121, Rotulador::Agua, ""),
                    subrayado(
                        9,
                        0,
                        largo(9),
                        Rotulador::Sol,
                        "Habla como los libros viejos: ya entonces sonaba antiguo.",
                    ),
                ];
                apuntes.senales = vec![Senal {
                    sitio: en(4, 0, 0),
                    dice: "Capítulo IV De lo que le sucedió a nuestro caballero".to_owned(),
                    cuando: 0,
                    alrededor: None,
                }];
            }
            if que == Libro::OtraEdicion {
                apuntes.sueltos = vec![Subrayado {
                    dice:
                        "Ofrece este impreso, escogido y singular, a quien no se cansa de leerlo."
                            .to_owned(),
                    ..subrayado(
                        6,
                        0,
                        1,
                        Rotulador::Coral,
                        "Del prólogo de la edición de papel.",
                    )
                }];
            }
            let sitio = match que {
                Libro::Lamina => Sitio::default(),
                // Dentro de un capítulo con más páginas.
                Libro::Curva | Libro::Desliza => en(3, 4, 0),
                _ => en(8, 0, 0),
            };
            let mut v = Lector::nuevo(s, pase, libro, None, "x.epub".to_owned(), apuntes);
            v.de_muestra(s, que, sitio, lamina());
            Box::new(v)
        },
    );
}

/// Un artículo de una enciclopedia, con su ficha, sus enlaces y sus apartados.
pub(crate) fn enciclopedia(s: &mut State, que: Tomo) {
    use undaload_engines::taller::lectura::zim::{
        Abierta, Articulo, Enciclopedia, FORMATO, Titulo,
    };
    let enlazar = |texto: &str, suyos: &[&str]| -> Vec<Enlace> {
        let suyos = suyos.iter().filter_map(|dice| {
            let de = texto.find(dice)?;
            Some(Enlace {
                de: de as u32,
                a: (de + dice.len()) as u32,
                destino: Destino::Articulo {
                    ruta: format!("C/{}", dice.replace(' ', "_")),
                    ancla: None,
                },
                nota: false,
            })
        });
        suyos.collect()
    };
    let con = |texto: &str, suyos: &[&str]| {
        let p = parrafo(texto, Clase::Normal);
        Bloque::Parrafo(Parrafo {
            enlaces: enlazar(&p.texto, suyos),
            ..p
        })
    };
    let titulo = |t: &str, nivel| Bloque::Parrafo(parrafo(t, Clase::Titulo(nivel)));
    let fila = |nombre: &str, valor: &str, suyos: &[&str]| {
        let celda = |t: &str, cabecera, enlaces| Celda {
            texto: t.to_owned(),
            cabecera,
            ancho: 1,
            enlaces,
        };
        vec![
            celda(nombre, true, Vec::new()),
            celda(valor, false, enlazar(valor, suyos)),
        ]
    };
    let bloques = vec![
        titulo("Torre de Hércules", 1),
        Bloque::Imagen {
            recurso: 0,
            descripcion: "La torre desde el mar".to_owned(),
        },
        Bloque::Tabla(vec![
            fila("Ciudad", "La Coruña, Galicia", &["La Coruña", "Galicia"]),
            fila("Altura", "55 m", &[]),
            fila("Construcción", "Siglo I", &["Siglo I"]),
        ]),
        con(
            "La torre de Hércules es una torre y un faro que se levanta en una colina de la ciudad de La Coruña, \
             en Galicia. Mide cincuenta y cinco metros y es el faro romano más antiguo que sigue en servicio.",
            &["faro", "La Coruña", "Galicia", "romano"],
        ),
        con(
            "Se reformó en el siglo XVIII, cuando se le puso la fachada de piedra que tiene ahora. Por dentro \
             conserva los muros de la obra romana.",
            &["siglo XVIII"],
        ),
        titulo("Historia", 2),
        con(
            "La levantó un arquitecto de Lusitania, que dejó su nombre en una piedra al pie de la torre. Servía \
             para guiar a los barcos que bordeaban el Atlántico camino de Britania.",
            &["Lusitania", "Atlántico", "Britania"],
        ),
        titulo("La leyenda", 2),
        con(
            "Cuenta la leyenda que Hércules venció aquí al gigante Gerión y mandó construir una torre sobre su \
             tumba.",
            &["Hércules", "Gerión"],
        ),
        titulo("El faro", 2),
        con(
            "Da cuatro destellos cada veinte segundos, y se ve desde más de veinte millas.",
            &[],
        ),
    ];
    let indice = [
        (0, "Torre de Hércules", 0),
        (5, "Historia", 1),
        (7, "La leyenda", 1),
        (9, "El faro", 1),
    ]
    .map(|(b, titulo, nivel)| Punto {
        titulo: titulo.to_owned(),
        nivel,
        sitio: en(0, b, 0),
    });
    let articulo = Articulo {
        ruta: "C/Torre_de_Hércules".to_owned(),
        titulo: "Torre de Hércules".to_owned(),
        sitio: Sitio::default(),
        libro: Texto {
            titulo: Some("Torre de Hércules".to_owned()),
            formato: FORMATO.to_owned(),
            capitulos: vec![Capitulo { bloques }],
            indice: indice.to_vec(),
            recursos: vec![Recurso {
                nombre: "C/torre.webp".to_owned(),
                medida: Some((220, 330)),
            }],
            ..Texto::default()
        },
    };
    let de = Enciclopedia {
        titulo: "Wikipedia".to_owned(),
        resumen: Some("La enciclopedia libre en español, para leerla sin conexión.".to_owned()),
        autor: Some("Wikipedia".to_owned()),
        editor: Some("Kiwix".to_owned()),
        fecha: Some("2026-10-14".to_owned()),
        idioma: Some("es".to_owned()),
        licencia: Some("CC BY-SA 4.0".to_owned()),
        articulos: 2_011_845,
        portada: "C/Wikipedia:Portada".to_owned(),
    };
    poner_muestra(s, Especie::Libro, "Torre de Hércules.zim", |s, pase| {
        let abierta = Abierta { de, articulo };
        let nombre = "wikipedia.zim".to_owned();
        let mut v = Lector::de_enciclopedia(s, pase, abierta, None, nombre, Apuntes::default());
        let como = match que {
            Tomo::Indice => Libro::Indice,
            Tomo::Ficha => Libro::Ficha,
            Tomo::Articulo | Tomo::Buscar => Libro::Pagina,
        };
        v.de_muestra(s, como, Sitio::default(), lamina());
        if que == Tomo::Buscar {
            let hay = [
                "Faro",
                "Faro de Vilán",
                "Faro de Alejandría",
                "Faro de Finisterre",
            ];
            let hay = hay.map(|t| Titulo {
                titulo: t.to_owned(),
                ruta: format!("C/{t}"),
            });
            v.buscando_titulos(s, "faro", hay.to_vec());
        }
        Box::new(v)
    });
}

/// Un informe: títulos, lista, tabla, código y cita. Es lo que sale de un Word o de un Markdown.
pub(crate) fn informe(s: &mut State) {
    let celda = |t: &str, cabecera| Celda {
        enlaces: Vec::new(),
        texto: t.to_owned(),
        cabecera,
        ancho: 1,
    };
    let fila = |c: [&str; 4], cabecera| c.map(|t| celda(t, cabecera)).to_vec();
    let punto = |t: &str, marca: &str, hondo| {
        Bloque::Parrafo(Parrafo {
            marca: Some(marca.to_owned()),
            ..parrafo(t, Clase::Punto(hondo))
        })
    };
    let bloques = vec![
        Bloque::Parrafo(parrafo("Mareas en la ría", Clase::Titulo(1))),
        Bloque::Parrafo(parrafo(
            "Este informe resume las mediciones de tres mareógrafos durante el otoño. Las alturas están en \
             metros sobre el cero del puerto y las horas, en horario local.",
            Clase::Normal,
        )),
        Bloque::Parrafo(parrafo("Qué se ha medido", Clase::Titulo(2))),
        punto("La altura de cada pleamar y de cada bajamar.", "•", 0),
        punto("El viento en la bocana, porque adelanta o retrasa la marea.", "•", 0),
        punto("Solo con rachas de más de 40 km/h.", "◦", 1),
        punto("La presión del aire.", "•", 0),
        Bloque::Tabla(vec![
            fila(["Puerto", "Pleamar", "Bajamar", "Observaciones"], true),
            fila(["Muros", "3,92", "0,41", "Marea viva el 14 de noviembre, con mar de fondo del noroeste"], false),
            fila(["Noia", "3,71", "0,58", "Sin incidencias"], false),
            fila(["Portosín", "3,85", "0,44", "El sensor estuvo parado dos días"], false),
        ]),
        Bloque::Parrafo(parrafo("Cómo se ha calculado", Clase::Titulo(2))),
        Bloque::Parrafo(Parrafo {
            texto: "fn altura(horas: f64) -> f64 {\n    let t = horas / 12.42;\n    2.15 + 1.75 * (t * TAU).cos()\n}"
                .to_owned(),
            clase: Clase::Tal,
            marca: Some("rust".to_owned()),
            ..Parrafo::default()
        }),
        Bloque::Parrafo(parrafo(
            "La luna manda y el viento corrige: con temporal del sur, la pleamar llega antes y más alta.",
            Clase::Cita,
        )),
    ];
    poner_muestra(
        s,
        Especie::Documento,
        "Mareas en la ría.docx",
        |s, pase| {
            let libro = Texto {
                titulo: Some("Mareas en la ría".to_owned()),
                idioma: Some("es".to_owned()),
                formato: "Word".to_owned(),
                capitulos: vec![Capitulo { bloques }],
                ..Texto::default()
            };
            let mut v = Lector::nuevo(
                s,
                pase,
                libro,
                None,
                "x.docx".to_owned(),
                Apuntes::default(),
            );
            v.de_muestra(s, Libro::Pagina, Sitio::default(), lamina());
            Box::new(v)
        },
    );
}

const FOLIO: &str = "Las mareas de la ría\n\nLa marea sube dos veces al día y otras dos baja, y entre una pleamar\ny la \
siguiente pasan doce horas y veinticinco minutos. Quien vive en el\npuerto no mira el reloj: mira la piedra \
mojada del muelle.\n\nCuando la luna y el sol tiran a la vez, la marea es viva y descubre\nlos bajos que el \
resto del mes no se ven. A la semana llega la marea\nmuerta, que apenas se nota.\n\nEl viento también manda. Con \
temporal del sur el agua entra antes y\nmás alta, y la tabla de mareas se queda corta. Por eso los viejos\nla \
leen con un dedo levantado.\n\nEn estas páginas se cuenta cómo se midió la marea durante un año, con\nqué \
aparatos y qué se aprendió. Los números están al final; lo que\nimporta, antes.";

/// Un folio escrito: cada letra es una mancha en su sitio, que es lo que se ve de una página desde lejos.
fn folio() -> (
    crate::visor::lamina::Cuadro,
    undaload_engines::taller::PaginaPdf,
) {
    const ANCHO: usize = 1190;
    const ALTO: usize = 1684;
    let mut puntos = vec![255_u8; ANCHO * ALTO * 4];
    let mut letras = Vec::new();
    let (mut x, mut y) = (0.12_f32, 0.12_f32);
    for (i, c) in FOLIO.chars().enumerate() {
        // El título, más grande.
        let (w, h) = if i < 21 {
            (0.018, 0.022)
        } else {
            (0.0108, 0.0125)
        };
        match c {
            '\n' => {
                letras.push([0.0; 4]);
                x = 0.12;
                y += h * 1.9;
            }
            ' ' => {
                letras.push([x, y, 0.0, 0.0]);
                x += w;
            }
            _ => {
                letras.push([x, y, w, h]);
                let alto = if "bdfhkltíáéóL".contains(c) {
                    0.0
                } else {
                    h * 0.28
                };
                let en = |v: f32, de: usize| (v * de as f32) as usize;
                for fila in en(y + alto, ALTO)..en(y + h * 0.86, ALTO) {
                    for columna in en(x + w * 0.12, ANCHO)..en(x + w * 0.82, ANCHO) {
                        let p = (fila * ANCHO + columna) * 4;
                        puntos[p..p + 3].copy_from_slice(&[92, 86, 82]);
                    }
                }
                x += w;
            }
        }
    }
    let hoja = crate::visor::lamina::Cuadro::inventado(ANCHO as u32, ALTO as u32, puntos);
    let texto = undaload_engines::taller::PaginaPdf {
        texto: FOLIO.to_owned(),
        letras,
        ..Default::default()
    };
    (hoja, texto)
}

pub(crate) fn pdf(s: &mut State, que: &str) {
    use undaload_engines::taller::{DatosPdf, IrPdf, PuntoPdf};
    s.lengua = que_traduce();
    let punto = |titulo: &str, nivel, pagina| PuntoPdf {
        titulo: titulo.to_owned(),
        nivel,
        ir: Some(IrPdf { pagina, y: 0.0 }),
    };
    let datos = DatosPdf {
        titulo: Some("Las mareas de la ría".to_owned()),
        autor: Some("Servicio de Puertos".to_owned()),
        se_copia: true,
        indice: vec![
            punto("Las mareas", 0, 0),
            punto("Vivas y muertas", 1, 1),
            punto("Cómo se midió", 0, 3),
            punto("Los aparatos", 1, 4),
            punto("Tablas", 0, 8),
        ],
        ..DatosPdf::default()
    };
    poner_muestra(
        s,
        Especie::Documento,
        "Las mareas de la ría.pdf",
        |s, pase| {
            Box::new(super::papel::Papel::de_muestra(
                s,
                pase,
                folio(),
                datos,
                que,
            ))
        },
    );
}

const CODIGO: &str = r#"//! La altura de la marea en un puerto, hora a hora.

use std::f64::consts::TAU;

/// Horas entre dos pleamares.
const PERIODO: f64 = 12.42;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puerto {
    pub nombre: &'static str,
    pub media: f64,
    pub amplitud: f64,
}

impl Puerto {
    /// Metros sobre el cero del puerto, `horas` después de la pleamar.
    pub fn altura(&self, horas: f64) -> f64 {
        let vuelta = horas / PERIODO * TAU;
        self.media + self.amplitud * vuelta.cos()
    }
}

fn main() {
    let muros = Puerto { nombre: "Muros", media: 2.15, amplitud: 1.75 };
    for hora in 0..=12 {
        let metros = muros.altura(f64::from(hora));
        // Una barra por cada diez centímetros.
        let barra = "▒".repeat((metros * 10.0) as usize);
        println!("{hora:>2} h  {metros:.2} m  {barra}");
    }
}
"#;

pub(crate) fn codigo(s: &mut State) {
    poner_muestra(s, Especie::Documento, "marea.rs", |s, pase| {
        let leido = Plano {
            contenido: CODIGO.to_owned(),
            codificacion: "UTF-8".to_owned(),
            lengua: Some("rust".to_owned()),
            recortado: false,
        };
        Box::new(Tal::nuevo(s, pase, leido).ya_coloreado())
    });
}

pub(crate) fn subtitulos(s: &mut State) {
    let dicho = [
        (1_200, 3_900, "El faro lleva cien años encendido."),
        (
            4_300,
            7_100,
            "—¿Y quién lo cuida ahora?\n—Nadie. Se cuida solo.",
        ),
        (
            9_800,
            12_600,
            "Cuando sube la niebla se oye la sirena desde el pueblo.",
        ),
        (
            14_000,
            17_450,
            "Mi abuela decía que cada toque era un barco que volvía.",
        ),
    ];
    poner_muestra(s, Especie::Documento, "El faro.srt", |_, _| {
        let frases = (0..9_u64)
            .flat_map(|vuelta| {
                dicho.map(|(de, a, texto)| Frase {
                    de: de + vuelta * 21_000,
                    a: a + vuelta * 21_000,
                    texto: texto.to_owned(),
                })
            })
            .collect();
        Box::new(DeVideo::nuevo(Subtitulos {
            formato: "SubRip".to_owned(),
            frases,
        }))
    });
}

pub(crate) fn tabla(s: &mut State) {
    const PUERTOS: [&str; 7] = [
        "Muros",
        "Noia",
        "Portosín",
        "Camariñas",
        "Laxe",
        "Malpica",
        "Fisterra",
    ];
    poner_muestra(s, Especie::Documento, "Mareas de noviembre.xlsx", |_, _| {
        let hoja = |nombre: &str, corre: usize| Hoja {
            nombre: nombre.to_owned(),
            tabla: Tabla {
                cabecera: [
                    "Fecha",
                    "Puerto",
                    "Pleamar (m)",
                    "Bajamar (m)",
                    "Coeficiente",
                    "Viento",
                    "Observaciones",
                ]
                .map(str::to_owned)
                .to_vec(),
                filas: (0..210)
                    .map(|n| {
                        let k = (n + corre) % 30;
                        vec![
                            format!("{:02}/11/2026", n / 7 + 1),
                            PUERTOS[n % 7].to_owned(),
                            format!("3,{:02}", (k * 7 + n % 7 * 5) % 100),
                            format!("0,{:02}", (k * 3 + n % 7 * 4) % 100),
                            (40 + (k * 13) % 78).to_string(),
                            format!("{} km/h", 6 + (k * 11) % 48),
                            if n % 9 == 0 {
                                "Mar de fondo del noroeste, con rompiente en la bocana"
                            } else {
                                ""
                            }
                            .to_owned(),
                        ]
                    })
                    .collect(),
                columnas: 7,
                recortada: false,
                faltan: false,
            },
        };
        Box::new(Tablas::nuevas(vec![hoja("Noviembre", 0), hoja("Diciembre", 11)]).ya_ordenada(2))
    });
}

pub(crate) fn json(s: &mut State) {
    let nudo = |hondo, clave: Option<&str>, valor, debajo| Nudo {
        hondo,
        clave: clave.map(str::to_owned),
        valor,
        debajo,
    };
    let texto = |t: &str| Valor::Texto(t.to_owned());
    let numero = |t: &str| Valor::Numero(t.to_owned());
    poner_muestra(s, Especie::Documento, "faros.json", |_, _| {
        let mut nudos = vec![
            nudo(0, None, Valor::Objeto(4), 0),
            nudo(1, Some("fuente"), texto("Cuaderno de faros, 1902"), 0),
            nudo(1, Some("revisado"), Valor::Logico(true), 0),
            nudo(1, Some("siguiente"), Valor::Nulo, 0),
            nudo(1, Some("faros"), Valor::Lista(3), 18),
        ];
        for (nombre, altura, x, y) in [
            ("Finisterre", "143", "42.8826", "-9.2719"),
            ("Vilán", "125", "43.1603", "-9.2106"),
            ("Torre de Hércules", "106", "43.3859", "-8.4065"),
        ] {
            nudos.extend([
                nudo(2, None, Valor::Objeto(3), 5),
                nudo(3, Some("nombre"), texto(nombre), 0),
                nudo(3, Some("altura"), numero(altura), 0),
                nudo(3, Some("sitio"), Valor::Lista(2), 2),
                nudo(4, None, numero(x), 0),
                nudo(4, None, numero(y), 0),
            ]);
        }
        nudos[0].debajo = nudos.len() as u32 - 1;
        Box::new(Arbol::nuevo(Json {
            nudos,
            recortado: false,
        }))
    });
}

fn dato(nombre: &str, valor: &str) -> Dato {
    Dato {
        nombre: nombre.to_owned(),
        valor: valor.to_owned(),
    }
}

pub(crate) fn torrent(s: &mut State) {
    poner_muestra(
        s,
        Especie::Documento,
        "faros-de-galicia.torrent",
        |s, pase| {
            let ficha = Sabido {
                tipo: "Torrent".to_owned(),
                titulo: Some("Faros de Galicia, archivo fotográfico".to_owned()),
                datos: vec![
                    dato("Tamaño", "4,2 GB en 38 archivos"),
                    dato("Creado", "14 de noviembre de 2026"),
                    dato("Rastreadores", "udp://tracker.ejemplo.org:1337"),
                    dato("Privado", "No"),
                    dato("Identificador", "3f9a1c0b7e52d84466a0be1f7d2c9e58a4b3f071"),
                ],
                de_la_lista: "Archivos".to_owned(),
                lista: (1..=38)
                    .map(|n| {
                        dato(
                            &format!("Fotos/{n:02} faro.tif"),
                            &format!("{},{} MB", 90 + n, n % 10),
                        )
                    })
                    .collect(),
                letra: false,
            };
            Box::new(Ficha::nueva(s, pase, ficha, None))
        },
    );
}

/// Un libro que llegó cortado, y se puede volver a pedir.
pub(crate) fn incompleto(s: &mut State) {
    poner_muestra(s, Especie::Libro, "Los pazos de Ulloa.epub", |s, pase| {
        let pase = Pase {
            descarga: Some("aa".to_owned()),
            ..pase.clone()
        };
        super::incompleto(s, &pase)
    });
}

/// Algo que la app no lee y sí conoce, sin nada en el Mac que lo abra.
pub(crate) fn que_es(s: &mut State) {
    use undaload_engines::taller::Fallo;
    poner_muestra(s, Especie::Otro, "Cartel de feria.cdr", |s, pase| {
        Box::new(Ficha::de_lo_que_no(s, pase, &Fallo::Desconocido, None))
    });
}

/// Un registro de gigas, por la mitad.
pub(crate) fn largo(s: &mut State) {
    use super::largo::{Origen, visor};
    use undaload_engines::taller::ParteLarga;
    fn parte(cual: u32) -> ParteLarga {
        let antes = 41_286_330 + 400 * u64::from(cual) - 400 * 1_204;
        let contenido = (0..400)
            .map(|n| {
                format!(
                    "2026-11-14T07:{:02}:{:02}Z faro-{} luz={} giro={:.1}s alcance={}mn\n",
                    n / 60,
                    n % 60,
                    n % 7 + 1,
                    if n % 31 == 0 { "apagada" } else { "encendida" },
                    7.5 + f64::from(n % 4) / 10.0,
                    18 + n % 6
                )
            })
            .collect();
        ParteLarga {
            cual,
            partes: 2_610,
            antes,
            lectura: undaload_engines::taller::lectura::Lectura::Texto(Plano {
                contenido,
                codificacion: "UTF-8".to_owned(),
                lengua: None,
                recortado: false,
            }),
        }
    }
    poner_muestra(s, Especie::Documento, "servidor.log", |s, pase| {
        let de = Origen::Inventado(parte);
        visor(s, pase, de, "servidor.log".to_owned(), parte(1_204), false)
            .unwrap_or_else(|| unreachable!("es un texto"))
    });
}

/// Algo que no se lee, con lo que se ha encontrado dentro.
pub(crate) fn previa(s: &mut State) {
    use undaload_engines::taller::Fallo;
    poner_muestra(s, Especie::Otro, "Planta del faro.dwg", |s, pase| {
        let (ancho, alto) = (640_i32, 400_i32);
        // Unas paredes sobre crema, como las que deja AutoCAD.
        let puntos = (0..alto)
            .flat_map(|y| (0..ancho).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let pared = |de: i32, a: i32, n: i32| (de..a).contains(&n);
                let marco = pared(80, 560, x) && pared(60, 340, y);
                let hueco = pared(88, 552, x) && pared(68, 332, y);
                let tabique = pared(316, 324, x) && pared(60, 240, y);
                let torre = {
                    let d = f64::from((x - 440).pow(2) + (y - 200).pow(2)).sqrt();
                    (56.0..62.0).contains(&d)
                };
                if (marco && !hueco) || tabique || torre {
                    [60, 48, 40, 255]
                } else {
                    [226, 239, 244, 255]
                }
            })
            .collect();
        let sabido = super::ficha::Sabido {
            ficha: Some(Sabido {
                tipo: "Plano de AutoCAD".to_owned(),
                datos: vec![dato("Versión", "AutoCAD 2010")],
                de_la_lista: "Texto que lleva dentro".to_owned(),
                lista: [
                    "ACAD_LAYOUT",
                    "Planta baja",
                    "Escalera de caracol",
                    "Linterna",
                ]
                .map(|t| dato(t, ""))
                .to_vec(),
                ..Sabido::default()
            }),
            previa: Some(crate::visor::lamina::Cuadro::inventado(
                ancho as u32,
                alto as u32,
                puntos,
            )),
        };
        Box::new(Ficha::de_lo_que_no(
            s,
            pase,
            &Fallo::Desconocido,
            Some(sabido),
        ))
    });
}

/// Una pieza en tres dimensiones: la linterna de un faro, hecha a torno.
pub(crate) fn pieza(s: &mut State, alambre: bool) {
    use undaload_engines::taller::DatosMalla;
    use undaload_engines::taller::lectura::malla::{self, Mirada3d};
    /// El perfil: lo lejos del eje y la altura.
    const PERFIL: [(f32, f32); 12] = [
        (0.0, 0.0),
        (34.0, 0.0),
        (30.0, 6.0),
        (22.0, 70.0),
        (30.0, 74.0),
        (30.0, 79.0),
        (17.0, 79.0),
        (17.0, 100.0),
        (22.0, 102.0),
        (12.0, 112.0),
        (2.0, 118.0),
        (0.0, 128.0),
    ];
    const VUELTAS: usize = 48;
    poner_muestra(s, Especie::Documento, "Faro de Vilán.stl", |_, _| {
        let mut off = format!(
            "OFF\n{} {} 0\n",
            PERFIL.len() * VUELTAS,
            (PERFIL.len() - 1) * VUELTAS
        );
        for (r, alto) in PERFIL {
            for n in 0..VUELTAS {
                let (s, c) = (n as f32 / VUELTAS as f32 * std::f32::consts::TAU).sin_cos();
                off.push_str(&format!("{} {alto} {}\n", r * c, r * s));
            }
        }
        for i in 0..PERFIL.len() - 1 {
            for n in 0..VUELTAS {
                let m = (n + 1) % VUELTAS;
                let en = |i: usize, n: usize| i * VUELTAS + n;
                off.push_str(&format!(
                    "4 {} {} {} {}\n",
                    en(i, n),
                    en(i + 1, n),
                    en(i + 1, m),
                    en(i, m)
                ));
            }
        }
        let suya = malla::leer(
            &mut std::io::Cursor::new(off.into_bytes()),
            "faro.off",
            None,
        )
        .unwrap_or_else(|_| unreachable!("está bien hecha"));
        let datos = DatosMalla {
            formato: "Pieza STL".to_owned(),
            triangulos: suya.triangulos() as u64,
            puntos: suya.vertices() as u64,
            mide: [68.0, 68.0, 128.0],
            unidad: Some("mm".to_owned()),
            reparos: Vec::new(),
        };
        let v = crate::visor::pieza::Pieza::nueva(None, datos);
        // Del tamaño de la ventana de cada captura no se sabe nada aquí: se pinta cuando se coloca.
        let pintor = move |v: &Mirada3d| {
            let mut puntos = vec![0; v.ancho as usize * v.alto as usize * 4];
            malla::pintar(&suya, v, &mut puntos, &|| true);
            crate::visor::lamina::Cuadro::inventado(v.ancho, v.alto, puntos)
        };
        Box::new(v.con_pintor(Box::new(pintor), alambre))
    });
}

pub(crate) fn desconocido(s: &mut State) {
    use undaload_engines::taller::Fallo;
    poner_muestra(s, Especie::Otro, "sondeo-ría.bathy", |s, pase| {
        let datos = vec![dato("Extensión", ".bathy"), dato("Tamaño", "18,4 MB")];
        Box::new(
            Ficha::de_lo_que_no(s, pase, &Fallo::Desconocido, None).conocida(
                "Documento",
                "QGIS",
                datos,
            ),
        )
    });
}
