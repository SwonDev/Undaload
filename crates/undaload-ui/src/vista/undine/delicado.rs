//! Si lo que se le escribe es algo triste de verdad: una muerte, una enfermedad, una ruptura o alguien que está mal. Se
//! mira al enviar, sin esperar al modelo, para que no la pille de broma. Las palabras están en `datos/delicado.txt`.
//!
//! Ante la duda, no: de una película con muertos se habla sonriendo. Por eso pide que sea de quien escribe o de los suyos, y
//! que en esa frase no se hable de una obra.

use std::sync::LazyLock;

use super::letras::es_ideograma;
use crate::formato::llano;

/// Las palabras que pueden separar a uno de los suyos de lo que le pasa, y en chino, las letras.
const CERCA: usize = 8;
const CERCA_EN_CHINO: usize = 10;
const MIOS: [&str; 8] = [
    "mi", "mis", "nuestro", "nuestra", "nuestros", "nuestras", "my", "our",
];

/// Lo que hay detrás de una clave del archivo.
fn lista(clave: &str) -> Vec<&'static str> {
    include_str!("../../../datos/delicado.txt")
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| *k == clave)
        .flat_map(|(_, v)| v.split(','))
        .map(str::trim)
        .collect()
}

struct Frases {
    sola: Vec<Vec<&'static str>>,
    suyo: Vec<&'static str>,
    pasa: Vec<Vec<&'static str>>,
    ficcion: Vec<&'static str>,
    chino_sola: Vec<&'static str>,
    chino_suyo: Vec<&'static str>,
    chino_pasa: Vec<&'static str>,
}

static FRASES: LazyLock<Frases> = LazyLock::new(|| {
    let en_palabras = |clave| {
        let frases = lista(clave).into_iter();
        frases.map(|f| f.split(' ').collect()).collect()
    };
    Frases {
        sola: en_palabras("sola"),
        suyo: lista("suyo"),
        pasa: en_palabras("pasa"),
        ficcion: lista("ficcion"),
        chino_sola: lista("chino-sola"),
        chino_suyo: lista("chino-suyo"),
        chino_pasa: lista("chino-pasa"),
    }
});

/// ¿Cuenta algo delicado?
pub fn lo_es(texto: &str) -> bool {
    texto
        .split(['.', '!', '?', '¡', '¿', '…', '\n', '。', '！', '？'])
        .any(|frase| {
            if frase.chars().any(es_ideograma) {
                en_chino(frase)
            } else {
                en_palabras(frase)
            }
        })
}

fn en_palabras(frase: &str) -> bool {
    let llana = llano(frase).replace('ñ', "n");
    let dice: Vec<&str> = llana
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let donde = |que: &[&str]| dice.windows(que.len()).position(|v| v == que);
    let f = &*FRASES;
    if f.sola.iter().any(|q| donde(q).is_some()) {
        return true;
    }
    if dice.iter().any(|p| f.ficcion.contains(p)) {
        return false;
    }
    // «Mi abuelo» y «mi mejor amigo».
    let quien = (0..dice.len()).find(|i| {
        let antes = &dice[i.saturating_sub(2)..*i];
        f.suyo.contains(&dice[*i]) && antes.iter().any(|p| MIOS.contains(p))
    });
    quien.is_some_and(|quien| {
        let pasa = |q: &Vec<&str>| donde(q).is_some_and(|i| i.abs_diff(quien) <= CERCA);
        f.pasa.iter().any(pasa)
    })
}

fn en_chino(frase: &str) -> bool {
    let f = &*FRASES;
    if f.chino_sola.iter().any(|q| frase.contains(q)) {
        return true;
    }
    let obra = ["电影", "电视剧", "游戏", "小说", "书", "歌", "剧情", "主角"];
    if !frase.contains('我') || obra.iter().any(|o| frase.contains(o)) {
        return false;
    }
    f.chino_suyo.iter().any(|quien| {
        frase.split_once(quien).is_some_and(|(_, detras)| {
            let cerca: String = detras.chars().take(CERCA_EN_CHINO).collect();
            f.chino_pasa.iter().any(|q| cerca.contains(q))
        })
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_triste_de_verdad_se_nota_al_leerlo() {
        for t in [
            "Esa la veía siempre con mi abuelo, que ya no está.",
            "Hoy ha muerto mi abuela",
            "Se murió mi perro anoche",
            "Estoy en el hospital, búscame algo para distraerme",
            "Me acaban de dejar",
            "Mi novia y yo hemos roto",
            "No tengo ganas de nada",
            "Mi mujer tiene cáncer. ¿Me buscas algo alegre?",
            "Me quiero morir",
            "My best friend died",
            "I'm in the hospital, find me something light",
            "She broke up with me",
            "我奶奶昨天去世了",
            "我失恋了",
            "我住院了，推荐点轻松的",
        ] {
            assert!(lo_es(t), "{t}");
        }
    }

    #[test]
    fn de_una_obra_o_de_un_archivo_se_habla_como_siempre() {
        for t in [
            "Me muero de ganas de verla",
            "Una de muertos vivientes",
            "Busca El club de los poetas muertos",
            "¿Ha muerto el torrent?",
            "Mi hermano quiere ver una peli donde el malo ha muerto",
            "Esa película la vi con mi abuelo",
            "¿Ya no está en ninguna fuente?",
            "Mi hijo ya no quiere dibujos",
            "Mi disco duro ha muerto",
            "Me han dejado un disco duro, ¿lo ordenas?",
            "Hemos roto el récord",
            "He aprobado el examen",
            "The link died",
            "My friend lost the subtitles",
            "资源不在了",
            "我朋友推荐的电影，主角死了",
        ] {
            assert!(!lo_es(t), "{t}");
        }
    }
}
