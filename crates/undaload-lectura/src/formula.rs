//! Las fórmulas de un libro (MathML), en una línea que se lee, se busca y se dice en voz alta: «x² = a/(b + 1)».

use crate::entidades;
use crate::html::{Pieza, Piezas, atributo};
use crate::modelo::estilo;

const MAX_HONDO: usize = 64;
const MAX_NODOS: usize = 20_000;
/// Las que van entre lo de antes y lo de después, con aire a los lados.
const ENTRE: &str = "=≠≡≈≅∼≃<>≤≥≪≫∈∉∋⊂⊃⊆⊇∪∩∧∨+−-±∓×÷·∗∘⊕⊗→←↔⇒⇐⇔↦∣∥⊥:";
/// Las que se pueden quedar sin nada delante: «−1».
const DE_SIGNO: &str = "+−-±∓";
const ABREN: &str = "([{〈⟨|‖⌊⌈";

/// Lo que se escribe de una fórmula.
#[derive(Debug, PartialEq)]
pub(crate) enum Trozo {
    Texto(String, u8),
    /// Aquí empieza otro renglón.
    Linea,
}

#[derive(Debug)]
struct Nodo {
    nombre: String,
    atributos: String,
    texto: String,
    hijos: Vec<Nodo>,
}

impl Nodo {
    fn nuevo(nombre: &str, atributos: &str) -> Self {
        Self {
            nombre: nombre.to_owned(),
            atributos: atributos.to_owned(),
            texto: String::new(),
            hijos: Vec::new(),
        }
    }

    fn dice(&self, cual: &str) -> Option<String> {
        atributo(&self.atributos, cual)
    }

    fn es_hoja(&self) -> bool {
        matches!(&*self.nombre, "mi" | "mn" | "mo" | "mtext" | "ms")
    }

    /// Lo de dentro, sin los envoltorios que no dicen nada.
    fn pelado(&self) -> &Self {
        let mut n = self;
        while !n.es_hoja() && n.nombre != "mfenced" && n.nombre != "msqrt" && n.hijos.len() == 1 {
            n = &n.hijos[0];
        }
        n
    }

    /// Lleva varias cosas y, puesto en una línea, necesita paréntesis.
    fn suelto(&self) -> bool {
        let n = self.pelado();
        matches!(&*n.nombre, "mrow" | "mstyle" | "math" | "mpadded" | "mfrac") && n.hijos.len() != 1
    }
}

/// Lee hasta que se cierra la fórmula, que ya está abierta. Nada si no se cierra o no dice nada: `piezas` se queda
/// donde estaba. Con `llano`, sin subir ni bajar letras: en una tabla no se puede.
pub(crate) fn leer(piezas: &mut Piezas<'_>, llano: bool) -> Option<Vec<Trozo>> {
    let resto = piezas.resto();
    let fin = resto.find("math>")?;
    if !resto[..fin].rsplit('<').next()?.starts_with('/') {
        return None;
    }
    let raiz = arbol(piezas);
    let mut sale = Escrito {
        trozos: Vec::new(),
        llano,
    };
    sale.nodo(&raiz, 0, false);
    let dice = |t: &Trozo| matches!(t, Trozo::Texto(x, _) if !x.trim().is_empty());
    if !sale.trozos.iter().any(dice) {
        return None;
    }
    Some(sale.trozos)
}

fn arbol(piezas: &mut Piezas<'_>) -> Nodo {
    let mut pila = vec![Nodo::nuevo("math", "")];
    // Las que se cierran sin haber cabido.
    let mut fuera = 0_usize;
    let mut cuantos = 0;
    let meter = |pila: &mut Vec<Nodo>, n: Nodo| {
        if let Some(padre) = pila.last_mut() {
            padre.hijos.push(n);
        }
    };
    for pieza in piezas.by_ref() {
        match pieza {
            Pieza::Letras(t) => {
                if let Some(n) = pila.last_mut().filter(|n| n.es_hoja()) {
                    entidades::poner(t, &mut n.texto);
                }
            }
            Pieza::Tal(t) => {
                if let Some(n) = pila.last_mut().filter(|n| n.es_hoja()) {
                    n.texto.push_str(t);
                }
            }
            Pieza::Abre {
                nombre,
                atributos,
                sola,
            } => {
                cuantos += 1;
                if sola || cuantos > MAX_NODOS || pila.len() >= MAX_HONDO {
                    if !sola {
                        fuera += 1;
                    } else if cuantos <= MAX_NODOS {
                        meter(&mut pila, Nodo::nuevo(&nombre, atributos));
                    }
                } else {
                    pila.push(Nodo::nuevo(&nombre, atributos));
                }
            }
            Pieza::Cierra(nombre) if nombre == "math" => break,
            Pieza::Cierra(_) if fuera > 0 => fuera -= 1,
            Pieza::Cierra(nombre) => {
                if let Some(desde) = pila.iter().rposition(|n| n.nombre == *nombre)
                    && desde > 0
                {
                    while pila.len() > desde {
                        let Some(n) = pila.pop() else { break };
                        meter(&mut pila, n);
                    }
                }
            }
        }
    }
    while pila.len() > 1 {
        let Some(n) = pila.pop() else { break };
        meter(&mut pila, n);
    }
    pila.pop().unwrap_or_else(|| Nodo::nuevo("math", ""))
}

/// Un número o un signo, subido o bajado con su propia letra.
fn con_su_letra(c: char, sube: bool) -> Option<char> {
    const LLANAS: &str = "0123456789+-=()n";
    const SUBIDAS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿ";
    const BAJADAS: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₙ";
    let c = if c == '−' { '-' } else { c };
    let i = LLANAS.chars().position(|x| x == c)?;
    (if sube { SUBIDAS } else { BAJADAS }).chars().nth(i)
}

/// Lo que se pone encima de una letra: «x̄».
fn encima(marca: &str) -> Option<char> {
    Some(match marca {
        "¯" | "‾" | "_" | "―" | "−" => '\u{304}',
        "^" | "ˆ" | "̂" => '\u{302}',
        "~" | "˜" | "∼" => '\u{303}',
        "→" | "⃗" => '\u{20d7}',
        "˙" | "." => '\u{307}',
        "¨" => '\u{308}',
        _ => return None,
    })
}

struct Escrito {
    trozos: Vec<Trozo>,
    llano: bool,
}

impl Escrito {
    fn poner(&mut self, texto: &str, como: u8) {
        match self.trozos.last_mut() {
            Some(Trozo::Texto(t, suyo)) if *suyo == como => t.push_str(texto),
            _ if texto.is_empty() => {}
            _ => self.trozos.push(Trozo::Texto(texto.to_owned(), como)),
        }
    }

    /// La última letra escrita, sin contar espacios.
    fn ultima(&self) -> Option<char> {
        self.trozos.iter().rev().find_map(|t| match t {
            Trozo::Texto(t, _) => t.trim_end().chars().next_back(),
            Trozo::Linea => None,
        })
    }

    fn todos(&mut self, hijos: &[Nodo], como: u8, cercado: bool) {
        for (i, n) in hijos.iter().enumerate() {
            if n.nombre == "mo" {
                self.signo(n, i == 0, como);
            } else {
                self.nodo(n, como, cercado);
            }
        }
    }

    fn signo(&mut self, n: &Nodo, primero: bool, como: u8) {
        let dice: String = n
            .texto
            .trim()
            .chars()
            // Los que solo dicen a una máquina que ahí se multiplica o se aplica.
            .filter(|c| !('\u{2061}'..='\u{2064}').contains(c))
            .collect();
        let Some(c) = dice.chars().next() else { return };
        let ultima = self.ultima();
        let tras_otro = ultima.is_none_or(|u| ENTRE.contains(u) || ABREN.contains(u) || u == ',');
        if dice == "," || dice == ";" {
            self.poner(&format!("{dice} "), como);
        } else if !ENTRE.contains(c) || (DE_SIGNO.contains(c) && (primero || tras_otro)) {
            self.poner(&dice, como);
        } else {
            self.poner(&format!(" {dice} "), como);
        }
    }

    /// Con paréntesis si lleva varias cosas.
    fn junto(&mut self, n: &Nodo, como: u8) {
        if n.suelto() {
            self.poner("(", como);
            self.nodo(n, como, true);
            self.poner(")", como);
        } else {
            self.nodo(n, como, true);
        }
    }

    fn arriba_o_abajo(&mut self, n: &Nodo, como: u8, sube: bool) {
        let bit = if sube { estilo::SUBIDO } else { estilo::BAJADO };
        if !self.llano && como & (estilo::SUBIDO | estilo::BAJADO) == 0 {
            self.nodo(n, como | bit, true);
            return;
        }
        // Aquí no se puede subir la letra: o la tiene propia, o se escribe como a máquina.
        let mut aparte = Self {
            trozos: Vec::new(),
            llano: true,
        };
        aparte.nodo(n, 0, true);
        let dicho: String = aparte
            .trozos
            .iter()
            .map(|t| match t {
                Trozo::Texto(t, _) => t.as_str(),
                Trozo::Linea => " ",
            })
            .collect();
        let dicho = dicho.trim();
        if dicho.is_empty() {
            return;
        }
        let propias: Option<String> = dicho
            .chars()
            .filter(|c| *c != ' ')
            .map(|c| con_su_letra(c, sube))
            .collect();
        match propias {
            Some(p) => self.poner(&p, como),
            None => {
                self.poner(if sube { "^" } else { "_" }, como);
                if dicho.chars().count() > 1 {
                    self.poner(&format!("({dicho})"), como);
                } else {
                    self.poner(dicho, como);
                }
            }
        }
    }

    /// `cercado`: va entre corchetes o dentro de otra cosa, y no puede partirse en renglones.
    fn nodo(&mut self, n: &Nodo, como: u8, cercado: bool) {
        let h = n.hijos.as_slice();
        match &*n.nombre {
            "mi" => {
                let dice = n.texto.trim();
                let sola = dice.chars().count() == 1 && dice.chars().all(char::is_alphabetic);
                let recta = n.dice("mathvariant").is_some_and(|v| v == "normal");
                let letra = if sola && !recta { estilo::CURSIVA } else { 0 };
                // «sen x»: el nombre de una función no se pega a lo que le sigue ni a lo de antes.
                let pegada = self.ultima().is_some_and(char::is_alphabetic);
                if !sola && pegada {
                    self.poner(" ", como);
                }
                self.poner(dice, como | letra);
                if !sola && dice.chars().all(char::is_alphabetic) {
                    self.poner(" ", como);
                }
            }
            "mo" => self.signo(n, true, como),
            "mn" => self.poner(n.texto.trim(), como),
            "mtext" | "ms" => self.poner(&n.texto, como),
            "mspace" => self.poner(" ", como),
            "mfrac" if h.len() == 2 => {
                let sin_raya = n.dice("linethickness").is_some_and(|g| {
                    let g = g.trim();
                    g.starts_with('0') && !g.contains(|c: char| ('1'..='9').contains(&c))
                });
                if sin_raya {
                    // Un número combinatorio.
                    self.poner("(", como);
                    self.arriba_o_abajo(&h[0], como, true);
                    self.arriba_o_abajo(&h[1], como, false);
                    self.poner(")", como);
                } else {
                    self.junto(&h[0], como);
                    self.poner("/", como);
                    self.junto(&h[1], como);
                }
            }
            "msup" | "mover" | "msub" | "munder" if h.len() == 2 => {
                let sube = matches!(&*n.nombre, "msup" | "mover");
                self.nodo(&h[0], como, true);
                if n.nombre == "mover"
                    && let Some(marca) = encima(h[1].pelado().texto.trim())
                    && h[0].pelado().texto.trim().chars().count() == 1
                {
                    if let Some(Trozo::Texto(t, _)) = self.trozos.last_mut() {
                        t.push(marca);
                    }
                    return;
                }
                self.arriba_o_abajo(&h[1], como, sube);
            }
            "msubsup" | "munderover" if h.len() == 3 => {
                self.nodo(&h[0], como, true);
                self.arriba_o_abajo(&h[1], como, false);
                self.arriba_o_abajo(&h[2], como, true);
            }
            "msqrt" => {
                self.poner("√", como);
                let dentro = h.len() > 1 || h.first().is_some_and(Nodo::suelto);
                if dentro {
                    self.poner("(", como);
                }
                self.todos(h, como, true);
                if dentro {
                    self.poner(")", como);
                }
            }
            "mroot" if h.len() == 2 => {
                self.arriba_o_abajo(&h[1], como, true);
                self.poner("√", como);
                self.junto(&h[0], como);
            }
            "mfenced" => {
                let borde = |cual, si_no: &str| n.dice(cual).unwrap_or_else(|| si_no.to_owned());
                let entre = borde("separators", ",");
                let entre: Vec<char> = entre.chars().filter(|c| !c.is_whitespace()).collect();
                self.poner(borde("open", "(").trim(), como);
                for (i, x) in h.iter().enumerate() {
                    if i > 0
                        && let Some(c) = entre.get(i - 1).or(entre.last())
                    {
                        self.poner(&format!("{c} "), como);
                    }
                    self.nodo(x, como, true);
                }
                self.poner(borde("close", ")").trim(), como);
            }
            "mtable" => {
                for (i, fila) in h.iter().enumerate() {
                    if i > 0 && cercado {
                        self.poner("; ", como);
                    } else if i > 0 {
                        self.trozos.push(Trozo::Linea);
                    }
                    for (j, celda) in fila.hijos.iter().enumerate() {
                        if j > 0 {
                            self.poner(if cercado { ", " } else { " " }, como);
                        }
                        self.todos(&celda.hijos, como, cercado);
                    }
                }
            }
            // Lo mismo dicho de varias maneras: la primera es la que se ve.
            "semantics" | "maction" => {
                if let Some(primero) = h.first() {
                    self.nodo(primero, como, cercado);
                }
            }
            "annotation" | "annotation-xml" | "mphantom" | "mprescripts" | "none" => {}
            _ => {
                // Una matriz con sus corchetes al lado va en la misma línea que ellos.
                let entre_otros = cercado || h.iter().any(|x| x.nombre == "mo");
                self.todos(h, como, entre_otros);
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con «^{…}» y «_{…}» lo que va subido y bajado.
    fn dice(formula: &str, llano: bool) -> String {
        let marcado = format!("{formula}</math>después");
        let mut piezas = Piezas::de(&marcado);
        let trozos = leer(&mut piezas, llano).expect("dice algo");
        assert_eq!(piezas.resto(), "después");
        // Lo que va subido puede venir en varios trozos, unos en cursiva y otros no.
        let mut sale = String::new();
        let mut antes = 0;
        for t in &trozos {
            let (dicho, altura) = match t {
                Trozo::Linea => ("\n", 0),
                Trozo::Texto(t, e) => (t.as_str(), e & (estilo::SUBIDO | estilo::BAJADO)),
            };
            if altura != antes {
                sale.push_str(if antes == 0 { "" } else { "}" });
                sale.push_str(match altura {
                    estilo::SUBIDO => "^{",
                    estilo::BAJADO => "_{",
                    _ => "",
                });
            }
            sale.push_str(dicho);
            antes = altura;
        }
        sale.push_str(if antes == 0 { "" } else { "}" });
        sale.lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn se_leen_en_una_linea_sin_perder_lo_que_dicen() {
        let raiz = "<mi>x</mi><mo>=</mo><mfrac><mrow><mo>−</mo><mi>b</mi><mo>±</mo><msqrt><msup><mi>b</mi><mn>2</mn>\
                    </msup><mo>−</mo><mn>4</mn><mi>a</mi><mi>c</mi></msqrt></mrow><mrow><mn>2</mn><mi>a</mi></mrow></mfrac>";
        assert_eq!(dice(raiz, false), "x = (−b ± √(b^{2} − 4ac))/(2a)");
        assert_eq!(dice(raiz, true), "x = (−b ± √(b² − 4ac))/(2a)");
        let suma = "<munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover>\
                    <msub><mi>a</mi><mi>i</mi></msub>";
        assert_eq!(dice(suma, false), "∑_{i = 1}^{n}a_{i}");
        assert_eq!(dice(suma, true), "∑_(i = 1)ⁿa_i");
        let matriz = "<mi>A</mi><mo>=</mo><mfenced separators=\"\" open=\"[\" close=\"]\"><mrow><mtable>\
                      <mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd></mtr>\
                      <mtr><mtd><mn>3</mn></mtd><mtd><mn>4</mn></mtd></mtr></mtable></mrow></mfenced>";
        assert_eq!(dice(matriz, false), "A = [1, 2; 3, 4]");
        let pasos = "<mtable><mtr><mtd><mi>y</mi></mtd><mtd><mo>=</mo><mn>2</mn></mtd></mtr>\
                     <mtr><mtd><mi>z</mi></mtd><mtd><mo>=</mo><mo>-</mo><mn>1</mn></mtd></mtr></mtable>";
        assert_eq!(dice(pasos, false), "y = 2\nz = -1");
        assert_eq!(
            dice("<mover><mi>x</mi><mo>¯</mo></mover>", false),
            "x\u{304}"
        );
        assert_eq!(
            dice("<mi>sen</mi><mo>\u{2061}</mo><mi>x</mi><mspace/>", false),
            "sen x"
        );
        assert_eq!(
            dice(
                "<semantics><mi>x</mi><annotation>\\TeX</annotation></semantics>",
                false
            ),
            "x"
        );
    }

    #[test]
    fn una_rota_o_sin_fondo_no_se_come_el_libro() {
        let mut p = Piezas::de("<mi>x</mi><p>el resto</p>");
        assert_eq!(leer(&mut p, false), None);
        assert!(p.resto().starts_with("<mi>"));
        let honda = format!("{}<mi>x</mi></math>fin", "<mrow>".repeat(100_000));
        let mut p = Piezas::de(&honda);
        let _ = leer(&mut p, false);
        assert_eq!(p.resto(), "fin");
        let mut p = Piezas::de("</math>fin");
        assert_eq!(leer(&mut p, false), None);
    }
}
