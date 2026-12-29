//! Decir un texto mientras se escribe: qué trozo se puede decir ya, sin partir una palabra ni una frase por donde no toca.

use crate::texto::frase::{CORTA, Corte, corte};
use crate::{Final, Frase, Idioma, Medida};

/// Si a un texto le puede quedar algo por llegar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escrito {
    /// Se está escribiendo: su última palabra puede estar a medias.
    Creciendo,
    /// Está entero.
    Entero,
}

/// Lo que se lleva dicho de la primera frase de un texto que va llegando.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seguida {
    dicho: String,
    acabada: bool,
}

impl Seguida {
    /// El trozo que se puede decir ya, o nada. Va de coma en coma, hasta el final de la primera frase; si ya está
    /// entera, sale de una vez. Con [`Medida::Trozo`] o [`Medida::Poco`] solo da el primero, y el resto si acaba siendo una pregunta.
    pub fn toma<'a>(
        &mut self,
        texto: &'a str,
        idioma: Idioma,
        medida: Medida,
        escrito: Escrito,
    ) -> Option<&'a str> {
        if self.acabada {
            return None;
        }
        // Si lo dicho ha cambiado, lo que sigue ya no pega con lo que se ha oído.
        let Some(falta) = texto.strip_prefix(self.dicho.as_str()) else {
            self.acabada = true;
            return None;
        };
        let empezada = !self.dicho.is_empty();
        let (hasta, fin) = hasta_donde(falta, idioma, escrito, empezada)?;
        self.acabada = fin.is_some();
        if empezada && medida != Medida::Frase && fin != Some(Final::Pregunta) {
            return None;
        }
        let trozo = &falta[..hasta];
        self.dicho.push_str(trozo);
        Some(trozo)
    }

    /// Los octetos que ya se han dicho: por ahí empieza el trozo siguiente.
    #[must_use]
    pub fn lleva(&self) -> usize {
        self.dicho.len()
    }

    /// Ya no queda nada que decir.
    #[must_use]
    pub fn acabada(&self) -> bool {
        self.acabada
    }

    /// Ha empezado a decirse.
    #[must_use]
    pub fn empezada(&self) -> bool {
        !self.dicho.is_empty()
    }
}

/// Hasta qué octeto se puede decir, y cómo acaba si es el final de la frase.
fn hasta_donde(
    falta: &str,
    idioma: Idioma,
    escrito: Escrito,
    empezada: bool,
) -> Option<(usize, Option<Final>)> {
    // Un «¡Hola!» solo no se dice: sigue con lo que venga. Detrás de algo ya dicho, sí.
    let basta = |hasta: usize| {
        empezada || Frase::leer(&falta[..hasta], idioma).is_some_and(|f| f.silabas.len() >= CORTA)
    };
    let mut coma = None;
    let mut signos = falta.char_indices().peekable();
    while let Some((i, c)) = signos.next() {
        let detras = signos.peek().map(|&(_, c)| c);
        // El punto del final puede ser el de «1.080»: hasta ver qué lleva detrás no se sabe.
        if detras.is_none() && escrito == Escrito::Creciendo {
            break;
        }
        let hasta = i + c.len_utf8();
        match corte(c, detras) {
            Some(Corte::Fin(fin)) if basta(hasta) => return Some((hasta, Some(fin))),
            Some(Corte::Coma) if basta(hasta) => coma = Some(hasta),
            _ => {}
        }
    }
    match escrito {
        Escrito::Entero if falta.chars().any(char::is_alphanumeric) => {
            Some((falta.len(), Some(Final::Cuenta)))
        }
        Escrito::Entero => Some((0, Some(Final::Cuenta))),
        Escrito::Creciendo => coma.map(|hasta| (hasta, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo escribe letra a letra y apunta lo que se va diciendo.
    fn dicho(texto: &str, idioma: Idioma, medida: Medida) -> Vec<&str> {
        let mut seguida = Seguida::default();
        let mut sale = Vec::new();
        for (i, c) in texto.char_indices() {
            let hasta = i + c.len_utf8();
            sale.extend(seguida.toma(&texto[..hasta], idioma, medida, Escrito::Creciendo));
        }
        sale.extend(seguida.toma(texto, idioma, medida, Escrito::Entero));
        sale.retain(|t| !t.is_empty());
        sale
    }

    #[test]
    fn se_dice_segun_llega_y_solo_la_primera_frase() {
        let texto = "He encontrado tres copias, dos en español, y la mejor pesa 1.080 megas. ¿Cuál quieres?";
        assert_eq!(
            dicho(texto, Idioma::Espanol, Medida::Frase),
            [
                "He encontrado tres copias,",
                " dos en español,",
                " y la mejor pesa 1.080 megas."
            ]
        );
        assert_eq!(
            dicho(texto, Idioma::Espanol, Medida::Trozo),
            ["He encontrado tres copias,"]
        );
    }

    #[test]
    fn si_ya_esta_entera_sale_de_una_vez() {
        let mut s = Seguida::default();
        let texto = "Ya está, y con subtítulos. Tarda poco.";
        let mut toma = |escrito| s.toma(texto, Idioma::Espanol, Medida::Frase, escrito);
        assert_eq!(toma(Escrito::Creciendo), Some("Ya está, y con subtítulos."));
        assert_eq!(toma(Escrito::Entero), None);
        assert!(s.acabada());
    }

    #[test]
    fn una_pregunta_se_dice_entera_aunque_hable_poco() {
        assert_eq!(
            dicho(
                "Tengo dos, ¿cuál prefieres?",
                Idioma::Espanol,
                Medida::Trozo
            ),
            ["Tengo dos,", " ¿cuál prefieres?"]
        );
    }

    #[test]
    fn un_saludo_corto_sigue_con_lo_que_venga() {
        assert_eq!(
            dicho("¡Hola! Soy Undine. Dime.", Idioma::Espanol, Medida::Frase),
            ["¡Hola! Soy Undine."]
        );
        assert_eq!(dicho("Vale", Idioma::Espanol, Medida::Frase), ["Vale"]);
        assert!(dicho("…", Idioma::Espanol, Medida::Frase).is_empty());
    }

    #[test]
    fn en_ingles_y_en_chino_tambien() {
        assert_eq!(
            dicho(
                "I found three copies, and one is in 4K. Want it?",
                Idioma::Ingles,
                Medida::Frase
            ),
            ["I found three copies,", " and one is in 4K."]
        );
        assert_eq!(
            dicho(
                "找到了三个版本，其中一个是高清的。要下载吗？",
                Idioma::Chino,
                Medida::Frase
            ),
            ["找到了三个版本，", "其中一个是高清的。"]
        );
    }

    #[test]
    fn si_se_reescribe_lo_dicho_se_calla() {
        let mut s = Seguida::default();
        let toma = |s: &mut Seguida, t: &'static str| {
            s.toma(t, Idioma::Espanol, Medida::Frase, Escrito::Creciendo)
        };
        assert!(toma(&mut s, "He encontrado tres, y ").is_some());
        assert_eq!(toma(&mut s, "Solo hay una. Es "), None);
        assert!(s.acabada());
    }
}
