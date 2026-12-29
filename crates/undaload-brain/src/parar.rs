//! Lo que se escribe mientras el asistente trabaja o espera un permiso. Manda sobre lo que hay a medias, salvo que diga
//! que es para después («y luego busca la segunda») o que se siga («no pares»).

use crate::assistant::strip_accents;
use crate::topes::{busca, juntas, palabras, sin_seguir};

/// ¿Es para cuando acabe lo de ahora? Lo dice él, o pide que se siga. Ante la duda no: lo último que se dice manda.
/// `le_pregunta`: tiene un permiso delante, y ahí «no hace falta» no pide que se siga, sino que le contesta.
#[must_use]
pub fn para_despues(texto: &str, le_pregunta: bool) -> bool {
    let texto = texto.trim();
    let suelta = juntas(&palabras(texto));
    if !le_pregunta && pide_que_siga(texto, &suelta) {
        return true;
    }
    if corrige(texto) {
        return false;
    }
    let llana = suelta.trim();
    // «Y la de Alien» es otra más; «y en español» y «¿y cuánto ocupa?» van por lo de ahora.
    let otra_mas = busca!(r"^(y|and) ").is_match(llana)
        && !busca!(
            r"^(y|and) (en|con|sin|que|de|del|a|al|por|para|solo|no|ya|in|with|without|only|not|no|from|for|make)( |$)"
        )
        .is_match(llana)
        // «Y esa tampoco la toques» es de lo que se va a hacer ahora.
        && !busca!(r" (no|tampoco|nunca|not|neither|never|don t|dont) ").is_match(&suelta);
    dice_que_luego(texto) || otra_mas && !pregunta(texto)
}

/// «Luego», «cuando acabes», «busca también…»: lo deja para después con todas las letras.
#[must_use]
pub fn dice_que_luego(texto: &str) -> bool {
    let texto = texto.trim();
    let suelta = juntas(&palabras(texto));
    let llana = suelta.trim();
    busca!(
        r"^(luego|despues|mas tarde|de paso|ademas|tambien|al (acabar|terminar)|cuando (acabes|termines|puedas|acabe|termine|se baje|baje|este)|then|later|also|afterwards|after (that|this|it|you)|when (you|it|that|this)|once (you|it|that|this)) "
    )
    .is_match(llana)
        || busca!(
            r" (y|and) (luego|despues|tambien|ademas|de paso|then|also|later|afterwards) | cuando (acabes|termines|puedas|acabe|termine|se baje) | al (acabar|terminar) | when (you|it|that|this) (s |re |is |are )?(finish|finishes|finished|done|ends|end) | (once|after) (you|it|that|this) (s |re |is |are )?(finish|finishes|finished|done|ends) | (busca|buscame|baja|bajame|descarga|descargame|pon|ponme|find|get|download) tambien "
        )
        .is_match(&suelta)
        || busca!(r"^(然后|之后|以后|再|也|还有|顺便|另外)|(完|好|束|成)了?(以后|之后|后|再)").is_match(texto)
}

/// Con una pregunta delante, ¿pide otra cosa en vez de contestarla? «¿La película o la música?», «oye, y bájame Blender». Hace falta
/// que pida algo con su nombre y que ese nombre no esté en lo que se le preguntó: «baja la música», «la segunda» y «bájame la banda
/// sonora» la contestan.
#[must_use]
pub fn es_otro_encargo(dicho: &str, le_preguntan: &str, opciones: &[String]) -> bool {
    use crate::turno::De;
    let mut pide: Vec<String> = crate::descargar::cada_una(dicho)
        .cosas
        .into_iter()
        .map(|(plan, _)| plan.query)
        .collect();
    if let Some(De::Llamada(suyas)) = crate::turno::leer(dicho).map(|t| t.de) {
        pide.push(suyas.join(" "));
    }
    // «¿Cuál?», «¿cómo se llama?»: cualquier nombre lo contesta.
    let quiere_un_nombre = opciones.is_empty()
        && (busca!(
            r" (que (titulo|nombre|busco|quieres|te apetece|pelicula|serie|juego|programa|libro|disco|cancion)|como se llama|cual (es|quieres|busco)|dime (un|el|que|cual)|what (is it|title|name|should|do you)|which (one|title|movie|show|game|app)|tell me) | cual $"
        )
        .is_match(&juntas(&palabras(le_preguntan)))
            || ["叫什么", "什么名字", "哪一部", "哪部", "哪个", "想要什么", "找什么"]
                .iter()
                .any(|p| le_preguntan.contains(p)));
    if quiere_un_nombre {
        return false;
    }
    let delante = format!("{le_preguntan} {}", opciones.join(" "));
    pide.iter().any(|que| no_estaba(que, &delante))
}

/// ¿Nombra algo, y no está en lo que se tiene delante?
fn no_estaba(que: &str, delante: &str) -> bool {
    /// Con solo esto no se nombra nada: se elige entre lo que hay.
    const DE_ELEGIR: &[&str] = &[
        "pelicula",
        "peli",
        "serie",
        "musica",
        "cancion",
        "canciones",
        "disco",
        "album",
        "banda",
        "sonora",
        "libro",
        "audiolibro",
        "juego",
        "programa",
        "video",
        "temporada",
        "capitulo",
        "episodio",
        "version",
        "copia",
        "edicion",
        "original",
        "doblada",
        "doblado",
        "completa",
        "completo",
        "entera",
        "entero",
        "primera",
        "primero",
        "segunda",
        "segundo",
        "tercera",
        "tercero",
        "ultima",
        "ultimo",
        "otra",
        "otro",
        "otras",
        "otros",
        "sitio",
        "lado",
        "parte",
        "fuente",
        "idioma",
        "castellano",
        "espanol",
        "ingles",
        "latino",
        "subtitulos",
        "subtitulada",
        "calidad",
        "mejor",
        "peor",
        "grande",
        "pequena",
        "ligera",
        "nueva",
        "vieja",
        "todas",
        "todos",
        "todo",
        "ambas",
        "ambos",
        "dos",
        "tres",
        "cualquiera",
        "esa",
        "ese",
        "eso",
        "esta",
        "este",
        "movie",
        "film",
        "show",
        "music",
        "song",
        "soundtrack",
        "book",
        "game",
        "season",
        "episode",
        "copy",
        "dubbed",
        "full",
        "first",
        "second",
        "third",
        "last",
        "other",
        "another",
        "place",
        "english",
        "spanish",
        "subtitles",
        "quality",
        "best",
        "both",
        "all",
        "either",
        "any",
        "one",
        "two",
        "that",
        "this",
        "it",
    ];
    const ENLACES: &[&str] = &[
        "de", "del", "la", "el", "los", "las", "lo", "un", "una", "en", "con", "sin", "que", "a",
        "al", "y", "o", "por", "para", "the", "an", "of", "in", "on", "with", "and", "or", "for",
        "to", "from",
    ];
    let es_chino = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let letras: Vec<char> = que.chars().filter(|c| es_chino(*c)).collect();
    if letras.len() > 1 {
        let elige = [
            "电影", "音乐", "原声", "歌", "第一", "第二", "最后", "那个", "这个", "另一", "都",
            "版",
        ];
        return !elige.iter().any(|e| que.contains(e))
            && !letras
                .windows(2)
                .any(|par| delante.contains(&par.iter().collect::<String>()));
    }
    let delante = palabras(delante);
    let nombran: Vec<String> = palabras(que)
        .into_iter()
        .filter(|p| {
            let p = p.as_str();
            !ENLACES.contains(&p)
                && !DE_ELEGIR.contains(&p)
                && !p.starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    !nombran.is_empty() && !nombran.iter().any(|p| delante.contains(p))
}

/// ¿Solo quiere saber algo? Con el signo, o por cómo empieza.
#[must_use]
pub fn pregunta(texto: &str) -> bool {
    let suelta = juntas(&palabras(texto));
    texto.trim_end().ends_with(['?', '？'])
        || busca!(
            r"^ (y |and )?(donde|cuanto|cuanta|cuantos|cuantas|cual|cuales|quien|cuando|where|how|what|which|who|when) "
        )
        .is_match(&suelta)
        || ["哪里", "哪儿", "多少", "多大", "多久", "吗"]
            .iter()
            .any(|p| texto.contains(p))
}

/// ¿Para lo que está en marcha, o lo corrige?
#[must_use]
pub fn corrige(texto: &str) -> bool {
    let texto = texto.trim();
    let bajo = strip_accents(&texto.to_lowercase());
    let suelta = juntas(&palabras(texto));
    !pide_que_siga(texto, &suelta)
        && (se_para(&bajo, suelta.trim()) || dice_que_esta_mal(texto, &bajo, &suelta))
}

/// «No te preocupes», «déjalo bajando», «no pares»: lo de ahora sigue.
fn pide_que_siga(texto: &str, suelta: &str) -> bool {
    let llana = suelta.trim();
    busca!(
        r"^no (me preguntes|me consultes|hace falta|importa|pasa nada|te preocupes|need|problem|worries|rush|tengas)"
    )
    .is_match(llana)
        || busca!(
            r"^(dejalo|dejala) (listo|lista|terminad|acabad|puest|corriend|en marcha|bajando|ordenad)|^leave it (running|on|going)|actually leave it running|(bueno|digo) dejalo listo"
        )
        .is_match(llana)
        // «No pares, y después…» pide justo que siga.
        || busca!(
            r" (no (lo |la |te )?(pares|interrumpas|cortes|dejes)|sin (parar|interrumpir)|don t (stop|interrupt|pause)|dont (stop|interrupt|pause)|without stopping|keep going|sigue con) "
        )
        .is_match(suelta)
        || ["别停", "别中断", "不用停", "别打断"].iter().any(|s| texto.contains(s))
        || sin_seguir(texto, "不要停", &["在"])
        || texto.match_indices("继续").any(|(i, _)| {
            !["别", "不要", "不用"].iter().any(|n| texto[..i].ends_with(n))
        })
        || busca!(r"^(espera a que (acabe|termine|se baje|baje)|wait (until|for) (it|the|that|this))").is_match(llana)
        || busca!(r"^等.*(完|结束)了?(再|以后|之后|后)").is_match(texto)
        || busca!(r"^(别|不要)(着急|担心|忘|客气|急)").is_match(texto)
}

/// Empieza parando, o diciendo que no.
fn se_para(bajo: &str, llana: &str) -> bool {
    let excusa = ["ask", "worry", "forget", "need", "care", "want", "mind"];
    busca!(r"^(no|para)\s*[,.;:!]").is_match(bajo)
        || busca!(r"^para( (ya|todo|eso|esto|ahi|ahora|un momento))?$").is_match(llana)
        || busca!(
            r"^(no )?(espera|esperate|esperame|aguanta|parate|detente|alto|dejalo|dejala|dejalos|olvidalo|olvida|cancela|cancelalo|aun no|todavia no|ahora no|un momento|wait|hold on|hang on|stop|leave it|forget it|forget the|cancel|not yet|never mind|nevermind|pause)( |$)"
        )
        .is_match(llana)
        || busca!(r"^(ya no|de momento no|por ahora no|mejor no|asi no|not now|not that|scratch that|undo that)( |$)")
            .is_match(llana)
        || busca!(
            r"^no( (el|la|los|las|lo|es|era|eso|esa|ese|esos|esas|esta|este|asi|ahi|quiero|queria|digo|mejor|no|para|wait|the|that|this|not|keep|use|i|des|sigas)( |$)|$)"
        )
        .is_match(llana)
        || busca!(r"^no (lo |la |los |las |le |les |me )?(\w+es|\w+as|des|sigas)( |$)").is_match(llana)
        || busca!(
            r"^(mejor|en lugar de|en vez de|me referia|me equivoque|queria|era|cuando dije|i meant|actually|i wanted|i was asking|that wasn t|that wasnt|that s not|go back to|instead)( |$)"
        )
        .is_match(llana)
        || busca!(r"^(?:don t|dont|do not) (\w+)")
            .captures(llana)
            .is_some_and(|c| !excusa.iter().any(|e| c[1].starts_with(e)))
        || busca!(
            r"^(撤回|撤销|停下|别弄|我只是想|等等|等一下|先等|先停|停|暂停|算了|取消|先不要|先别|等我|别|不要|不是|那不是|我说的是|我要的是|还是用|还是选|回到上)|先别|先不要"
        )
        .is_match(bajo)
}

/// «Oye, cancela eso», «ese no es», «te estás saltando una»: si no habla de después, va por lo de ahora.
fn dice_que_esta_mal(texto: &str, bajo: &str, suelta: &str) -> bool {
    let de_despues = busca!(r" (cuando|luego|despues|tambien|when|after|then|also|once) ")
        .is_match(suelta)
        || ["然后", "之后", "以后", "完了再", "也"]
            .iter()
            .any(|d| texto.contains(d));
    if de_despues {
        return false;
    }
    let para = bajo
        .split([',', '.', ';', ':', '!', '，', '。', '！', '；'])
        .map(|p| juntas(&palabras(p)).trim().to_owned())
        .any(|p| {
            // «Para más tarde, busca otra» no para nada.
            let para_otra = p.strip_prefix("para ").is_some_and(|que| {
                !busca!(r"^(ya|todo|eso|esto|ahi|ahora|un momento|un segundo|la descarga|la conversion|la instalacion)( |$)")
                    .is_match(que)
            });
            !para_otra
                && busca!(r"^(para|pausa|pause|cancela|cancelalo|stop|go back|undo|vuelve atras|deshaz)( |$)")
                    .is_match(&p)
        });
    para || busca!(
        r" (ese|esa|eso|esos|esas) no | no es (ese|esa|eso|lo que) | (estas|estais) \w+ndo mal | te estas (saltando|equivocando|liando) | te has equivocado | te equivocas | corrige | corrigelo | corrigela | has puesto .* mal | fix (it|that) | wrong | you re missing | you missed | that s not "
    )
    .is_match(suelta)
        || ["停住", "停一下", "暂停", "改回", "重做", "错了", "转错", "下错", "弄错", "搞错", "改一下", "不对", "不是这"]
            .iter()
            .any(|m| texto.contains(m))
        || sin_seguir(texto, "停下", &["来问"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn para_o_corrige_lo_de_ahora() {
        for si in [
            "Espera, mejor la de 1080p",
            "No, la otra",
            "Déjalo.",
            "no bajes esa",
            "Vale, para, que lo estás convirtiendo mal.",
            "Me refería a la carpeta de entrada",
            "Quería buscar, no descargar",
            "para la descarga",
            "Not yet; stop there.",
            "Hold on, I changed my mind",
            "I meant copy the files, not move them.",
            "You're missing the subtitles, go back.",
            "算了，先放着。",
            "不是这个，是另一个。",
            "你转错电影了，停下。",
            "别继续了，你把专辑搞错了",
        ] {
            assert!(corrige(si), "{si}");
        }
    }

    #[test]
    fn lo_que_es_para_despues_no_para_nada() {
        for no in [
            "y busca también la segunda",
            "espera a que acabe y baja la otra",
            "no pares lo que estás haciendo, después mira si hay audiolibros",
            "para más tarde, busca otra",
            "de paso, para más tarde, pásame la lista de juegos",
            "no te preocupes por los subtítulos",
            "Déjalo listo para verlo",
            "gracias",
            "when you finish, add the subtitles",
            "don't stop the current job, but later I'd like a list",
            "wait until it finishes and then open it",
            "先别中断，等一下帮我把播客按节目分类",
            "别着急",
            "完成后再下载第二季",
        ] {
            assert!(!corrige(no), "{no}");
        }
    }

    #[test]
    fn solo_espera_lo_que_dice_que_es_para_despues() {
        for si in [
            "y busca también la segunda",
            "y la de Alien",
            "y luego ordénalas",
            "luego baja la otra",
            "cuando acabes, apaga el Mac",
            "busca también Alien",
            "espera a que acabe y baja la otra",
            "no pares lo que estás haciendo, después mira si hay audiolibros",
            "no te preocupes por los subtítulos",
            "Déjalo listo para verlo",
            "and then find the second one",
            "when you're done, add the subtitles",
            "don't stop the current job, but later I'd like a list",
            "然后找第二季",
            "完成后再下载第二季",
            "别着急",
        ] {
            assert!(para_despues(si, false), "{si}");
        }
        for no in [
            "no hombre, que si lo has instalado",
            "pues bórralo",
            "búscame El Quijote",
            "y en español",
            "¿y cuánto ocupa?",
            "y Nosferatu tampoco la toques",
            "and don't touch Nosferatu",
            "¿cuándo acaba?",
            "la de 1080p",
            "busca The Day After Tomorrow",
            "actually, find Alien",
            "delete it then",
            "Espera, mejor lo de Debian",
            "删掉它",
            "找一下《堂吉诃德》",
        ] {
            assert!(!para_despues(no, false), "{no}");
        }
        assert!(!para_despues("no te preocupes", true), "le contesta");
        assert!(para_despues("y luego busca Alien", true));
    }

    #[test]
    fn otro_encargo_no_contesta_a_lo_que_se_pregunta() {
        let dos = ["La película".to_owned(), "La música".to_owned()];
        let duda = "¿La película o la música?";
        for otro in [
            "oye, y bájame Blender",
            "bájame Blender",
            "no, mejor búscame El Quijote",
            "descárgame la primera temporada de Silo",
            "borra el GIMP",
            "download Blender",
            "帮我下载Blender",
            "下载《堂吉诃德》",
        ] {
            assert!(es_otro_encargo(otro, duda, &dos), "{otro}");
            assert!(es_otro_encargo(otro, duda, &[]), "{otro}");
        }
        for contesta in [
            "la música",
            "bájame la música",
            "la segunda",
            "descarga la segunda",
            "bájame la banda sonora",
            "las dos",
            "bájame las dos",
            "ninguna",
            "la de 1080p",
            "en español",
            "busca en otro sitio",
            "sí",
            "me da igual",
            "Blender",
            "download the soundtrack",
            "下载音乐",
            "第二个",
        ] {
            assert!(!es_otro_encargo(contesta, duda, &dos), "{contesta}");
            assert!(!es_otro_encargo(contesta, duda, &[]), "{contesta}");
        }
        // Lo que nombra ya estaba en la pregunta, o se le pide justo un nombre.
        assert!(!es_otro_encargo(
            "bájame Blender",
            "¿Bajo Blender 5 o la 4.5?",
            &[]
        ));
        for pide in [
            "¿Cuál?",
            "¿Qué busco? Dime un título.",
            "What should I look for?",
            "片子叫什么？",
        ] {
            assert!(!es_otro_encargo("busca Blender", pide, &[]), "{pide}");
        }
    }

    #[test]
    fn se_sabe_si_solo_pregunta() {
        for si in [
            "¿dónde está?",
            "cuanto le falta",
            "¿y cuánto ocupa?",
            "how long is left",
            "还要多久",
        ] {
            assert!(pregunta(si), "{si}");
        }
        for no in ["bórralo", "busca Dune", "y la de Alien", "删掉它"] {
            assert!(!pregunta(no), "{no}");
        }
    }
}
