//! De lo que se llama igual, lo que es la obra que se pide. Una ficha solo se enseña si es de su clase y de su autor o de su
//! año: «Kind of Blue», de Miles Davis, no es un grupo ni un libro de otro.

use super::{Ficha, Lectura, Tipo, año_en};
use crate::category::Category;
use crate::publicacion::nombre_llano;

/// Lo que se sabe de la obra que se pide. Lo que no se sabe no descarta nada.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pedida {
    /// De qué clase es.
    pub clase: Option<Category>,
    /// De quién es. De una película o una serie puede ser quien sale en ella.
    pub autor: Option<String>,
    /// De qué año. Son dos si se dice «la del 22».
    pub años: Vec<u16>,
}

/// ¿Puede ser de esa clase? De alguien que hace música, sus discos también son música.
pub(super) fn es_de(tipo: Tipo, clase: Category) -> bool {
    match clase {
        Category::Music => matches!(tipo, Tipo::Disco | Tipo::Artista),
        Category::Libros => matches!(tipo, Tipo::Libro | Tipo::Autoria),
        // Lo que se pide como película y es una serie, o al revés, lo dicen las copias.
        Category::Movies | Category::Tv | Category::Anime => {
            matches!(tipo, Tipo::Pelicula | Tipo::Serie | Tipo::Saga | Tipo::Cine)
        }
        Category::Games => tipo == Tipo::Juego,
        Category::Programas | Category::Android => matches!(tipo, Tipo::Programa | Tipo::Juego),
        Category::Modelos | Category::Recursos | Category::Adult | Category::Otros => true,
    }
}

/// El nombre propio que sigue al último «de» o «by» de una descripción: «álbum de Miles Davis», «dirigida por David Lynch»,
/// «álbum de la banda británica The Who». Vacío si no nombra a nadie.
pub(super) fn a_quien_nombra(dato: &str) -> Vec<String> {
    /// Lo que cabe entre el «de» y el nombre: «la banda británica».
    const EN_MEDIO: usize = 4;
    let palabras: Vec<&str> = dato.split_whitespace().collect();
    let une = |p: &str| matches!(p, "de" | "del" | "por" | "by");
    let propio = |p: &str| p.starts_with(char::is_uppercase);
    let desde = (1..palabras.len()).rev().find_map(|i| {
        // El «de» de «Miguel de Cervantes» es suyo.
        let suyo = i > 2 && propio(palabras[i - 2]) && matches!(palabras[i - 1], "de" | "del");
        if !une(palabras[i - 1]) || suyo {
            return None;
        }
        let sigue = palabras[i..].iter().take(EN_MEDIO + 1);
        let sigue = sigue.take_while(|p| !une(p) && !p.starts_with(|c: char| c.is_ascii_digit()));
        sigue.clone().position(|p| propio(p)).map(|n| i + n)
    });
    let Some(desde) = desde else {
        return Vec::new();
    };
    let mut suyas: Vec<&str> = Vec::new();
    for p in palabras[desde..].iter().take(6) {
        if !propio(p) && !matches!(*p, "van" | "von" | "de" | "del" | "da" | "la" | "y" | "&") {
            break;
        }
        suyas.push(p);
        if p.ends_with([',', ';', ')']) {
            break;
        }
    }
    let mut nombre = nombre_llano(&suyas.join(" "));
    while nombre
        .last()
        .is_some_and(|p| matches!(p.as_str(), "de" | "del" | "da" | "la" | "van" | "von" | "y"))
    {
        nombre.pop();
    }
    nombre
}

/// ¿Es la misma persona? «Cervantes» y «Miguel de Cervantes Saavedra» son «Miguel de Cervantes», y «Juan García» no es «Ana
/// García».
fn es_el_mismo(uno: &[String], otro: &[String]) -> bool {
    let propias = |n: &[String]| -> Vec<String> {
        let une = |p: &str| matches!(p, "de" | "del" | "la" | "van" | "von" | "da" | "y" | "the");
        n.iter().filter(|p| !une(p)).cloned().collect()
    };
    let (uno, otro) = (propias(uno), propias(otro));
    let (corto, largo) = if uno.len() <= otro.len() {
        (&uno, &otro)
    } else {
        (&otro, &uno)
    };
    // «J. R. R. Tolkien» y «John Ronald Reuel Tolkien».
    let casa = |p: &String| {
        largo.contains(p)
            || p.chars().count() == 1 && largo.iter().any(|l| l.starts_with(p.as_str()))
    };
    corto.iter().any(|p| p.chars().count() > 1) && corto.iter().all(casa)
}

/// Lo que dice una ficha de lo que se pide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Casa {
    /// Consta que es ella.
    Si,
    /// No dice nada que lo confirme ni que lo niegue.
    NoConsta,
    /// Es otra.
    No,
}

impl Pedida {
    /// ¿Se sabe algo que distinga a una de las que se llaman igual?
    fn distingue(&self) -> bool {
        self.su_autor().is_some() || !self.años.is_empty()
    }

    /// Las palabras de su autor. «迈尔斯·戴维斯» no se puede comparar con «Miles Davis»: ni lo confirma ni lo niega.
    fn su_autor(&self) -> Option<Vec<String>> {
        let suyo = nombre_llano(self.autor.as_deref()?);
        (!suyo.is_empty() && suyo.concat().is_ascii()).then_some(suyo)
    }

    fn es_suyo(&self, quien: &[String]) -> Option<bool> {
        let suyo = self.su_autor()?;
        (!quien.is_empty()).then(|| es_el_mismo(&suyo, quien))
    }

    fn casa(&self, l: &Lectura) -> Casa {
        if self.clase.is_some_and(|c| !es_de(l.tipo, c)) {
            return Casa::No;
        }
        // Una persona es quien se pide o no lo es: «Kind of Blue», el grupo, no es de Miles Davis.
        let persona = matches!(l.tipo, Tipo::Artista | Tipo::Autoria | Tipo::Cine);
        if persona && self.autor.is_some() {
            return match self.es_suyo(&nombre_llano(&l.nombre)) {
                Some(true) => Casa::Si,
                _ => Casa::No,
            };
        }
        let de_ver = matches!(l.tipo, Tipo::Pelicula | Tipo::Serie | Tipo::Saga);
        let su_año = año_en(&l.dato);
        let de_su_año = su_año
            .filter(|_| !self.años.is_empty())
            .map(|a| self.años.iter().any(|b| a.abs_diff(*b) <= 1));
        match (self.es_suyo(&a_quien_nombra(&l.dato)), de_su_año) {
            (Some(true), _) => Casa::Si,
            // De una película se nombra a quien la dirige, y se ha podido decir quién sale en ella.
            (Some(false), Some(true)) if de_ver => Casa::Si,
            (Some(false), None) if de_ver => Casa::NoConsta,
            (Some(false), _) => Casa::No,
            // El año de un disco o de un libro puede ser el de su edición.
            (None, Some(si)) if si || de_ver || self.autor.is_none() => {
                if si {
                    Casa::Si
                } else {
                    Casa::No
                }
            }
            (None, _) => Casa::NoConsta,
        }
    }
}

impl Ficha {
    /// Lo mismo, solo con lo que es de la obra que se pide. Si no consta que nada lo sea, no queda nada que contar: el nombre
    /// sí, que es lo que se ha buscado.
    #[must_use]
    pub fn de_la_pedida(&self, p: &Pedida) -> Self {
        let mut ficha = self.sin_quien_no_es(p);
        let nombres = ficha.sus_nombres();
        let mut casan: Vec<(Lectura, Casa)> = std::mem::take(&mut ficha.lecturas)
            .into_iter()
            .map(|l| {
                let casa = p.casa(&l);
                (l, casa)
            })
            .filter(|(_, c)| *c != Casa::No)
            .collect();
        if p.distingue() && ficha.quien.is_none() {
            let consta = casan.iter().any(|(_, c)| *c == Casa::Si);
            let iguales = casan.iter().filter(|(l, _)| l.se_llama(&nombres)).count();
            // Sin nada que lo confirme solo vale si no hay otra que se llame igual. De un disco o de un libro tiene que constar
            // su autor, si se ha dicho; de una película se ha podido decir quién sale en ella.
            casan.retain(|(l, c)| {
                let de_ver = matches!(l.tipo, Tipo::Pelicula | Tipo::Serie | Tipo::Saga);
                let vale = de_ver || p.su_autor().is_none();
                *c == Casa::Si || !consta && vale && iguales < 2
            });
        }
        ficha.lecturas = casan.into_iter().map(|(l, _)| l).collect();
        let de_ver = |c: Category| matches!(c, Category::Movies | Category::Tv | Category::Anime);
        let otra_serie = ficha.serie.as_ref().is_some_and(|s| {
            let antes = |a: &u16| s.estreno.is_some_and(|e| *a + 1 < e);
            p.clase.is_some_and(|c| !de_ver(c)) || !p.años.is_empty() && p.años.iter().all(antes)
        });
        if otra_serie {
            ficha.serie = None;
        }
        ficha
    }

    /// Sin la persona, y sin sus obras, si se ha dicho de quién es lo que se pide y es de otra.
    #[must_use]
    pub fn sin_quien_no_es(&self, p: &Pedida) -> Self {
        let mut ficha = self.clone();
        let es_otra = ficha
            .quien
            .as_ref()
            .is_some_and(|q| p.es_suyo(&nombre_llano(&q.nombre)) == Some(false));
        if es_otra {
            (ficha.quien, ficha.obras) = (None, Vec::new());
        }
        ficha
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::entera::Familia;
    use crate::fichas::{Obra, Quien};

    fn ficha(nombre: &str, lecturas: &[(Tipo, &str)]) -> Ficha {
        Ficha {
            nombre: nombre.to_owned(),
            lecturas: lecturas
                .iter()
                .enumerate()
                .map(|(i, (tipo, dato))| Lectura {
                    id: format!("Q{i}"),
                    tipo: *tipo,
                    nombre: nombre.to_owned(),
                    dato: (*dato).to_owned(),
                    tambien: None,
                })
                .collect(),
            ..Ficha::default()
        }
    }

    fn pedida(clase: Option<Category>, autor: &str, años: &[u16]) -> Pedida {
        Pedida {
            clase,
            autor: (!autor.is_empty()).then(|| autor.to_owned()),
            años: años.to_vec(),
        }
    }

    /// Lo que contestó Wikidata el 28-12-2026.
    fn kind_of_blue() -> Ficha {
        let de_otro = "Libro de Juan Carlos Garay Acevedo (autor) publicado en 2024";
        let mut f = ficha(
            "Kind of Blue",
            &[
                (Tipo::Disco, "álbum de Miles Davis"),
                (Tipo::Artista, "band that plays pop rock"),
                (Tipo::Disco, "álbum de TQ"),
                (Tipo::Libro, de_otro),
                (Tipo::Libro, &format!("{de_otro} Digital")),
                (Tipo::Otra, "episodio de Once and Again"),
            ],
        );
        f.quien = Some(Quien {
            tipo: Tipo::Artista,
            nombre: "Kind of Blue".to_owned(),
            url: "https://musicbrainz.org/artist/x".to_owned(),
        });
        f.obras = vec![Obra::nueva(
            "mb:1".to_owned(),
            "Otro disco",
            &[],
            None,
            crate::entera::Clase::Discos,
        )];
        f
    }

    #[test]
    fn el_disco_de_miles_davis_no_es_un_grupo_ni_un_libro_de_otro() {
        for autor in ["Miles Davis", "miles davis", "Davis"] {
            let f = kind_of_blue().de_la_pedida(&pedida(Some(Category::Music), autor, &[]));
            assert!(f.quien.is_none() && f.obras.is_empty(), "{autor}");
            assert_eq!(f.que_es(Familia::Artista, None), "Álbum de Miles Davis");
            assert!(f.otras_lecturas(Familia::Artista).is_empty(), "{autor}");
        }
        // Sin decir la clase, el autor basta.
        let f = kind_of_blue().de_la_pedida(&pedida(None, "Miles Davis", &[]));
        assert_eq!(f.que_es(Familia::Artista, None), "Álbum de Miles Davis");
        // De quien no hizo ninguno, no se cuenta nada.
        let f = kind_of_blue().de_la_pedida(&pedida(Some(Category::Music), "Nina Simone", &[]));
        assert_eq!(f.que_es(Familia::Artista, None), "");
        assert_eq!(f.nombre, "Kind of Blue");
    }

    /// Un libro, un disco y una película con el mismo título.
    #[test]
    fn de_las_que_se_llaman_igual_solo_sale_la_que_se_pide() {
        let tommy = ficha(
            "Tommy",
            &[
                (Tipo::Disco, "álbum de The Who"),
                (Tipo::Pelicula, "película de 1975 dirigida por Ken Russell"),
                (Tipo::Libro, "novela de Ana Rios"),
                (Tipo::Pelicula, "película de 2015 dirigida por Tarik Saleh"),
            ],
        );
        let musica = Some(Category::Music);
        let cine = Some(Category::Movies);
        for (clase, autor, años, familia, dicho) in [
            (musica, "", vec![], Familia::Artista, "Álbum de The Who"),
            (
                musica,
                "the who",
                vec![],
                Familia::Artista,
                "Álbum de The Who",
            ),
            (musica, "Elton John", vec![], Familia::Artista, ""),
            (
                cine,
                "",
                vec![1975],
                Familia::Cine,
                "Película de 1975 dirigida por Ken Russell",
            ),
            (
                cine,
                "Tarik Saleh",
                vec![],
                Familia::Cine,
                "Película de 2015 dirigida por Tarik Saleh",
            ),
            // Quien sale en ella no la dirige, y hay dos: no se elige.
            (cine, "Ann-Margret", vec![], Familia::Cine, ""),
            (cine, "", vec![1931], Familia::Cine, ""),
            (
                Some(Category::Libros),
                "ana rios",
                vec![],
                Familia::Libro,
                "Novela de Ana Rios",
            ),
            (Some(Category::Libros), "Galdós", vec![], Familia::Libro, ""),
        ] {
            let f = tommy.de_la_pedida(&pedida(clase, autor, &años));
            assert_eq!(f.que_es(familia, None), dicho, "{clase:?} {autor} {años:?}");
            if !autor.is_empty() || !años.is_empty() {
                assert!(f.otras_lecturas(familia).is_empty(), "{autor} {años:?}");
            }
        }
        // Sin saber nada, se sigue diciendo qué otras hay.
        let f = tommy.de_la_pedida(&Pedida::default());
        assert_eq!(f, tommy);
    }

    #[test]
    fn quien_sale_en_una_pelicula_no_la_descarta_si_no_hay_otra() {
        let una = ficha(
            "La fiera de mi niña",
            &[(Tipo::Pelicula, "película de 1938 dirigida por Howard Hawks")],
        );
        let f = una.de_la_pedida(&pedida(None, "Cary Grant", &[]));
        assert_eq!(f.lecturas.len(), 1);
    }

    #[test]
    fn un_autor_escrito_en_chino_no_niega_nada() {
        let f = kind_of_blue().de_la_pedida(&pedida(Some(Category::Music), "迈尔斯·戴维斯", &[]));
        assert_eq!(f.lecturas.first().map(|l| l.id.as_str()), Some("Q0"));
    }

    #[test]
    fn se_sabe_a_quien_nombra_y_si_es_el_mismo() {
        for (dato, quien) in [
            ("álbum de Miles Davis", "miles davis"),
            ("1959 song by Nina Simone", "nina simone"),
            ("novela de Miguel de Cervantes", "miguel de cervantes"),
            ("película de 1984 dirigida por David Lynch", "david lynch"),
            ("álbum de la banda británica The Who", "the who"),
            ("álbum de Michael Jackson de 1982", "michael jackson"),
            ("novela de 1965 de Frank Herbert", "frank herbert"),
            ("1969 UK LP by The Beatles; Apple Records", "the beatles"),
            ("videojuego de 1983", ""),
            ("Libro de Juan Rios (autor) publicado en 2024", "juan rios"),
            ("serie de televisión estadounidense", ""),
            ("band that plays pop rock", ""),
        ] {
            assert_eq!(a_quien_nombra(dato).join(" "), quien, "{dato}");
        }
        let mismo = |a: &str, b: &str| es_el_mismo(&nombre_llano(a), &nombre_llano(b));
        assert!(mismo("Cervantes", "Miguel de Cervantes Saavedra"));
        assert!(mismo("J. R. R. Tolkien", "John Ronald Reuel Tolkien"));
        assert!(!mismo("Juan García", "Ana García"));
        assert!(!mismo("TQ", "Miles Davis"));
    }
}
