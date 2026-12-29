//! Lo que una web deja hacer a los programas (`robots.txt`, RFC 9309).

/// Lo que se lee como mucho: lo que manda la norma.
pub const TOPE: usize = 500 * 1024;

/// Las normas que nos tocan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Normas {
    /// Si deja, y el principio de la ruta al que se refiere.
    reglas: Vec<(bool, String)>,
    /// Segundos entre una pregunta y otra, si los pide.
    pub pausa: Option<u32>,
}

impl Normas {
    /// Lo que se hace si no se han podido leer porque su servidor falla: no se entra.
    #[must_use]
    pub fn cerradas() -> Self {
        Self {
            reglas: vec![(false, "/".to_owned())],
            pausa: None,
        }
    }

    /// Lee las del grupo que nombra a `agente` y, si no lo hay, las de todos.
    #[must_use]
    pub fn leer(texto: &str, agente: &str) -> Self {
        let agente = agente.to_ascii_lowercase();
        let (mut suyas, mut de_todos): (Option<Self>, Self) = (None, Self::default());
        // A quién se refiere el grupo que se está leyendo, y si ya ha empezado con las reglas.
        let (mut a_mi, mut a_todos, mut con_reglas) = (false, false, false);
        for linea in texto.trim_start_matches('\u{feff}').lines() {
            let linea = linea.split('#').next().unwrap_or_default();
            let Some((clave, valor)) = linea.split_once(':') else {
                continue;
            };
            let valor = valor.trim();
            let clave = clave.trim().to_ascii_lowercase();
            if clave == "user-agent" {
                if std::mem::take(&mut con_reglas) {
                    (a_mi, a_todos) = (false, false);
                }
                let nombre = valor.to_ascii_lowercase();
                a_todos |= nombre == "*";
                if !nombre.is_empty() && nombre != "*" && agente.contains(&nombre) {
                    a_mi = true;
                    suyas.get_or_insert_default();
                }
                continue;
            }
            con_reglas = true;
            let apuntar = |n: &mut Self| match clave.as_str() {
                "allow" | "disallow" if !valor.is_empty() => {
                    n.reglas.push((clave == "allow", valor.to_owned()));
                }
                "crawl-delay" => {
                    n.pausa = valor
                        .parse::<f32>()
                        .ok()
                        .filter(|s| *s > 0.0)
                        .map(|s| s.ceil() as u32);
                }
                _ => {}
            };
            if a_mi && let Some(n) = &mut suyas {
                apuntar(n);
            }
            if a_todos {
                apuntar(&mut de_todos);
            }
        }
        suyas.unwrap_or(de_todos)
    }

    /// ¿Deja pedir esta ruta, con su consulta? Manda la regla más larga y, a igualdad, la que deja.
    #[must_use]
    pub fn deja(&self, ruta: &str) -> bool {
        self.reglas
            .iter()
            .filter(|(_, patron)| casa(patron, ruta))
            .max_by_key(|(deja, patron)| (patron.len(), *deja))
            .is_none_or(|(deja, _)| *deja)
    }
}

/// `*` es cualquier cosa y `$` al final, el final. Sin retroceder más de lo que mide: lo escribe cualquiera.
fn casa(patron: &str, ruta: &str) -> bool {
    let (patron, hasta_el_final) = match patron.strip_suffix('$') {
        Some(p) => (p, true),
        None => (patron, false),
    };
    let mut trozos = patron.split('*');
    let primero = trozos.next().unwrap_or_default();
    let Some(mut resto) = ruta.strip_prefix(primero) else {
        return false;
    };
    let mut trozos = trozos.peekable();
    if trozos.peek().is_none() {
        return !hasta_el_final || resto.is_empty();
    }
    while let Some(trozo) = trozos.next() {
        if trozos.peek().is_none() && hasta_el_final {
            return resto.ends_with(trozo);
        }
        let Some(i) = resto.find(trozo) else {
            return false;
        };
        resto = &resto[i + trozo.len()..];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manda_la_regla_mas_larga_y_su_propio_grupo() {
        let texto = "# hola\nUser-agent: otro\nDisallow: /\n\nUser-agent: *\nDisallow: /buscar\nAllow: /buscar/libre\nDisallow: /*?q=*&privado\nDisallow: /*.php$\nCrawl-delay: 2.5\n";
        let n = Normas::leer(texto, "Undaload/1.0 (desktop application)");
        assert_eq!(n.pausa, Some(3));
        for (ruta, deja) in [
            ("/", true),
            ("/buscar?q=a", false),
            ("/buscar/libre?q=a", true),
            ("/x?q=a&privado=1", false),
            ("/x?q=a", true),
            ("/a.php", false),
            ("/a.php?x=1", true),
        ] {
            assert_eq!(n.deja(ruta), deja, "{ruta}");
        }
        let mio = format!("{texto}\nUser-agent: undaload\nUser-agent: x\nDisallow: /solo-yo\n");
        let n = Normas::leer(&mio, "Undaload/1.0");
        assert!(
            n.deja("/buscar?q=a") && !n.deja("/solo-yo/1"),
            "las de todos ya no cuentan"
        );
        assert!(Normas::leer("", "x").deja("/lo/que/sea"));
        assert!(Normas::leer("User-agent: *\nDisallow:\n", "x").deja("/a"));
        assert!(!Normas::cerradas().deja("/a"));
    }

    #[test]
    fn un_patron_con_mala_idea_no_cuelga() {
        let patron = format!("/{}$", "*a".repeat(5_000));
        assert!(!casa(&patron, &format!("/{}b", "a".repeat(4_000))));
    }
}
