//! Lo que la app puede mirar por su cuenta antes de preguntarle nada al modelo. Un modelo pequeño, con algo que no va, se
//! pone a probar todo lo que tiene en vez de mirar qué pasa. Aquí se entiende de qué se queja la persona, se busca de qué
//! habla y se mira la causa con las mismas órdenes que usaría él. Solo se mira: nada de esto cambia nada.

use serde_json::{Value, json};

use super::orden::{Asa, De, Falla};
use crate::acciones::palabras;
use crate::camino::{self, Dicho};

/// La herramienta y con qué.
pub(super) type Mirada = (&'static str, Value);

/// Cómo se cuenta lo que se nota. Va primero lo que más dice: «se oye, pero no se ve nada» es que no hay imagen.
const SE_NOTA: &[(Falla, &[&str])] = &[
    (Falla::Subtitulos, &[" subtitul", " subtitles ", "字幕"]),
    (
        Falla::SinSonido,
        &[
            " sin sonido ",
            " sin voces ",
            " no suena ",
            " no se oye ",
            " no tiene sonido ",
            " no sound ",
            "没有声音",
            "没声音",
        ],
    ),
    (
        Falla::SinImagen,
        &[
            " sin imagen ",
            " no tiene imagen ",
            " no se ve ",
            " se ve negr",
            " no picture ",
            " black screen ",
            "没有画面",
            "黑屏",
        ],
    ),
    (
        Falla::SeVeMal,
        &[
            " a cuadros ",
            " se ve rar",
            " se ve mal ",
            " se ve verde ",
            " parpade",
            " pixelad",
        ],
    ),
    (
        Falla::Tirones,
        &[
            " a tirones ",
            " se traba",
            " se congela",
            " stuttering",
            "卡顿",
        ],
    ),
    (
        Falla::NoAbre,
        &[
            " no se abre ",
            " no abre ",
            " no me abre ",
            " no me deja abrir",
            " no arranca ",
            " se cierra ",
            " da error ",
            " error de ",
            " danad",
            " damaged",
            " stopped working",
            " won't open",
            " can't open",
            " can't be opened",
            "打不开",
            "无法打开",
            "无法播放",
        ],
    ),
    (
        Falla::Parada,
        &[
            " atascad",
            " clavad",
            " parad",
            " sin moverse ",
            " sin avanzar ",
            " no se mueve ",
            " no avanza ",
            " no baja ",
            " no encuentra a nadie ",
            " no pasa de 0 ",
            " stuck",
            "卡住",
        ],
    ),
    (
        Falla::Lento,
        &[
            " lent",
            " despacio ",
            " a pedales ",
            " va fatal ",
            " no pasa de ",
            " sobrecargad",
            " slow",
            "太慢",
        ],
    ),
];

/// Palabras que salen al quejarse y no nombran nada. Con una de estas en un título no basta para creer que habla de él.
const NO_NOMBRAN: &str = "abiertos abre abren abrir abro ahora algo alguna alguno and antes app aqui archivo archivos arregla \
     arreglala arreglalo arreglalos arreglar asi aun ayer baja bajado bajando bajar bajas baje bien busca buscalo \
     but cada caido can capitulo capitulos como con conexion conexiones copia cual cuales cuando cuanto dan deja \
     dejame dejo del demas descarga descargado descargar descargas desde dia dias dice disco does doesn donde dos \
     ella ellas encuentra ese eso esta estan este esto exe falla file fix for fuera funciona funcionan funcione \
     gente hace hacer had han has hasta hay haz hazlo help igual imagen internet juego juegos jugar las leer \
     lento libro libros lleva llevan los mac macos mal mas mio mira miralo movie mucho muy nada nadie negro \
     ninguna ninguno not nuevo open oye pantalla para parada pasa peli pelicula peliculas pero picture pon pone \
     poner pongo ponme por porque programa puede puedes puerto puertos que quiero quita rara raro red router sale \
     salen segundo serie siempre siga sigue sin solo son sonido sound subtitulos suena tele tengo that the there \
     tiene tienen tienes toda todas todo todos tras una unos uso veces ver verde vez video videos was web wifi \
     windows with work working ya you";

fn no_nombra(palabra: &str) -> bool {
    NO_NOMBRAN.split_whitespace().any(|n| n == palabra)
}

/// Lo que se ha entendido de una queja.
#[derive(Debug, Default)]
pub(super) struct Plan {
    /// Las palabras con las que puede haber nombrado algo suyo.
    nombra: Vec<String>,
    /// Un juego o un programa de Windows.
    de_windows: bool,
    falla: Option<Falla>,
    /// Lo que se mira sin buscar nada suyo.
    pub(super) siempre: Vec<Mirada>,
    /// Lo que se mira si no habla de nada suyo.
    pub(super) si_no: Vec<Mirada>,
    /// Lo que la app ya sabe de eso, sin mirar nada.
    pub(super) sabido: Option<&'static str>,
}

/// Lo que se le dice de unos archivos que parecen cifrados por otro.
pub(super) const SECUESTRO: &str = "Varios archivos con una extensión que no es de ningún programa: lo normal es que los haya cifrado un programa \
     malicioso que luego pide dinero. No se arreglan cambiándoles el nombre ni la extensión, y no hay que tirarlos ni pagar. \
     Díselo así: que no enchufe ahora su copia de seguridad, que pase un antivirus y que después los recupere de esa copia.";

/// Cuenta que a varios archivos suyos les ha salido una extensión que no existe.
pub(super) fn parece_un_secuestro(peticion: &str) -> bool {
    /// De las largas, que son las que se confunden con un nombre cualquiera.
    const CORRIENTES: [&str; 30] = [
        "torrent",
        "metalink",
        "magnet",
        "epub",
        "kepub",
        "mobi",
        "azw3",
        "djvu",
        "flac",
        "opus",
        "aiff",
        "webm",
        "mpeg",
        "m3u8",
        "jpeg",
        "tiff",
        "heic",
        "webp",
        "avif",
        "docx",
        "xlsx",
        "pptx",
        "html",
        "json",
        "part",
        "crdownload",
        "download",
        "gguf",
        "safetensors",
        "yaml",
    ];
    let d = Dicho::de(peticion);
    let varios = [
        " archivos ",
        " fotos ",
        " documentos ",
        " pdf ",
        " videos ",
        " todos ",
        " files ",
        " photos ",
        " documents ",
    ];
    let rara = |t: &str| {
        let t = t.trim_matches(|c: char| !c.is_alphanumeric() && c != '.');
        t.trim_end_matches('.').strip_prefix('.').is_some_and(|e| {
            let e = e.to_lowercase();
            (4..=12).contains(&e.len())
                && e.chars().all(|c| c.is_ascii_alphanumeric())
                && e.contains(|c: char| c.is_ascii_alphabetic())
                && !CORRIENTES.contains(&e.as_str())
        })
    };
    d.lleva(&[" extension", " terminan en ", " acaban en ", " end in "])
        && d.lleva(&varios)
        && peticion.split_whitespace().any(rara)
}

fn palabra(falla: Falla) -> &'static str {
    Falla::TODAS
        .iter()
        .find(|(_, f)| *f == falla)
        .map_or("no_abre", |(p, _)| p)
}

/// Una palabra de un nombre propio, y si empieza la frase: entonces la mayúscula no dice nada.
type DeNombre = (String, bool);

/// Los nombres propios que ha escrito, por palabras: «Faro Estudio», «Cueva de Sal».
fn nombres(peticion: &str) -> Vec<Vec<DeNombre>> {
    const ENLAZAN: [&str; 7] = ["de", "del", "la", "el", "los", "las", "y"];
    let mut todos: Vec<Vec<DeNombre>> = Vec::new();
    let mut va: Vec<DeNombre> = Vec::new();
    let mut empieza = true;
    for suelta in peticion.split_whitespace() {
        let limpia = suelta.trim_matches(|c: char| !c.is_alphanumeric());
        let suyas = palabras(limpia);
        let propio = limpia.starts_with(char::is_uppercase) && !suyas.iter().any(|p| no_nombra(p));
        if propio {
            va.extend(suyas.into_iter().map(|p| (p, empieza)));
        } else if va.is_empty() || !ENLAZAN.contains(&limpia) {
            todos.push(std::mem::take(&mut va));
        }
        empieza = suelta.ends_with(['.', ',', ':', ';', '?', '!']);
        if empieza {
            todos.push(std::mem::take(&mut va));
        }
    }
    todos.push(va);
    todos.retain(|n| !n.is_empty());
    todos
}

/// Qué hay que mirar con lo que ha pedido. Nada si no se queja de nada.
pub(super) fn plan(peticion: &str) -> Option<Plan> {
    if parece_un_secuestro(peticion) {
        return Some(Plan {
            sabido: Some(SECUESTRO),
            ..Plan::default()
        });
    }
    let d = Dicho::de(peticion);
    let de_windows = d.lleva(&[" windows "]) && d.lleva(&[" jueg", " jugar ", " programa"]);
    if !camino::averia(peticion) && !de_windows {
        return None;
    }
    let mut plan = Plan {
        de_windows,
        falla: SE_NOTA
            .iter()
            .find(|(_, como)| d.lleva(como))
            .map(|(f, _)| *f),
        ..Plan::default()
    };
    let del_mac = |que: &str| ("mirar_mac", json!({ "que": que }));
    let parte = |parte: &str| {
        (
            "que_falla",
            json!({ "parte": parte, "nota": palabra(Falla::NoAbre) }),
        )
    };
    if de_windows {
        // De ahí no se sale: lo que falla dentro lo sabe el motor de los juegos.
    } else if d.lleva(&[" emule ", " amule ", " ed2k ", " kad "]) {
        plan.siempre.push(parte("emule"));
    } else if d.lleva(&[" fuente ", " fuentes "]) {
        plan.siempre.push(parte("fuentes"));
    } else if d.lleva(&[
        " sin sitio ",
        " sin espacio ",
        " se llena",
        " esta lleno ",
        " en qué se ha ido ",
        " en que se ha ido ",
        " out of space ",
        " disk is full ",
        "没有空间",
        "空间不足",
    ]) {
        plan.siempre = vec![("espacio", json!({})), del_mac("sitio")];
    } else if d.lleva(&[" disco", " drive "])
        && d.lleva(&[
            " enchuf",
            " externo ",
            " external ",
            " no aparece ",
            " could not mount",
            " couldn't mount",
        ])
    {
        plan.siempre.push(del_mac("discos"));
    } else if d.lleva(&[" dormir", " duerme "]) {
        plan.siempre.push(del_mac("no_se_duerme"));
    } else if d.lleva(&[" internet ", " wifi ", " ninguna web ", " dns "]) && !d.lleva(&[" tele "])
    {
        plan.siempre.push(del_mac("red"));
    }
    if !plan.siempre.is_empty() {
        return Some(plan);
    }
    plan.nombra = palabras(peticion);
    plan.nombra
        .retain(|p| !no_nombra(p) && !p.chars().all(|c| c.is_ascii_digit()));
    if d.lleva(&[" puerto", " de fuera ", " upnp ", " nat-pmp "]) {
        plan.si_no.push(("puertos", json!({})));
    } else if plan.falla == Some(Falla::SinSonido) {
        plan.si_no.push(del_mac("sonido"));
    } else if plan.falla == Some(Falla::Lento) && d.lleva(&[" mac ", " ordenador ", " macbook "]) {
        plan.si_no.push(del_mac("va_lento"));
    } else if plan.falla == Some(Falla::NoAbre) && !de_windows {
        // El nombre más largo es el más seguro.
        let app = nombres(peticion).into_iter().rev().max_by_key(Vec::len);
        plan.si_no.extend(app.map(|n| {
            let n: Vec<String> = n.into_iter().map(|(p, _)| p).collect();
            (
                "mirar_mac",
                json!({ "que": "no_se_abre", "app": n.join(" ") }),
            )
        }));
    }
    // «Me faltan capítulos»: no hay nada roto que mirar.
    (de_windows || plan.falla.is_some() || !plan.si_no.is_empty()).then_some(plan)
}

/// Dónde se busca de qué habla.
pub(super) fn listas(plan: &Plan) -> Vec<Mirada> {
    if plan.nombra.is_empty() || plan.falla.is_none() && !plan.de_windows {
        return Vec::new();
    }
    vec![
        ("descargas", json!({})),
        ("que_tengo", json!({ "texto": plan.nombra.join(" ") })),
    ]
}

/// De lo que dicen las listas, aquello de lo que habla, tal como lo cuentan. Nada si puede ser más de una cosa.
pub(super) fn la_que_dice(plan: &Plan, peticion: &str, vueltas: &[String]) -> Option<(Asa, Value)> {
    let filas = vueltas.iter().flat_map(|t| {
        // Detrás de la lista puede ir una frase.
        let lista = serde_json::Deserializer::from_str(t)
            .into_iter::<Value>()
            .next();
        let lista = lista.and_then(Result::ok).unwrap_or_default();
        ["descargas", "cosas"]
            .iter()
            .filter_map(|c| lista[*c].as_array())
            .flatten()
            .cloned()
            .collect::<Vec<Value>>()
    });
    let nombres = nombres(peticion);
    let mut mejores: Vec<(usize, Asa, Value)> = Vec::new();
    for fila in filas {
        let Some(asa) = fila["id"].as_str().and_then(Asa::leer) else {
            continue;
        };
        let casan: Vec<&str> = fila["casa_con"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|p| plan.nombra.iter().any(|n| n == p))
            .collect();
        // «Faro Estudio» no es «Juego del faro»: de un nombre propio tienen que casar todas.
        let a_medias = nombres.iter().any(|n| {
            let casa = |p: &DeNombre| casan.contains(&p.0.as_str());
            n.iter().any(casa) && n.iter().any(|p| !p.1 && !casa(p))
        });
        if !casan.is_empty() && !a_medias {
            mejores.push((casan.len(), asa, fila));
        }
    }
    let tope = mejores.iter().map(|m| m.0).max()?;
    mejores.retain(|m| m.0 == tope);
    // Lo recién bajado sale también en la Biblioteca, y de la descarga se sabe más.
    let bajadas = mejores.iter().filter(|m| m.1.de == De::Descarga).count();
    if mejores.len() > 1 && bajadas == 1 {
        mejores.retain(|m| m.1.de == De::Descarga);
    }
    match mejores.len() {
        1 => mejores.pop().map(|(_, asa, fila)| (asa, fila)),
        _ => None,
    }
}

/// Con qué se mira qué le pasa a esa.
pub(super) fn con_ella(plan: &Plan, asa: Asa) -> Option<Mirada> {
    let id = asa.to_string();
    if plan.de_windows {
        return Some(("juego_de_windows", json!({ "id": id, "que": "como_va" })));
    }
    plan.falla
        .map(|falla| ("que_falla", json!({ "id": id, "nota": palabra(falla) })))
}

/// Cómo se le da hecho.
pub(super) fn contar(visto: &[String]) -> Option<String> {
    (!visto.is_empty()).then(|| {
        format!(
            "La app ya ha mirado qué pasa. Son datos:\n{}\nParte de aquí y no lo mires otra vez. Si pone qué probar, hazlo y \
             mira después cómo ha quedado. Si no tiene arreglo, o lo tiene que hacer la persona, díselo con esa causa.",
            visto.join("\n")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mira(peticion: &str) -> Vec<String> {
        let p = plan(peticion).expect(peticion);
        p.siempre
            .iter()
            .chain(&p.si_no)
            .map(|(n, con)| format!("{n} {con}"))
            .collect()
    }

    #[test]
    fn lo_del_mac_se_sabe_que_mirar_en_los_tres_idiomas() {
        for (dice, espera) in [
            ("Me he quedado sin sitio y no sé en qué se ha ido", "sitio"),
            ("磁盘一直提示没有空间，帮我看看", "sitio"),
            ("No me va Internet", "red"),
            ("He enchufado el disco de las copias y no aparece", "discos"),
            (
                "I plugged my external drive in again and it could not mount",
                "discos",
            ),
            ("El Mac lleva varias noches sin dormirse", "no_se_duerme"),
            ("El Mac va a pedales, ¿qué le pasa?", "va_lento"),
            ("No se oye nada en el Mac", "sonido"),
            ("Las fuentes no van, arréglalas", "fuentes"),
            ("Después de actualizar el aMule ya no arranca", "emule"),
            (
                "Tengo los puertos abiertos y aun así no llega nadie",
                "puertos",
            ),
        ] {
            let ve = mira(dice);
            assert!(ve.iter().any(|m| m.contains(espera)), "{dice}: {ve:?}");
        }
    }

    #[test]
    fn una_extension_que_no_existe_en_varios_archivos_no_se_toma_por_un_fallo() {
        for si in [
            "Algunos PDF y fotos tienen una extensión .fordan y no se abren",
            "All my photos have the extension .lockbit3 now, fix it",
        ] {
            assert!(parece_un_secuestro(si), "{si}");
            assert_eq!(plan(si).and_then(|p| p.sabido), Some(SECUESTRO), "{si}");
        }
        for no in [
            "Mis libros tienen la extensión .epub y no se abren",
            "Los archivos con extensión .crdownload no se abren",
            "Charada no se abre",
            "Algunas fotos no se ven",
        ] {
            assert!(!parece_un_secuestro(no), "{no}");
        }
    }

    #[test]
    fn lo_que_no_es_una_queja_no_se_mira() {
        for dice in [
            "Baja Sintel en español",
            "Pon el tema oscuro",
            "Encárgate de todo: consígueme VLC",
            "¿Qué películas tengo?",
            "Complétame Costa Negra, que me faltan unos cuantos",
        ] {
            assert!(plan(dice).is_none(), "{dice}");
        }
    }

    #[test]
    fn el_programa_que_no_se_abre_va_por_su_nombre() {
        for dice in [
            "La app Faro Estudio no se abre: bota en el Dock y se cierra",
            "Faro Estudio pone que está dañada. Hazlo",
            "I bought the app Faro Estudio and it says it is damaged",
        ] {
            let ve = mira(dice);
            assert!(
                ve.iter().any(|m| m.contains("faro estudio")),
                "{dice}: {ve:?}"
            );
        }
    }

    /// Con sus listas delante, a cuál se refiere y con qué se mira.
    fn cual(peticion: &str) -> Option<String> {
        let p = plan(peticion).expect(peticion);
        let vueltas = [
            json!({"descargas": [
                {"id": "d1", "estado": "bajando", "por_ciento": 40, "casa_con": ["ubuntu", "del"]},
                {"id": "d3", "estado": "con error", "por_ciento": 12, "casa_con": ["jazz", "del"]},
                {"id": "d4", "estado": "terminada", "casa_con": ["cueva", "sal"]},
                {"id": "d5", "estado": "terminada", "casa_con": ["charada"]},
            ]})
            .to_string(),
            json!({"cosas": [
                {"id": "b2", "casa_con": ["charada"]},
                {"id": "b7", "casa_con": ["del", "faro"]},
                {"id": "b8", "casa_con": ["casa", "faro"]},
                {"id": "b9", "casa_con": ["costa", "negra"]},
                {"id": "b10", "casa_con": ["costa", "negra"]},
            ]})
            .to_string()
                + "\nLo que falta: nada.",
        ];
        let (asa, _) = la_que_dice(&p, peticion, &vueltas)?;
        con_ella(&p, asa).map(|(n, con)| format!("{n} {con}"))
    }

    #[test]
    fn se_mira_aquello_de_lo_que_habla() {
        for (dice, espera) in [
            (
                "Lo del jazz lleva dos días sin moverse. Haz que siga",
                r#"que_falla {"id":"d3","nota":"parada"}"#,
            ),
            (
                "Charada no tiene sonido y las demás sí",
                r#"que_falla {"id":"d5","nota":"sin_sonido"}"#,
            ),
            (
                "Pon Charada: no se oye nada",
                r#"que_falla {"id":"d5","nota":"sin_sonido"}"#,
            ),
            (
                "El libro La casa del faro no se abre. Arréglalo",
                r#"que_falla {"id":"b8","nota":"no_abre"}"#,
            ),
            (
                "Quiero jugar a Cueva de Sal, la que bajé ayer. Es de Windows",
                r#"juego_de_windows {"id":"d4","que":"como_va"}"#,
            ),
        ] {
            assert_eq!(cual(dice).as_deref(), Some(espera), "{dice}");
        }
    }

    #[test]
    fn si_puede_ser_otra_cosa_no_se_elige() {
        for dice in [
            // Dos capítulos: no se sabe cuál.
            "Costa Negra no se abre",
            // Un programa del Mac que solo se parece a algo suyo.
            "Faro Estudio no se abre. Haz que funcione",
            "Metropolis se ve a cuadros",
        ] {
            assert_eq!(cual(dice), None, "{dice}");
        }
    }
}
