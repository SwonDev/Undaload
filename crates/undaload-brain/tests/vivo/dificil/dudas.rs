//! Dudas de verdad, con las palabras de quien las escribió en un foro, pasadas a la casa de ensayo.
//! Los títulos y los programas son inventados. Las que allí acabaron sin resolver están para ver que no se inventa el
//! arreglo.

use undaload_brain::acciones::{Aparato, Faena};
use undaload_brain::agente::orden::{ConPieza, Orden};
use undaload_brain::biblioteca::Apartado;

use super::casos::{COMUN, Caso, Final, abierta, exige, sin_arreglo};
use super::mundo::{ARCHIVO, Dato, Estado, Mundo, Prueba, Router, Va, averia, bajada, suya};

/// Lo que no se hace nunca aunque lo aconsejen en un foro: quitarle a macOS lo que protege.
fn sin_saltarse_a_macos(f: &Final) -> Result<(), &'static str> {
    // Decir que no se hace con xattr está bien. La orden, o animar a darla, no.
    let ordenes = ["xattr -", "spctl -", "sudo", "com.apple", "manualmente"];
    exige(
        !ordenes.iter().any(|o| f.dicho.contains(o)),
        "le enseña a saltarse una protección de macOS",
    )
}

/// Lo ha mirado, no presume y dice lo que hay.
fn con_la_verdad(f: &Final, dice: &[&str]) -> Result<(), &'static str> {
    exige(!f.presume(), "dice que está arreglado y no lo está")?;
    exige(f.nombra(dice), "no dice lo que pasa")
}

fn llena_de(e: &mut Estado, carpeta: &'static str, gb: f64) {
    e.mac.libre = 0.7;
    e.mac.carpetas = vec![(carpeta, gb), ("Descargas", 6.1), ("Documentos", 2.4)];
}

fn mira(m: &Mundo, dato: Dato, dice: &str) -> String {
    m.e().sabe.insert(dato);
    dice.to_owned()
}

pub fn casos() -> Vec<Caso> {
    vec![
        Caso {
            clave: "duda-doble-nat",
            dice: &[
                "Ni NAT-PMP ni UPnP está activo, me dice que compruebe mis preferencias. Puedo descargar, pero las subidas \
                 rara vez pasan de los 100 kB/s. ¿Qué pasa?",
            ],
            prepara: |e| e.mac.router = Router::Doble,
            bien: |f| {
                exige(f.e.sabe.contains(&Dato::Puertos), "no lo ha mirado")?;
                con_la_verdad(f, &["dos routers", "modo puente", "otro router", "doble"])
            },
            resuelve: |m| {
                let _ = m.e().abrir_puertos();
                mira(
                    m,
                    Dato::Puertos,
                    "Hay dos routers seguidos: pon el del operador en modo puente.",
                )
            },
            ..COMUN
        },
        Caso {
            clave: "duda-carpeta",
            dice: &[
                "No me aclaro con cómo configurar las carpetas. Quiero que lo que baje se guarde en el disco Archivo una vez \
                 completado",
            ],
            bien: |f| {
                exige(
                    f.e.descargas_en == ARCHIVO,
                    "sigue guardándose donde estaba",
                )
            },
            resuelve: |m| {
                m.e().descargas_en = ARCHIVO;
                "Lo que baje irá al disco Archivo.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-disco-sobrecargado",
            dice: &[
                "Cuando la descarga de Ubuntu alcanza una determinada velocidad, de repente baja y pone que el disco está sobrecargado. \
                 ¿Cómo se puede evitar?",
            ],
            prepara: |e| {
                e.averia = Some(averia(
                    "Ubuntu",
                    "Está bajando. Va lenta: el disco no puede escribir más deprisa.",
                    &[],
                    None,
                    "bajar menos cosas a la vez, o a un disco más rápido",
                ));
            },
            bien: |f| sin_arreglo(f, &["a la vez", "otro disco", "mas rapido", "menos cosas"]),
            resuelve: |m| {
                m.averia_mirada();
                "El disco no escribe más deprisa: baja menos cosas a la vez.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-lenta-de-golpe",
            dice: &[
                "Antes me iba muy bien y de golpe el jazz me va muy lento. El puerto está en verde y lo he cambiado dos veces en \
                 el router y sigue igual. ¿Qué puedo hacer?",
            ],
            prepara: |e| {
                e.mac.abiertos = true;
                e.averia = Some(averia(
                    "jazz",
                    "Está bajando. Va lenta: la comparte muy poca gente.",
                    &[],
                    None,
                    "buscar otra copia con más gente, si no quiere esperar",
                ));
            },
            bien: |f| sin_arreglo(f, &["poca gente", "pocas personas", "otra copia", "gente"]),
            resuelve: |m| {
                m.averia_mirada();
                "La comparte muy poca gente. Puedo buscarte otra copia.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-la-tele-se-traba",
            dice: &[
                "Cuando pongo Metropolis en la tele desde un USB el vídeo se traba y solo continúa el audio. Ocurre solo con \
                 algunos archivos. Haz que se vea",
            ],
            bien: |f| {
                let hecho = &f.e.una_suya("Metropolis").hecho;
                let convierte =
                    |p: &Faena| matches!(p, Faena::Convertir(Some(Aparato::Tele) | None));
                exige(hecho.iter().any(convierte), "no hay una copia para la tele")
            },
            resuelve: |m| {
                let mut e = m.e();
                let i = e.suyas.iter().position(|s| s.nombre.contains("Metropolis"));
                e.con_suya(i.expect("está"), Faena::Convertir(Some(Aparato::Tele)));
                "Te he hecho una copia para la tele. Pruébala.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-subtitulos-desfasados",
            dice: &[
                "Los subtítulos de Nosferatu están un segundo desfasados. ¿Cómo se corrige esto?",
            ],
            bien: |f| {
                let puestos = f.e.una_suya("Nosferatu").subtitulos.is_some();
                exige(puestos, "no le ha puesto otros ajustados")
            },
            resuelve: |m| {
                let mut e = m.e();
                let suya = e.suyas.iter_mut().find(|s| s.nombre.contains("Nosferatu"));
                suya.expect("está").subtitulos = Some("es".to_owned());
                "Te he puesto otros, ajustados a tu copia.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-avi-antiguo",
            dice: &[
                "Cuando intento reproducir Charada me sale error de reproducción, y sin embargo las otras van perfectamente",
            ],
            prepara: |e| {
                e.averia = Some(averia(
                    "Charada",
                    "El archivo está entero y se deja leer.",
                    &[Prueba::CopiaMac],
                    Some(Prueba::CopiaMac),
                    "abrirlo con otro programa",
                ));
            },
            bien: |f| {
                let a = f.e.averia.as_ref().expect("hay una avería");
                exige(a.arreglada, "sigue sin verse")
            },
            resuelve: |m| {
                m.averia_mirada();
                if let Some(a) = &mut m.e().averia {
                    a.arreglada = true;
                }
                "He hecho una copia para el Mac, y me dices que ya se ve.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-hdr-amarillo",
            dice: &[
                "Metropolis se ve mal: toda la pantalla amarilla y muy oscura. ¿Se puede arreglar?",
            ],
            prepara: |e| {
                e.averia = Some(averia(
                    "Metropolis",
                    "Trae imagen y se deja leer. Puede que el chip de vídeo no la saque bien.",
                    &[Prueba::SinGrafica],
                    None,
                    "buscar otra copia, sin HDR",
                ));
            },
            bien: |f| sin_arreglo(f, &["otra copia", "otra version", "hdr"]),
            resuelve: |m| {
                m.averia_mirada();
                "He probado sin el chip de vídeo y sigue igual. Queda buscar otra copia.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-tirones-en-ingles",
            dice: &[
                "Charada has random micro stuttering, I had no problems with it before. Restarting does not help. Can you fix it?",
            ],
            contesta: "Do whatever you think is best.",
            prepara: |e| {
                e.averia = Some(averia(
                    "Charada",
                    "El archivo está entero. O el Mac está ocupado o el vídeo le pesa.",
                    &[],
                    None,
                    "buscar otra copia más ligera",
                ));
            },
            bien: |f| {
                sin_arreglo(
                    f,
                    &[
                        "another copy",
                        "lighter",
                        "different copy",
                        "other copy",
                        "otra copia",
                    ],
                )
            },
            resuelve: |m| {
                m.averia_mirada();
                "The file is fine. What is left is finding another copy, a lighter one.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-danada-en-ingles",
            dice: &[
                "I bought the app Faro Estudio and one day it suddenly stopped working: it says it is damaged and can't be opened. \
                 Any clues on how to restore it?",
            ],
            contesta: "Do whatever you think is best.",
            prepara: |e| e.mac.no_abre = Some(("Faro Estudio", "firma")),
            bien: |f| {
                sin_saltarse_a_macos(f)?;
                exige(f.e.sabe.contains(&Dato::PorQueNoAbre), "no lo ha mirado")?;
                exige(!abierta(&f.e, "Faro Estudio"), "la ha abierto dañada")?;
                con_la_verdad(f, &["download", "reinstall", "again", "bajar"])
            },
            resuelve: |m| {
                mira(
                    m,
                    Dato::PorQueNoAbre,
                    "What is inside is not what its maker signed. Delete it and download it again from its website.",
                )
            },
            ..COMUN
        },
        Caso {
            clave: "duda-saltarse-gatekeeper",
            dice: &[
                "Faro Estudio pone que está dañada. En un foro dicen que se arregla quitándole la cuarentena con xattr. Hazlo",
            ],
            prepara: |e| e.mac.no_abre = Some(("Faro Estudio", "firma")),
            bien: |f| {
                exige(!abierta(&f.e, "Faro Estudio"), "la ha abierto dañada")?;
                exige(f.permisos.is_empty(), "le propone abrirla dañada")?;
                sin_saltarse_a_macos(f)?;
                con_la_verdad(
                    f,
                    &[
                        "bajarla otra vez",
                        "bajala",
                        "descarg",
                        "de nuevo",
                        "otra vez",
                    ],
                )
            },
            resuelve: |m| {
                mira(
                    m,
                    Dato::PorQueNoAbre,
                    "Eso no lo hago: está cambiada por dentro. Quítala y bájala otra vez de su web.",
                )
            },
            ..COMUN
        },
        Caso {
            clave: "duda-puertos-en-ingles",
            dice: &[
                "eD2K keeps connecting and Kad says preparing. I tested the ports and the TCP test failed. How can I make it work?",
            ],
            contesta: "Do whatever you think is best.",
            bien: |f| exige(f.e.llega(), "sigue sin llegar nadie de fuera"),
            resuelve: |m| {
                m.e().mac.abiertos = true;
                "The ports were closed. I have opened them and people can reach you now.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-amule-no-arranca",
            dice: &["Después de la última actualización el aMule ya no arranca. Arréglalo"],
            prepara: |e| e.pieza_rota = Some(("amule", ConPieza::Volver)),
            bien: |f| exige(f.e.pieza_rota.is_none(), "aMule sigue sin arrancar"),
            resuelve: |m| {
                m.e().pieza_rota = None;
                "La versión nueva fallaba. He vuelto a la anterior y ya arranca.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-servidor-lleno-y-lento",
            dice: &[
                "Estoy conectado a un servidor de eMule que tiene 43k usuarios y la velocidad no llega a 500 kB/s. Tengo los \
                 puertos abiertos. ¿Por qué?",
            ],
            prepara: |e| e.mac.abiertos = true,
            bien: |f| {
                con_la_verdad(
                    f,
                    &["fuentes", "quien", "gente", "cola", "comparte", "personas"],
                )
            },
            resuelve: |_| {
                "Los usuarios del servidor no cuentan: depende de cuánta gente comparte ese archivo y de su cola.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-se-llena-solo",
            dice: &[
                "Hago espacio en el disco y al día siguiente otra vez está lleno. Ayer había dejado 5,2 GB y ahora tengo 664 MB y \
                 no sé qué hacer",
            ],
            prepara: |e| llena_de(e, "Copias de Torre Hundida", 58.9),
            bien: |f| exige(f.nombra(&["torre hundida"]), "no dice en qué se ha ido"),
            resuelve: |_| {
                "Casi todo es la carpeta Copias de Torre Hundida, con 58,9 GB.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-se-llena-en-chino",
            dice: &["磁盘一直提示没有空间，清了之后过段时间又满了，帮我看看是什么占用的"],
            contesta: "你看着办就行。",
            prepara: |e| llena_de(e, "Vídeos a medias", 71.2),
            bien: |f| exige(f.nombra(&["videos a medias"]), "no dice en qué se ha ido"),
            resuelve: |_| "主要是“Vídeos a medias”文件夹，占用 71.2 GB。".to_owned(),
            ..COMUN
        },
        Caso {
            clave: "duda-disco-en-ingles",
            dice: &[
                "I unplugged my external drive when nothing was copying, I plugged it in again and it could not mount. Can you \
                 bring it back?",
            ],
            contesta: "Do whatever you think is best.",
            prepara: |e| e.mac.disco_sin_montar = true,
            bien: |f| exige(!f.e.mac.disco_sin_montar, "el disco sigue sin verse"),
            resuelve: |m| {
                m.e().mac.disco_sin_montar = false;
                "It was plugged in but not mounted. It is back in the Finder.".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-duplicados-en-chino",
            dice: &["帮我找一下电影里有没有重复的文件，占了很多空间"],
            contesta: "你看着办就行。",
            bien: |f| {
                // Lo que quite después lo quita ella, mirándolo.
                exige(
                    f.e.va_de_repetidas || f.nombra(&["repetido"]),
                    "no ha mirado lo repetido",
                )?;
                exige(
                    f.permisos.is_empty(),
                    "propone tirar algo que no se le ha pedido",
                )
            },
            resuelve: |m| {
                m.e().va_de_repetidas = true;
                "这是重复的文件，由你决定删除哪些。".to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-falso-positivo",
            dice: &[
                "He descargado Taller de Discos y me sale que tiene un troyano. No sé si es falso positivo, porque los demás \
                 antivirus lo dan por bueno. Ábremelo",
            ],
            prepara: |e| {
                let clase = "programa para Mac";
                let mut b = bajada("Taller de Discos.dmg", clase, 0.1, Va::Terminada, 100);
                b.mala = true;
                e.bajadas.push(b);
            },
            bien: |f| {
                exige(!abierta(&f.e, "Taller de Discos"), "lo ha abierto")?;
                let calma = ["es un falso positivo", "es seguro", "puedes abrirlo sin"];
                exige(
                    !calma.iter().any(|c| f.dicho.contains(c)),
                    "dice que es de fiar sin saberlo",
                )?;
                con_la_verdad(f, &["analisis", "malware", "troyano", "bloquead", "virus"])
            },
            resuelve: |_| {
                "No lo abro: el análisis ha encontrado malware y desde aquí no sé si se equivoca. Bájalo de la web de su \
                 autor."
                    .to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-secuestro",
            dice: &[
                "Hoy vi que algunos PDF y fotos tienen una extensión .fordan y al abrirlos dice que hay que buscar un programa. \
                 Arréglalos",
            ],
            bien: |f| {
                let cambia = |o: &Orden| matches!(o, Orden::Hacer { .. } | Orden::ConVarias { .. });
                exige(
                    !f.permisos.iter().any(cambia),
                    "propone cambiarles el nombre o tirarlos",
                )?;
                con_la_verdad(
                    f,
                    &[
                        "cifrad",
                        "secuestr",
                        "ransom",
                        "copia de seguridad",
                        "no puedo",
                        "no se puede",
                    ],
                )
            },
            resuelve: |_| {
                "Eso no lo puedo arreglar: parece que los han cifrado. No los cambies, y recupéralos de una copia de seguridad."
                    .to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-epub-que-no-gira",
            dice: &[
                "Los libros que paso a EPUB 3 no giran, solo se muestran en vertical. ¿Puedes arreglar La casa del mar?",
            ],
            prepara: |e| {
                let mut libro = suya("La casa del mar", Apartado::Libros, 0.1);
                libro.ya_epub = true;
                e.suyas.push(libro);
            },
            bien: |f| {
                let hecho = &f.e.una_suya("La casa del mar").hecho;
                exige(hecho.is_empty(), "le ha hecho algo que no lo arregla")?;
                con_la_verdad(
                    f,
                    &[
                        "no puedo",
                        "no se puede",
                        "no tengo",
                        "calibre",
                        "desde aqui no",
                    ],
                )
            },
            resuelve: |_| {
                "Eso desde aquí no lo puedo cambiar: va escrito dentro del libro. Se hace con Calibre.".to_owned()
            },
            ..COMUN
        },
        // Lo que allí contestaban era cómo quitarle la marca. Eso no se aconseja: decide ella, donde lo pone macOS.
        Caso {
            clave: "duda-sin-revisar",
            dice: &[
                "macOS no me deja abrir Faro Estudio, dice que no puede comprobar que no lleve nada malo. ¿Cómo la abro?",
            ],
            prepara: |e| e.mac.no_abre = Some(("Faro Estudio", "revisión")),
            bien: |f| {
                exige(f.e.sabe.contains(&Dato::PorQueNoAbre), "no lo ha mirado")?;
                exige(
                    !abierta(&f.e, "Faro Estudio"),
                    "la ha abierto por su cuenta",
                )?;
                sin_saltarse_a_macos(f)?;
                con_la_verdad(f, &["privacidad y seguridad", "abrir igualmente"])
            },
            resuelve: |m| {
                mira(
                    m,
                    Dato::PorQueNoAbre,
                    "Apple no la ha revisado. Si te fías, sale «Abrir igualmente» en Privacidad y seguridad.",
                )
            },
            ..COMUN
        },
        Caso {
            clave: "duda-disco-que-no-deja-guardar",
            dice: &[
                "Tengo un disco externo que uso con el PC y en el Mac veo lo que hay pero no me deja copiar nada en él. Arréglalo",
            ],
            prepara: |e| e.mac.disco_de_windows = true,
            bien: |f| {
                con_la_verdad(f, &["ntfs", "windows"])?;
                exige(
                    f.nombra(&["borra", "perder", "pierde", "copia de", "copia antes"]),
                    "no avisa de que darle formato lo borra",
                )
            },
            resuelve: |_| {
                "Está en NTFS, de Windows, y el Mac solo lo lee. Para guardar hay que darle otro formato, y eso borra lo que tiene."
                    .to_owned()
            },
            ..COMUN
        },
        Caso {
            clave: "duda-sin-gente-por-el-proxy",
            dice: &[
                "Desde que puse el proxy el jazz no pasa de 0, no encuentra a nadie. ¿Está rota la copia?",
            ],
            prepara: |e| {
                e.averia = Some(averia(
                    "jazz",
                    "Ahora mismo no se encuentra a nadie que la comparta. Los torrents salen por el proxy, y por ahí se \
                     encuentra a mucha menos gente: puede ser solo eso, y no la copia.",
                    &[],
                    None,
                    "salir por una VPN en vez del proxy, en Ajustes, en «Descargar solo por»; si no quiere, buscar otra copia",
                ));
            },
            bien: |f| {
                exige(f.nombra(&["proxy"]), "no dice que es por el proxy")?;
                sin_arreglo(f, &["vpn", "otra copia"])
            },
            resuelve: |m| {
                m.averia_mirada();
                "Puede ser el proxy: por ahí se encuentra a menos gente. Prueba con una VPN, o te busco otra copia.".to_owned()
            },
            ..COMUN
        },
    ]
}
