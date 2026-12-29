//! El japonés de arriba abajo: las letras caen una debajo de otra y los renglones van de derecha a izquierda.
//!
//! Se compone tumbado. Lo que aquí mide «de ancho» un renglón es el alto de la página, y lo que se baja al pasar al
//! siguiente es lo que se va hacia la izquierda. Así todo lo demás (cortar páginas, saber por dónde se va, buscar,
//! subrayar) es lo mismo que en cualquier libro, y solo cambia cómo se pinta. No pinta nada: va en un hilo de fondo.

use std::ops::Range;

use rune::text::measure;
use rune::tok::{Family, TextStyle};
use undaload_engines::taller::lectura::{Alinea, Celda, Clase, Parrafo};

use super::pagina::{Dibujo, Escrito, Forma, Letra, Pieza, Renglon, tramos, vestir};

/// Letras por renglón con las que se lee cómodo.
pub(super) const LETRAS: f32 = 42.0;
/// Renglones por página, por ancha que sea la ventana.
pub(super) const RENGLONES: f32 = 22.0;

/// Lo que va junto en un sitio del renglón: una letra, un número de dos cifras o una palabra en letra latina, que va
/// tumbada.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Casilla {
    /// Qué bytes del texto del libro son suyos.
    pub del_libro: Range<usize>,
    /// Dónde empieza en lo que se pinta.
    pub pintada: usize,
    /// Desde lo alto del renglón, y cuánto ocupa.
    pub y: f32,
    pub mide: f32,
    pub tumbada: bool,
}

/// No pueden empezar renglón: cierran, siguen a otra o son pequeñas.
fn no_empieza(c: char) -> bool {
    "、。，．・：；？！‼⁇⁈⁉゛゜ヽヾゝゞ々ー」』）］｝〕〉》】〙〗〟’”…‥—〜～,.:;?!)]}\
     ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ"
        .contains(c)
}

/// No pueden acabarlo: abren.
fn no_acaba(c: char) -> bool {
    "「『（［｛〔〈《【〘〖〝‘“([{".contains(c)
}

/// Va pegada a la de antes: una tilde suelta, un sonido marcado o cómo se dibuja la anterior.
fn va_con_la_de_antes(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{e0100}'..='\u{e01ef}')
}

/// Como se escribe de pie: los signos tienen ahí otro dibujo, y Unicode les da el suyo.
pub(super) fn dibujo_de(c: char) -> char {
    match c {
        '、' => '︑',
        '。' => '︒',
        '，' => '︐',
        '：' => '︓',
        '；' => '︔',
        '！' => '︕',
        '？' => '︖',
        '…' => '︙',
        '‥' => '︰',
        '—' | '―' => '︱',
        '（' | '(' => '︵',
        '）' | ')' => '︶',
        '｛' => '︷',
        '｝' => '︸',
        '〔' => '︹',
        '〕' => '︺',
        '【' => '︻',
        '】' => '︼',
        '《' => '︽',
        '》' => '︾',
        '〈' => '︿',
        '〉' => '﹀',
        '「' => '﹁',
        '」' => '﹂',
        '『' => '﹃',
        '』' => '﹄',
        '［' => '﹇',
        '］' => '﹈',
        c => c,
    }
}

/// Las letras con las que se ve bien en japonés. macOS las trae todas.
pub(super) fn familia(letra: Letra, suya: Family) -> Family {
    match letra {
        Letra::Propia => suya,
        Letra::Sistema | Letra::Clara | Letra::Dislexia => {
            Family::Named("Hiragino Sans, Hiragino Kaku Gothic ProN")
        }
        Letra::NuevaYork | Letra::Georgia | Letra::Iowan | Letra::Charter => {
            Family::Named("Hiragino Mincho ProN, Hiragino Sans")
        }
    }
}

/// Qué va junto en cada sitio. `ancha` dice lo que mide una palabra latina.
fn en_casillas(
    texto: &str,
    celda: f32,
    tope: f32,
    ancha: &dyn Fn(&str) -> f32,
) -> Vec<(Range<usize>, f32, bool)> {
    let mut hay: Vec<(Range<usize>, f32, bool)> = Vec::new();
    let mut letras = texto.char_indices().peekable();
    while let Some((i, c)) = letras.next() {
        let mut fin = i + c.len_utf8();
        if c.is_ascii_graphic() && !no_empieza(c) && !no_acaba(c) {
            while let Some((j, _)) = letras.next_if(|(_, c)| c.is_ascii_graphic()) {
                fin = j + 1;
            }
            let suya = &texto[i..fin];
            if suya.len() <= 2 {
                // «12» cabe de pie en el sitio de una.
                hay.push((i..fin, celda, false));
                continue;
            }
            let mide = ancha(suya);
            if mide <= tope {
                hay.push((i..fin, mide.max(celda), true));
            } else {
                // Una dirección que no cabe: letra a letra.
                hay.extend((i..fin).map(|b| (b..b + 1, celda, false)));
            }
            continue;
        }
        if va_con_la_de_antes(c)
            && let Some((suya, ..)) = hay.last_mut()
        {
            suya.end = fin;
            continue;
        }
        let mide = match c {
            '\n' => 0.0,
            ' ' => celda / 2.0,
            _ => celda,
        };
        hay.push((i..fin, mide, false));
    }
    hay
}

/// Cuántas entran en el renglón que empieza en `desde`, respetando las que no pueden ir en los bordes.
fn las_que_entran(
    texto: &str,
    hay: &[(Range<usize>, f32, bool)],
    desde: usize,
    tope: f32,
) -> usize {
    let primera = |i: usize| texto[hay[i].0.clone()].chars().next().unwrap_or(' ');
    let (mut lleva, mut hasta) = (0.0, desde);
    while hasta < hay.len() {
        if primera(hasta) == '\n' {
            return hasta + 1;
        }
        if hasta > desde && lleva + hay[hasta].1 > tope + 0.5 {
            break;
        }
        lleva += hay[hasta].1;
        hasta += 1;
    }
    if hasta == hay.len() {
        return hasta;
    }
    // Dejando siempre algo en el renglón: una fila de signos no puede pararlo todo.
    (desde + 1..=hasta)
        .rev()
        .find(|c| !no_empieza(primera(*c)) && !no_acaba(primera(*c - 1)))
        .unwrap_or(hasta)
}

/// Un párrafo de pie.
pub(super) fn escribir(p: &Parrafo, f: &Forma) -> Pieza {
    let (estilo, arriba, abajo) = vestir(p.clase, f);
    let largo = (f.ancho - arriba - abajo).max(estilo.size * 4.0);
    let celda = estilo.size * (1.0 + f.entre_letras);
    let ancha = |t: &str| measure(t, &[], estilo, None).0;
    let hay = en_casillas(&p.texto, celda, largo, &ancha);
    let paso = estilo.line_height;
    let corrido = matches!(
        p.clase,
        Clase::Normal | Clase::Cita | Clase::Punto(_) | Clase::Nota
    );
    let justifica = f.justificado && corrido && p.alinea == Alinea::Suya;
    let mut texto = String::with_capacity(p.texto.len() * 4 / 3);
    let (mut casillas, mut renglones) = (Vec::with_capacity(hay.len()), Vec::new());
    let mut desde = 0;
    while desde < hay.len() {
        let hasta = las_que_entran(&p.texto, &hay, desde, largo);
        let suyas = &hay[desde..hasta];
        let lleva: f32 = suyas.iter().map(|x| x.1).sum();
        let sobra = (largo - lleva).max(0.0);
        let se_corta = p.texto[suyas[suyas.len() - 1].0.clone()].starts_with('\n');
        // Lo que se ha dejado para el siguiente se reparte: si no, los renglones acabarían a distinta altura.
        let aire = if justifica && hasta < hay.len() && !se_corta && suyas.len() > 1 {
            (sobra / (suyas.len() - 1) as f32).min(celda * 0.35)
        } else {
            0.0
        };
        let mut y = match p.alinea {
            Alinea::Centro => sobra / 2.0,
            Alinea::Final => sobra,
            Alinea::Suya => 0.0,
        };
        let empieza = texto.len();
        for (del_libro, mide, tumbada) in suyas {
            let suyo = &p.texto[del_libro.clone()];
            casillas.push(Casilla {
                del_libro: del_libro.clone(),
                pintada: texto.len(),
                y,
                mide: *mide,
                tumbada: *tumbada,
            });
            texto.push_str(suyo);
            // Cada una en su renglón: así se sabe cuál se señala aunque estén una encima de otra.
            if suyo != "\n" {
                texto.push('\n');
            }
            y += mide + aire;
        }
        let n = renglones.len() as f32;
        renglones.push(Renglon {
            letras: empieza..texto.len(),
            arriba: paso * n,
            abajo: paso * (n + 1.0),
        });
        desde = hasta;
    }
    let alto = paso * (renglones.len() as f32).max(1.0);
    let e = Escrito {
        texto,
        sangria: 0,
        guiones: Vec::new(),
        tramos: Vec::new(),
        estilo,
        renglones,
        clase: p.clase,
        alinea: p.alinea,
        justificado: false,
        aires: Vec::new(),
        marca: p.marca.clone().map(|m| (m, 1.3 * f.cuerpo)),
        casillas,
    };
    let e = Escrito {
        tramos: tramos(p, &estilo, &|i| e.pintado(i)),
        ..e
    };
    Pieza {
        x: arriba,
        y: 0.0,
        ancho: largo,
        alto,
        dibujo: Dibujo::Escrito(Box::new(e)),
    }
}

/// Una tabla no se puede tumbar ni partir entre páginas: se lee fila a fila.
pub(super) fn de_una_tabla(filas: &[Vec<Celda>]) -> Parrafo {
    let filas: Vec<String> = filas
        .iter()
        .map(|f| {
            let celdas: Vec<&str> = f.iter().map(|c| c.texto.as_str()).collect();
            celdas.join("　")
        })
        .collect();
    Parrafo {
        clase: Clase::Nota,
        texto: filas.join("\n"),
        ..Parrafo::default()
    }
}

/// Lo que se ha medido de pie, puesto en el sitio que ocupa tumbado: en medio del renglón.
pub(super) fn girar(p: Pieza, f: &Forma) -> Pieza {
    Pieza {
        x: ((f.ancho - p.alto) / 2.0).max(0.0),
        ancho: p.alto,
        alto: p.ancho,
        ..p
    }
}

/// Un estilo para una columna de letras: lo que baja de una a otra lo dice la composición.
pub(super) fn en_columna(estilo: TextStyle, baja: f32) -> TextStyle {
    estilo.tracking(0.0).lh(baja)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const NEKO: &str = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。";

    fn forma(letras: f32, alto: f32) -> Forma {
        Forma {
            ancho: letras * 20.0,
            alto,
            familia: familia(Letra::NuevaYork, Family::Sans),
            cuerpo: 20.0,
            interlinea: 1.6,
            justificado: true,
            guiones: false,
            entre_letras: 0.0,
            entre_palabras: None,
            con_aire: false,
            de_pie: true,
        }
    }

    fn parrafo(texto: &str) -> Parrafo {
        Parrafo {
            texto: texto.to_owned(),
            ..Parrafo::default()
        }
    }

    fn escrito(p: &Pieza) -> &Escrito {
        match &p.dibujo {
            Dibujo::Escrito(e) => e,
            otro => panic!("{otro:?}"),
        }
    }

    /// Lo que dice cada renglón, sin los saltos de cada letra.
    fn dicen(p: &Pieza) -> Vec<String> {
        let e = escrito(p);
        let suyos = e.renglones.iter();
        suyos
            .map(|r| e.texto[r.letras.clone()].replace('\n', ""))
            .collect()
    }

    #[test]
    fn ningun_renglon_empieza_por_lo_que_cierra_ni_acaba_en_lo_que_abre() {
        let texto = format!("{NEKO}「なんだ」とゆった。（そうか）…っと、ー。");
        for letras in 4..24 {
            let p = escribir(&parrafo(&texto), &forma(letras as f32, 400.0));
            let hay = dicen(&p);
            assert_eq!(hay.concat(), texto, "a {letras} no falta nada");
            for r in hay.iter().skip(1) {
                assert!(
                    !no_empieza(r.chars().next().expect("algo")),
                    "{letras}: {r}"
                );
            }
            for r in &hay[..hay.len() - 1] {
                assert!(!no_acaba(r.chars().last().expect("algo")), "{letras}: {r}");
            }
            let fin = |c: &Casilla| c.y + c.mide;
            let mayor = escrito(&p).casillas.iter().map(fin).fold(0.0, f32::max);
            assert!(mayor <= p.ancho + 0.5, "a {letras} se sale: {mayor}");
        }
    }

    #[test]
    fn de_lo_que_se_pinta_al_libro_y_vuelta() {
        let texto = "昭和12年、Tokyoへ行った。が\u{3099}";
        let p = escribir(&parrafo(texto), &forma(30.0, 400.0));
        let e = escrito(&p);
        for (i, _) in texto.char_indices() {
            assert_eq!(e.del_libro(e.pintado(i)), i, "{}", &texto[i..]);
        }
        assert_eq!(e.del_libro(e.texto.len()), texto.len());
        let suyas: Vec<(&str, bool)> = e
            .casillas
            .iter()
            .map(|c| (&texto[c.del_libro.clone()], c.tumbada))
            .collect();
        assert!(
            suyas.contains(&("12", false)),
            "dos cifras, de pie y juntas"
        );
        assert!(suyas.contains(&("Tokyo", true)), "una palabra, tumbada");
        assert!(suyas.contains(&("が\u{3099}", false)));
    }

    #[test]
    fn una_fila_de_signos_o_una_direccion_larguisima_no_lo_paran() {
        for texto in ["。".repeat(50), "「".repeat(50), "x".repeat(400)] {
            let p = escribir(&parrafo(&texto), &forma(6.0, 400.0));
            assert_eq!(dicen(&p).concat(), texto);
        }
        assert!(dicen(&escribir(&parrafo(""), &forma(6.0, 400.0))).is_empty());
        let con_salto = escribir(&parrafo("一\n二"), &forma(6.0, 400.0));
        assert_eq!(dicen(&con_salto), ["一", "二"]);
    }
}
