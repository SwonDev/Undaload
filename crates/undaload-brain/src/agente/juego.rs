//! Un juego de Windows, de «quiero jugar» a que la persona diga cómo va. La receta la lleva la app: sabe de qué juego se
//! habla, lo abre, pregunta cómo ha quedado, prueba el cambio siguiente y vuelve a preguntar. El modelo dice qué se
//! quiere y, al final, lo cuenta. Con la receta en sus manos se equivocaba de juego, daba vueltas con otras herramientas
//! o dejaba el arreglo a la mitad.

use serde_json::{Map, Value, json};

use super::bucle::{Hecho, Pregunta};
use super::cerebro::Llamada;
use super::orden::{Asa, DeJuego, Orden, SIGUE_IGUAL, VA_MEJOR, YA_VA};
use crate::assistant::strip_accents;

/// Recién abierto, y va.
const VA_BIEN: &str = "Va bien";
/// Recién abierto, y no.
const NO_VA_BIEN: &str = "No va bien";
/// Lo que más les pasa, para elegirlo pulsando. Lo demás se escribe.
const LO_DE_SIEMPRE: [&str; 4] = ["negro", "cuadros", "lento", "se_cierra"];

/// Se pide arreglar uno que nunca se ha abierto.
pub const SIN_ESTRENAR: &str =
    "Aún no se ha abierto nunca: usa jugar. La app lo abre, pregunta qué le pasa y lo arregla.";

/// Se pide arreglar uno sin que la persona haya dicho que falle.
pub const SIN_QUEJA: &str = "La persona no ha dicho que le pase nada, y un juego que va bien no se toca. Si quiere jugar, jugar; si no, \
     pregúntale qué le pasa.";

/// Lo que dice la persona de un juego que se acaba de abrir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quedo {
    /// Va bien. Solo lo puede decir ella.
    Bien,
    /// Mejor que antes del último cambio.
    Mejor,
    /// Como antes.
    Igual,
    /// Algo le pasa, y no ha dicho qué.
    Mal,
    /// Le pasa eso: uno de [`super::orden::SINTOMAS`].
    LePasa(&'static str),
}

/// Lo que toca preguntar de un juego que se acaba de abrir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Falta {
    /// Si va bien.
    SiVa,
    /// Cómo ha quedado con ese cambio, dicho para acabar una frase.
    ComoHaQuedado(String),
    /// Qué le pasa.
    QueLePasa,
}

/// Cómo está un juego, para contárselo al modelo.
#[derive(Clone, Debug, Default)]
pub struct Como {
    /// Su estado, con la clave de la app.
    pub estado: &'static str,
    /// Lo que dice la app de ese estado, sin nombres.
    pub dice: Option<String>,
    /// Lo que se ha medido de su ventana.
    pub medido: Option<Value>,
    /// Le queda algo por decir a la persona.
    pub falta: Option<Falta>,
    /// La app ya le está preguntando otra cosa en su cuadro.
    pub en_pantalla: bool,
}

/// Cómo se le dice a la persona lo que puede estar pasando.
#[must_use]
pub fn dicho_de_sintoma(clave: &str) -> &'static str {
    match clave {
        "negro" => t!("Se ve negro"),
        "cuadros" => t!("Sale a cuadros o con manchas"),
        "parpadea" => t!("Parpadea"),
        "oscuro" => t!("Oscuro o con otros colores"),
        "sin_texto" => t!("Falta el texto"),
        "lento" => t!("Va lento o a tirones"),
        "sin_sonido" => t!("No se oye"),
        "mando" => t!("No hace caso al mando"),
        "se_cierra" => t!("Se cierra solo"),
        "no_arranca" => t!("No arranca"),
        _ => t!("Le pasa otra cosa"),
    }
}

/// Cómo se dice cada cosa cuando falla. Van enteras y no sueltas: «el mando» o «crash» también están en lo que se quiere
/// jugar y en cómo se llama.
const SENAS: [(&str, &[&str]); 9] = [
    (
        "no_arranca",
        &[
            " no arranca ",
            " no me arranca ",
            " no se abre ",
            " no se me abre ",
            " no abre ",
            " no inicia ",
            " won't start ",
            " doesn't start ",
            " won't open ",
            " doesn't open ",
            " won't launch ",
            " doesn't launch ",
            "打不开",
            "启动不了",
            "无法启动",
        ],
    ),
    (
        "negro",
        &[
            " ve negro ",
            " ve en negro ",
            " ve todo negro ",
            " todo negro ",
            " pantalla negra ",
            " pantalla en negro ",
            " black screen ",
            " screen is black ",
            " all black ",
            " just black ",
            "黑屏",
            "全黑",
        ],
    ),
    (
        "sin_sonido",
        &[
            " no se oye ",
            " no suena ",
            " no hay sonido ",
            " no tiene sonido ",
            " there's no sound ",
            " there is no sound ",
            " has no sound ",
            " no sound at all ",
            "没有声音",
            "没声音",
        ],
    ),
    (
        "sin_texto",
        &[
            " falta el texto ",
            " faltan las letras ",
            " no sale el texto ",
            " no salen las letras ",
            " no hay texto ",
            " text is missing ",
            " missing text ",
            " there's no text ",
            "没有文字",
            "不显示文字",
        ],
    ),
    (
        "se_cierra",
        &[
            " se cierra ",
            " se me cierra ",
            " se sale solo ",
            " se cuelga ",
            " se me cuelga ",
            " crashes ",
            " crashed ",
            " crashing ",
            " closes itself ",
            " closes by itself ",
            " keeps closing ",
            "闪退",
            "崩溃",
        ],
    ),
    (
        "parpadea",
        &[
            " parpadea ",
            " parpadeando ",
            " flickers ",
            " flickering ",
            "闪烁",
        ],
    ),
    (
        "cuadros",
        &[
            " a cuadros ",
            " con manchas ",
            " salen manchas ",
            " glitchy ",
            " visual glitches ",
            " artifacts ",
            "花屏",
        ],
    ),
    (
        "oscuro",
        &[
            " ve oscuro ",
            " ve muy oscuro ",
            " demasiado oscuro ",
            " ve con otros colores ",
            " colores raros ",
            " too dark ",
            " wrong colors ",
            " wrong colours ",
            "太暗",
            "颜色不对",
        ],
    ),
    (
        "lento",
        &[
            " va lento ",
            " va muy lento ",
            " va lentisimo ",
            " a tirones ",
            " da tirones ",
            " se traba ",
            " is slow ",
            " too slow ",
            " very slow ",
            " runs slow ",
            " laggy ",
            " lagging ",
            " stutters ",
            " stuttering ",
            " choppy ",
            "卡顿",
            "很卡",
            "太慢",
            "很慢",
        ],
    ),
];
/// El mando se nombra a menudo sin que le pase nada: hace falta también la queja, en la misma frase.
const DEL_MANDO: [&str; 4] = [" mando ", " controller ", " gamepad ", "手柄"];
const NO_HACE_CASO: [&str; 26] = [
    " no va ",
    " no me va ",
    " no funciona ",
    " no me funciona ",
    " no responde ",
    " no hace caso ",
    " no hace nada ",
    " no lo coge ",
    " no coge el mando ",
    " no detecta ",
    " no lo detecta ",
    " no reconoce ",
    " ni caso ",
    " doesn't work ",
    " does nothing ",
    " doesn't respond ",
    " isn't working ",
    " is not working ",
    " not detected ",
    " isn't detected ",
    " doesn't detect ",
    "没反应",
    "没有反应",
    "用不了",
    "不能用",
    "不起作用",
];
/// Con uno de estos en la frase, lo que se dice es que eso no pasa. O no está claro, y entonces se pregunta.
const NIEGA: [&str; 16] = [
    " no ",
    " ya no ",
    " ni ",
    " nunca ",
    " tampoco ",
    " sin que ",
    " not ",
    " no longer ",
    " never ",
    " doesn't ",
    " isn't ",
    " without ",
    " anymore ",
    "不",
    "没",
    "别",
];
/// Lo que se dice de lo que va bien.
const VA: [&str; 24] = [
    " va bien ",
    " va perfecto ",
    " va genial ",
    " va de maravilla ",
    " va fenomenal ",
    " va muy bien ",
    " todo bien ",
    " todo perfecto ",
    " funciona bien ",
    " funciona perfecto ",
    " perfecto ",
    " genial ",
    " works fine ",
    " works great ",
    " works perfectly ",
    " works well ",
    " it works ",
    " all good ",
    " perfect ",
    " great ",
    "很好",
    "完美",
    "正常",
    "很顺",
];

/// Lo que le pasa, por lo que ha escrito ella, y solo si dice que le pasa. Nombrar algo, preguntarlo o decir que ya no
/// pasa no lo es, y si además dice que va bien tampoco: ante la duda no se toca el juego, se le pregunta.
#[must_use]
pub fn le_pasa(texto: &str) -> Option<&'static str> {
    let frases = frases(texto);
    if frases.va_bien() && !frases.con_un_pero {
        return None;
    }
    let lleva = |f: &str, cuales: &[&str]| cuales.iter().any(|c| f.contains(c));
    let dichas = || frases.dichas.iter().map(String::as_str);
    // Por orden: «se ve negro y va lento» es, antes que nada, que no se ve.
    let sena = SENAS.iter().find(|(clave, senas)| {
        let ya_niega = ["no_arranca", "sin_sonido", "sin_texto"].contains(clave)
            || *clave == "oscuro" && dichas().any(|f| f.contains("颜色不对"));
        dichas().any(|f| lleva(f, senas) && (ya_niega || !lleva(f, &NIEGA)))
    });
    let del_mando = || dichas().any(|f| lleva(f, &DEL_MANDO) && lleva(f, &NO_HACE_CASO));
    sena.map(|(clave, _)| *clave)
        .or_else(|| del_mando().then_some("mando"))
}

/// ¿Dice que algo falla, aunque no se entienda qué? Sin eso no se le cambia nada a un juego.
#[must_use]
pub fn se_queja(texto: &str) -> bool {
    const QUEJAS: [&str; 36] = [
        " no va ",
        " no me va ",
        " no funciona ",
        " no se ve ",
        " no se oye ",
        " no puedo ",
        " no me deja ",
        " va mal ",
        " ve mal ",
        " ve raro ",
        " oye mal ",
        " va fatal ",
        " falla ",
        " fallo ",
        " roto ",
        " problema ",
        " arregla ",
        " arreglalo ",
        " arreglamelo ",
        " arreglar ",
        " repara ",
        " reparalo ",
        " doesn't work ",
        " won't run ",
        " can't play ",
        " can't see ",
        " can't hear ",
        " not working ",
        " broken ",
        " wrong ",
        " fix ",
        " problem ",
        "修",
        "坏",
        "问题",
        "不对",
    ];
    if le_pasa(texto).is_some() {
        return true;
    }
    let frases = frases(texto);
    // «Ya no se ve negro» lleva un «no se ve», y es lo contrario.
    let ya_paso = |f: &str| {
        f.contains(" ya no ") && SENAS.iter().any(|(_, s)| s.iter().any(|s| f.contains(s)))
    };
    let dice =
        |f: &String| QUEJAS.iter().any(|q| f.contains(q)) && !f.contains("没问题") && !ya_paso(f);
    (!frases.va_bien() || frases.con_un_pero) && frases.dichas.iter().any(dice)
}

/// Lo escrito, frase a frase.
struct Frases {
    /// Las que dicen algo. Ni las que preguntan ni las que suponen.
    dichas: Vec<String>,
    /// Lo que va detrás desmiente lo de delante.
    con_un_pero: bool,
}

impl Frases {
    fn va_bien(&self) -> bool {
        let sin_negar = |f: &&String| !NIEGA.iter().any(|n| f.contains(n)) || f.contains("没问题");
        let bien = |f: &String| f.contains("没问题") || VA.iter().any(|v| f.contains(v));
        self.dichas.iter().filter(sin_negar).any(bien)
    }
}

fn frases(texto: &str) -> Frases {
    const PEROS: [&str; 13] = [
        " pero ",
        " aunque ",
        " salvo ",
        " excepto ",
        " menos ",
        " but ",
        " except ",
        " however ",
        " although ",
        "但",
        "可是",
        "不过",
        "除了",
    ];
    const JUNTAN: [&str; 8] = [
        " y ",
        " porque ",
        " por que ",
        " and ",
        " because ",
        " why ",
        "而且",
        "并且",
    ];
    const SUPONEN: [&str; 4] = [" si ", " if ", " in case ", "如果"];
    const POR_QUE: [&str; 5] = [" por que ", " why ", " que le pasa ", "为什么", "怎么"];
    let corta = |c: char| ".,;:!?\n。，；：！？、".contains(c);
    let (mut dichas, mut con_un_pero) = (Vec::new(), false);
    for frase in texto.split_inclusive(corta) {
        let mut llana = llano(frase);
        let pregunta = frase.ends_with(['?', '？']);
        if pregunta && !POR_QUE.iter().any(|p| llana.contains(p)) {
            continue;
        }
        con_un_pero |= PEROS.iter().any(|p| llana.contains(p));
        for parte in PEROS.iter().chain(&JUNTAN) {
            llana = llana.replace(parte, " | ");
        }
        let partes = llana.split('|').map(|p| format!(" {} ", p.trim()));
        dichas.extend(partes.filter(|p| {
            // «Si se cierra, dímelo» no dice que se cierre.
            !p.trim().is_empty() && !SUPONEN.iter().any(|s| p.starts_with(s))
        }));
    }
    Frases {
        dichas,
        con_un_pero,
    }
}

/// En minúsculas, sin tildes y con un espacio a cada lado de cada palabra.
fn llano(texto: &str) -> String {
    let bajo = strip_accents(&texto.to_lowercase().replace('’', "'"));
    let palabras: Vec<&str> = bajo
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|p| !p.is_empty())
        .collect();
    format!(" {} ", palabras.join(" "))
}

/// ¿Dice que va bien, y no dice nada en contra? Tiene que empezar por ahí: «creo que va bien la música» no lo es.
fn dice_que_va(texto: &str) -> bool {
    let frases = frases(texto);
    let pegas = frases.con_un_pero || se_queja(texto) || texto.contains(['?', '？']);
    let empieza = frases.dichas.first().is_some_and(|f| {
        let suelto = f.trim_start_matches(" si ").trim();
        VA.iter().any(|v| {
            let v = v.trim();
            suelto.strip_prefix(v).is_some_and(|resto| {
                // Detrás, a lo más, de quién se habla: «it works great», «va genial ahora».
                resto.is_empty()
                    || ["ahora", "ya", "todo", "now", "great", "了", "的"].contains(&resto.trim())
            })
        })
    });
    let sigue = frases.dichas.iter().skip(1);
    empieza && !pegas && !sigue.clone().any(|f| NIEGA.iter().any(|n| f.contains(n)))
}

/// Lo que contesta la persona, si es a cómo va el juego. Que va bien solo vale si lo dice sin peros, o con un sí a esa
/// pregunta: es lo que lo da por bueno. Que va mal, solo si se queja: con cualquier otra cosa no se toca.
#[must_use]
pub fn contesta(texto: &str, opciones: &[String]) -> Option<Quedo> {
    const IGUAL: [&str; 9] = [
        " igual ",
        " sigue igual ",
        " esta igual ",
        " va igual ",
        " the same ",
        " still the same ",
        " same ",
        " 还是一样 ",
        " 没变 ",
    ];
    if !es_su_pregunta(opciones) {
        return None;
    }
    let pulsadas = [
        ([YA_VA, t!("Ya va bien")], Quedo::Bien),
        ([VA_BIEN, t!("Va bien")], Quedo::Bien),
        ([VA_MEJOR, t!("Mejor, pero no del todo")], Quedo::Mejor),
        ([SIGUE_IGUAL, t!("Sigue igual")], Quedo::Igual),
        ([NO_VA_BIEN, t!("No va bien")], Quedo::Mal),
    ];
    if let Some((_, quedo)) = pulsadas.iter().find(|(como, _)| como.contains(&texto)) {
        return Some(*quedo);
    }
    if crate::acciones::es_si(texto) {
        return pregunta_si_va(opciones).then_some(Quedo::Bien);
    }
    let elegida = LO_DE_SIEMPRE
        .into_iter()
        .find(|c| texto == dicho_de_sintoma(c));
    if let Some(clave) = elegida.or_else(|| le_pasa(texto)) {
        return Some(Quedo::LePasa(clave));
    }
    if pregunta_si_va(opciones) && dice_que_va(texto) {
        return Some(Quedo::Bien);
    }
    match llano(texto).as_str() {
        " no " | " no va " | " no funciona " | " 不行 " => Some(Quedo::Mal),
        dicho if IGUAL.contains(&dicho) => Some(Quedo::Igual),
        _ => None,
    }
}

/// Lo contestado, con las palabras que conoce el modelo: a la persona se le ofrecen en su idioma.
pub(super) fn para_el_modelo<'a>(texto: &'a str, opciones: &[String]) -> &'a str {
    match contesta(texto, opciones) {
        Some(Quedo::Bien) => YA_VA,
        Some(Quedo::Mejor) => VA_MEJOR,
        Some(Quedo::Igual) => SIGUE_IGUAL,
        Some(Quedo::Mal) => NO_VA_BIEN,
        Some(Quedo::LePasa(_)) | None => texto,
    }
}

/// ¿Dice que algo no va, o que no va del todo?
pub(super) fn dice_que_va_mal(texto: &str) -> bool {
    let como_si_se_preguntara = [YA_VA.to_owned()];
    contesta(texto, &como_si_se_preguntara).is_some_and(|q| q != Quedo::Bien)
}

/// Con esas respuestas se le preguntaba si va bien.
fn pregunta_si_va(opciones: &[String]) -> bool {
    let bien = [YA_VA, VA_BIEN, t!("Ya va bien"), t!("Va bien")];
    opciones.iter().any(|o| bien.contains(&o.as_str()))
}

/// Con esas respuestas se le preguntaba por un juego, y no por otra cosa.
#[must_use]
pub fn es_su_pregunta(opciones: &[String]) -> bool {
    let primera = dicho_de_sintoma(LO_DE_SIEMPRE[0]);
    pregunta_si_va(opciones) || opciones.iter().any(|o| o == primera)
}

impl Falta {
    /// La pregunta, con sus respuestas.
    #[must_use]
    pub fn pregunta(&self) -> Pregunta {
        let (texto, opciones) = match self {
            Self::SiVa => (
                t!("El juego está abierto. ¿Se ve, se oye y responde?").to_owned(),
                vec![t!("Va bien"), t!("No va bien")],
            ),
            Self::ComoHaQuedado(cambio) => (
                tf!("El juego se ha abierto {cambio}. ¿Cómo ha quedado?"),
                vec![
                    t!("Ya va bien"),
                    t!("Mejor, pero no del todo"),
                    t!("Sigue igual"),
                ],
            ),
            Self::QueLePasa => (
                t!("¿Qué le pasa al juego? Si no es ninguna de estas, escríbelo.").to_owned(),
                LO_DE_SIEMPRE.map(dicho_de_sintoma).to_vec(),
            ),
        };
        Pregunta {
            texto,
            opciones: opciones.into_iter().map(str::to_owned).collect(),
        }
    }
}

impl Como {
    /// Ahí se acaba: no hay nada más que probar.
    fn sin_remedio(&self) -> bool {
        ["imposible", "sin_arreglo"].contains(&self.estado)
    }

    /// Lo que se le cuenta al modelo y, si a la persona le queda algo por decir, la pregunta que le hace la app.
    ///
    /// # Errors
    /// Lo mismo, cuando no ha salido: así consta que no se ha hecho.
    pub fn contar(self) -> Result<Hecho, String> {
        let pregunta = self
            .falta
            .as_ref()
            .filter(|_| !self.en_pantalla)
            .map(Falta::pregunta);
        let despues = match self.estado {
            _ if self.en_pantalla => {
                "La persona tiene una pregunta en pantalla y la contesta ella. No la contestes tú."
            }
            _ if pregunta.is_some() => {
                "La app le pregunta cómo va y, con lo que diga, prueba lo siguiente ella sola. No digas que funciona."
            }
            "arranca" | "por_probar" | "por_decir" => {
                "Con jugar se abre, y la app le pregunta a la persona cómo va."
            }
            "sin_motor" => "Con jugar, la app le ofrece poner lo que falta y lo abre.",
            "funciona" => "Lo ha dicho la persona. Cuéntalo en una frase y acaba.",
            "no_funciona" => {
                "Si dice qué le pasa, reparar. Si no ha arrancado, reparar con no_arranca prueba otra cosa."
            }
            "imposible" => {
                "No tiene arreglo y no hay nada que probar: díselo con ese motivo. Si acaso, busca si lo hay para Mac."
            }
            "sin_arreglo" => {
                "La app ha probado todos los cambios que hay para eso. Dilo así, sin probar nada más ni darlo por arreglado."
            }
            "instalando" | "arreglando" => {
                "Sigue en ello, y la persona ve por dónde va. No digas que ha acabado."
            }
            _ => "No consta que sea de Windows. Si es para Mac, hacer con abrir.",
        };
        let mal = self.sin_remedio() || ["no_funciona", "no_se_sabe"].contains(&self.estado);
        let mut dice = Map::new();
        dice.insert("estado".into(), self.estado.into());
        if let Some(d) = self.dice {
            dice.insert("dice".into(), d.into());
        }
        if let Some(m) = self.medido {
            dice.insert("medido".into(), m);
        }
        dice.insert("despues".into(), despues.into());
        let texto = Value::Object(dice).to_string();
        if mal && pregunta.is_none() {
            return Err(texto);
        }
        Ok(Hecho {
            pregunta,
            ..Hecho::dice(texto)
        })
    }
}

/// De qué juegos de Windows habla la persona, para que el modelo no tenga que buscarlos: su id y cómo está cada uno.
#[must_use]
pub fn los_que_nombra(juegos: &[(Asa, &str)]) -> Option<String> {
    let lista: Vec<Value> = juegos
        .iter()
        .map(|(asa, estado)| json!({"id": asa.to_string(), "estado": estado}))
        .collect();
    let cual = match juegos {
        [] => return None,
        [(asa, _)] => format!("Lo que nombra es {asa}, y es de Windows"),
        _ => "Lo que nombra puede ser uno de estos, de Windows".to_owned(),
    };
    Some(format!(
        "{cual}: {}. Con eso solo vale juego_de_windows, y hay que usarla antes de decir nada de él. Para abrirlo, jugar; \
         si dice que le pasa algo, reparar con le_pasa. Lo demás lo lleva la app: ella pregunta cómo va y prueba los \
         cambios.",
        Value::from(lista)
    ))
}

/// Lo que mira la app, sin pasar por el modelo, cuando la persona ha dicho cómo va: si ya está, o qué toca ahora.
#[must_use]
pub(super) fn mirar_otra_vez(la_ultima: &Llamada) -> Option<Llamada> {
    let orden = Orden::leer(&la_ultima.nombre, &la_ultima.argumentos).ok()?;
    let Orden::Juego {
        con: Some(cual),
        que: DeJuego::Jugar | DeJuego::Reparar(_) | DeJuego::ComoVa,
    } = orden
    else {
        return None;
    };
    Some(Llamada {
        id: String::new(),
        nombre: la_ultima.nombre.clone(),
        argumentos: json!({"que": "como_va", "id": cual.to_string()}).to_string(),
    })
}

/// Lo que dijo la app de uno que no tiene remedio. Nada si es otra cosa o si aún hay algo que probar.
pub(super) fn sin_remedio(llamada: &Llamada, vuelta: &str) -> Option<String> {
    if llamada.nombre != "juego_de_windows" {
        return None;
    }
    let v: Value = serde_json::from_str(vuelta).ok()?;
    ["imposible", "sin_arreglo"]
        .contains(&v["estado"].as_str()?)
        .then(|| v["dice"].as_str().map(str::to_owned))?
}

/// La app ha ido probando los cambios y se han acabado: consta, aunque él solo mirara cómo iba.
pub(super) fn lo_ha_probado_la_app(llamada: &Llamada, vuelta: &str) -> bool {
    let estado = |v: &str| serde_json::from_str::<Value>(v).map(|v| v["estado"] == "sin_arreglo");
    llamada.nombre == "juego_de_windows" && estado(vuelta).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agente::orden::{De, SINTOMAS};

    fn opciones(f: &Falta) -> Vec<String> {
        f.pregunta().opciones
    }

    /// Lo que ofrece la app se entiende al contestar, y cabe en lo que admite una pregunta.
    #[test]
    fn cada_respuesta_que_se_ofrece_se_entiende() {
        let quedado = Falta::ComoHaQuedado("en una ventana".into());
        let casos = [
            (Falta::SiVa, vec![Quedo::Bien, Quedo::Mal]),
            (quedado, vec![Quedo::Bien, Quedo::Mejor, Quedo::Igual]),
            (Falta::QueLePasa, LO_DE_SIEMPRE.map(Quedo::LePasa).to_vec()),
        ];
        for (falta, esperan) in casos {
            let p = falta.pregunta();
            let argumentos = json!({"pregunta": p.texto, "opciones": p.opciones});
            let leida = Orden::leer("preguntar", &argumentos.to_string());
            assert_eq!(
                leida,
                Ok(Orden::Preguntar {
                    texto: p.texto.clone(),
                    opciones: p.opciones.clone()
                }),
                "se recorta algo"
            );
            let dichas: Vec<_> = p
                .opciones
                .iter()
                .filter_map(|o| contesta(o, &p.opciones))
                .collect();
            assert_eq!(dichas, esperan);
        }
    }

    #[test]
    fn que_va_bien_no_se_saca_de_otra_cosa() {
        let si_va = opciones(&Falta::SiVa);
        let que_pasa = opciones(&Falta::QueLePasa);
        assert_eq!(contesta("sí", &si_va), Some(Quedo::Bien));
        assert_eq!(contesta("sí", &que_pasa), None);
        assert_eq!(contesta("sí", &["Sí".to_owned(), "No".to_owned()]), None);
        for no in ["creo que va bien la música", "¿va bien?", "bueno", ""] {
            assert_eq!(contesta(no, &si_va), None, "{no}");
        }
    }

    #[test]
    fn lo_que_le_pasa_se_entiende_escrito_en_los_tres_idiomas() {
        for (dice, espera) in [
            ("abro el juego y se ve todo negro", "negro"),
            ("se ve negro pero el mando va bien", "negro"),
            ("no arranca", "no_arranca"),
            ("Niebla de Acero parpadea sin parar", "parpadea"),
            ("me va a tirones", "lento"),
            ("se ve, pero no se oye nada", "sin_sonido"),
            ("ya no se oye", "sin_sonido"),
            ("va bien pero el mando no funciona", "mando"),
            ("se ve demasiado oscuro", "oscuro"),
            ("¿por qué se ve negro?", "negro"),
            ("no puedo jugar porque se ve negro", "negro"),
            ("it keeps crashing", "se_cierra"),
            ("the screen is black", "negro"),
            ("it won’t start", "no_arranca"),
            ("it runs, but the controller doesn't work", "mando"),
            ("一直闪烁", "parpadea"),
            ("画面太暗", "oscuro"),
            ("颜色不对", "oscuro"),
            ("手柄没反应", "mando"),
            ("没有声音", "sin_sonido"),
        ] {
            assert_eq!(le_pasa(dice), Some(espera), "{dice}");
            assert!(SINTOMAS.contains(&espera) && se_queja(dice), "{dice}");
        }
    }

    /// Nombrar algo no es decir que falla: con esto se reabría, con un cambio, un juego que iba bien.
    #[test]
    fn sin_una_queja_no_hay_nada_que_arreglar_en_los_tres_idiomas() {
        for dice in [
            "quiero jugar a Faro lejano con el mando",
            "va perfecto, el mando también",
            "es un juego oscuro, va genial",
            "ábreme Crash Bandicoot",
            "abre Black Mesa y te mando otro",
            "ya no se ve negro",
            "ya no parpadea ni se cierra",
            "ponlo sin sonido",
            "¿se cierra solo?",
            "si se cierra, dímelo",
            "I want to play Faro lejano with my controller",
            "it works great, the gamepad too",
            "it's a dark game, all good",
            "play Crash Bandicoot",
            "it doesn't flicker anymore",
            "the screen is not black now",
            "if it crashes, tell me",
            "我想用手柄玩这个游戏",
            "很好，手柄也正常",
            "这是一个黑暗的游戏，很完美",
            "不闪烁了",
            "已经不卡顿了",
        ] {
            assert_eq!(le_pasa(dice), None, "{dice}");
            assert!(!se_queja(dice), "{dice}");
        }
        for dice in ["se ve raro", "arréglalo", "it looks wrong", "修一下"] {
            assert!(se_queja(dice) && le_pasa(dice).is_none(), "{dice}");
        }
    }

    #[test]
    fn decir_que_va_bien_con_otras_palabras_vale_si_no_hay_peros() {
        let si_va = opciones(&Falta::SiVa);
        for dice in [
            "Va perfecto, el mando también",
            "va genial",
            "It works great, the controller too",
            "很好，手柄也正常",
        ] {
            assert_eq!(contesta(dice, &si_va), Some(Quedo::Bien), "{dice}");
        }
        for dice in [
            "va bien, pero el sonido no me convence",
            "va bien la imagen",
            "¿va genial?",
            "it works, but it's odd",
            "很好，但是有点怪",
        ] {
            assert_eq!(contesta(dice, &si_va), None, "{dice}");
        }
    }

    #[test]
    fn lo_que_queda_igual_se_entiende_escrito() {
        let quedado = opciones(&Falta::ComoHaQuedado("en una ventana".into()));
        assert_eq!(contesta("igual", &quedado), Some(Quedo::Igual));
        assert_eq!(contesta("还是一样", &quedado), Some(Quedo::Igual));
        assert_eq!(
            contesta("ahora se ve negro", &quedado),
            Some(Quedo::LePasa("negro"))
        );
    }

    #[test]
    fn lo_que_no_tiene_remedio_consta_y_lo_demas_se_pregunta() {
        let como = |estado, falta| Como {
            estado,
            dice: Some("Lo que sea".into()),
            falta,
            ..Como::default()
        };
        let no = como("sin_arreglo", None)
            .contar()
            .expect_err("no ha salido");
        let llamada = Llamada {
            id: "c1".into(),
            nombre: "juego_de_windows".into(),
            argumentos: String::new(),
        };
        assert_eq!(sin_remedio(&llamada, &no).as_deref(), Some("Lo que sea"));
        let abierto = como("arranca", Some(Falta::SiVa))
            .contar()
            .expect("abierto");
        assert_eq!(abierto.pregunta, Some(Falta::SiVa.pregunta()));
        assert!(sin_remedio(&llamada, &abierto.texto).is_none());
        // Con otra pregunta en pantalla, esa va primero.
        let ocupada = Como {
            en_pantalla: true,
            ..como("instalando", Some(Falta::SiVa))
        };
        assert!(ocupada.contar().expect("espera").pregunta.is_none());
    }

    #[test]
    fn se_le_dice_cual_es_sin_nombrarlo() {
        let asa = Asa {
            de: De::Descarga,
            n: 4,
        };
        assert_eq!(los_que_nombra(&[]), None);
        let uno = los_que_nombra(&[(asa, "por_probar")]).expect("uno");
        assert!(uno.contains("es d4") && uno.contains("juego_de_windows"));
    }
}
