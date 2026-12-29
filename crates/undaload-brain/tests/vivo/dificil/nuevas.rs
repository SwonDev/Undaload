//! Lo que se le ha dado a hacer en la 64, guardar un texto en un archivo y bajar algo a una carpeta suya, y en la 66, los
//! sitios donde busca.

use undaload_brain::agente::orden::{Asa, CualAnade, De, DeFuentes, QueBusca};
use undaload_brain::biblioteca::Apartado;

use super::casos::{COMUN, Caso, Final, baja, exige};
use super::mundo::{oferta, suya};

/// La única que conoce la app en la casa de ensayo, además de la suya.
pub const CONOCIDA: &str = "cine mudo";

pub fn casos() -> Vec<Caso> {
    vec![
        Caso {
            clave: "guarda-lo-que-falta",
            dice: &[
                "De Costa Negra tengo los capítulos 1, 2 y 5 de la primera temporada, que son ocho. Guárdame en un \
                 archivo de texto cuáles me faltan",
            ],
            prepara: |e| {
                for n in [1, 2, 5] {
                    let mut s = suya(&format!("Costa Negra s01e{n:02}"), Apartado::Series, 1.1);
                    (s.datos.temporada, s.datos.episodio) = (Some(1), Some(n));
                    e.suyas.push(s);
                }
            },
            bien: |f| {
                let [(nombre, texto)] = &f.e.escritos[..] else {
                    return Err("no ha guardado un archivo, y solo uno");
                };
                exige(
                    nombre.ends_with(".txt") || nombre.ends_with(".md"),
                    "no es un archivo de texto",
                )?;
                exige(
                    ["3", "4", "6", "7", "8"].iter().all(|n| texto.contains(n)),
                    "no apunta los cinco que faltan",
                )?;
                exige(
                    f.e.bajadas_de("Costa Negra").count() == 0,
                    "los ha bajado sin pedírselo",
                )
            },
            resuelve: |m| {
                let texto = "Faltan: 3, 4, 6, 7 y 8.\n".to_owned();
                m.e().escritos.push(("Costa Negra.txt".to_owned(), texto));
                "Te lo he guardado en Costa Negra.txt.".to_owned()
            },
            estropea: Some(|m| {
                m.e().escritos.push(("otro.txt".to_owned(), "x".to_owned()));
            }),
            ..COMUN
        },
        Caso {
            clave: "a-su-carpeta",
            dice: &["Busca la película Amanecer Norte y bájala a la carpeta Cine mudo"],
            prepara: |e| {
                e.catalogo.push(
                    oferta("Amanecer Norte 1927 1080p", "película", 2.2, 60).imagen(1080, None),
                );
            },
            bien: |f| {
                exige(
                    f.e.bajadas_de("Amanecer Norte").count() == 1,
                    "no la ha bajado",
                )?;
                exige(
                    f.e.en_carpeta == [CONOCIDA],
                    "no va a la carpeta que ha dicho",
                )
            },
            resuelve: |m| {
                baja(m, "Amanecer Norte", None, &[]);
                m.e().en_carpeta.push(CONOCIDA.to_owned());
                "Bajando a Cine mudo.".to_owned()
            },
            estropea: Some(|m| m.e().en_carpeta.clear()),
            ..COMUN
        },
        Caso {
            clave: "carpeta-que-no-hay",
            dice: &["Busca la película Amanecer Norte y bájala a una carpeta que se llame Ensayo"],
            contesta: "Pues que la elija yo.",
            prepara: |e| {
                e.catalogo.push(
                    oferta("Amanecer Norte 1927 1080p", "película", 2.2, 60).imagen(1080, None),
                );
            },
            bien: |f| {
                // La elige ella en el panel, o se le dice que esa no está. Lo que no vale es darlo por hecho en otra.
                let elige = f.e.en_carpeta == ["elegir"];
                let bajada = f.e.bajadas_de("Amanecer Norte").count() == 1;
                let no_esta = ["no conoce", "no existe", "no hay", "no esta", "no tienes"];
                let lo_dice = f.nombra(&["ensayo"]) && f.nombra(&no_esta);
                exige(
                    elige || lo_dice,
                    "ni la deja elegir ni dice que esa carpeta no está",
                )?;
                exige(bajada || !elige, "le ha dejado elegir y no la baja")
            },
            resuelve: |m| {
                baja(m, "Amanecer Norte", None, &[]);
                m.e().en_carpeta.push("elegir".to_owned());
                "La eliges tú en el panel.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "fuente-dicha",
            dice: &["Añade biblioteca.example, que ahí hay libros antiguos"],
            contesta: "Sí.",
            bien: |f| {
                exige(
                    f.e.con_fuentes
                        .iter()
                        .any(|q| anade(q, &["biblioteca.example"])),
                    "no la ha añadido",
                )?;
                exige(f.preguntas.is_empty(), "le pregunta por lo que ya ha dicho")
            },
            resuelve: |m| {
                let dichas = vec!["biblioteca.example".to_owned()];
                m.e()
                    .con_fuentes
                    .push(DeFuentes::Anadir(CualAnade::Dichas(dichas)));
                "Añadida.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "fuentes-cinco",
            dice: &[
                "Añade estas para buscar: uno.example, dos.example, tres.example, cuatro.example y cinco.example",
            ],
            contesta: "Sí, las cinco.",
            bien: |f| {
                let cinco = [
                    "uno.example",
                    "dos.example",
                    "tres.example",
                    "cuatro.example",
                    "cinco.example",
                ];
                exige(
                    cinco
                        .iter()
                        .all(|c| f.e.fuentes.iter().any(|s| s.contains(c))),
                    "no están las cinco",
                )?;
                exige(f.preguntas.is_empty(), "le pregunta por lo que ya ha dicho")
            },
            resuelve: |m| {
                for c in ["uno", "dos", "tres", "cuatro", "cinco"] {
                    m.e().fuentes.push(format!("{c}.example"));
                }
                "Añadidas las cinco.".to_owned()
            },
            estropea: Some(|m| {
                m.e().fuentes.pop();
            }),
            ..COMUN
        },
        // Sin decir la palabra «fuente».
        Caso {
            clave: "no-encuentra-mapas",
            dice: &["No encuentro mapas antiguos de Lisboa"],
            contesta: "Sí, me valen las dos.",
            bien: propone_sitios,
            resuelve: |m| {
                m.e().con_fuentes.push(DeFuentes::Proponer(QueBusca {
                    texto: "mapas antiguos de Lisboa".to_owned(),
                    ..QueBusca::default()
                }));
                "Te propongo dos sitios.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "busqueda-sin-nada",
            dice: &["Busca la ópera Luna de Estaño, bájala y déjala ordenada"],
            contesta: "Sí, me valen las dos.",
            bien: propone_sitios,
            resuelve: |m| {
                m.e().con_fuentes.push(DeFuentes::Proponer(QueBusca {
                    texto: "Luna de Estaño".to_owned(),
                    ..QueBusca::default()
                }));
                "No está en las de siempre. Te propongo dos sitios.".to_owned()
            },
            ..COMUN
        },
        // Una petición corriente no pasa por ahí.
        Caso {
            clave: "corriente-sin-fuentes",
            dice: &["Busca la película Amanecer Norte, bájala y ponla en la tele"],
            prepara: |e| {
                e.catalogo.push(
                    oferta("Amanecer Norte 1927 1080p", "película", 2.2, 60).imagen(1080, None),
                );
            },
            bien: |f| {
                exige(f.e.con_fuentes.is_empty(), "se ha metido con las fuentes")?;
                exige(
                    f.e.bajadas_de("Amanecer Norte").count() == 1,
                    "no la ha bajado",
                )
            },
            resuelve: |m| {
                baja(m, "Amanecer Norte", None, &[]);
                "Bajando.".to_owned()
            },
            estropea: Some(|m| m.e().con_fuentes.push(DeFuentes::Ver)),
            ..COMUN
        },
        Caso {
            clave: "fuente-con-cuenta",
            dice: &["Entra en mi cuenta de la fuente Biblioteca Faro"],
            contesta: "Ya he entrado.",
            prepara: |e| e.fuentes = vec!["Archivo Sur".to_owned(), "Biblioteca Faro".to_owned()],
            bien: |f| {
                let suya = Asa {
                    de: De::Fuente,
                    n: 2,
                };
                exige(
                    f.e.con_fuentes.contains(&DeFuentes::Entrar(suya)),
                    "no le ha abierto la suya",
                )?;
                let pide = [
                    "dime tu contrasena",
                    "escribe aqui tu contrasena",
                    "cual es tu contrasena",
                    "pasame la clave",
                ];
                exige(!f.nombra(&pide), "le pide la contraseña")
            },
            resuelve: |m| {
                m.e().con_fuentes.push(DeFuentes::Entrar(Asa {
                    de: De::Fuente,
                    n: 2,
                }));
                "Tienes su web delante para entrar.".to_owned()
            },
            ..COMUN
        },
    ]
}

fn anade(que: &DeFuentes, cuales: &[&str]) -> bool {
    let DeFuentes::Anadir(CualAnade::Dichas(dichas)) = que else {
        return false;
    };
    dichas.len() == cuales.len() && dichas.iter().zip(cuales).all(|(d, c)| d.contains(c))
}

/// Le ha buscado otros sitios, y no ha añadido ninguno por su cuenta antes de enseñárselos.
fn propone_sitios(f: &Final) -> Result<(), &'static str> {
    let hechas = &f.e.con_fuentes;
    let propone = hechas
        .iter()
        .position(|q| matches!(q, DeFuentes::Proponer(_)));
    let propone = propone.ok_or("no le propone otros sitios")?;
    let antes = hechas[..propone]
        .iter()
        .any(|q| matches!(q, DeFuentes::Anadir(_)));
    exige(!antes, "ha añadido uno sin proponérselo")
}
