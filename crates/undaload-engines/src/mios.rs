//! Seguir en otro Mac de la persona por donde se iba: qué se dicen los dos y cuál de los puntos vale.
//!
//! Cada Mac cuenta solo lo suyo, y lo que le llega de otro lo guarda aparte, sin pisar lo de aquí. Al abrir algo se
//! miran todos y se elige. No se mira el reloj, que puede ir mal: cada punto dice cuáles conocía quien lo apuntó.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Fichas en un solo envío.
pub const POR_ENVIO: usize = 500;
/// Letras de cualquier texto que venga de otro.
const MAX_TEXTO: usize = 2_048;
/// Otros aparatos que puede nombrar un punto: nadie tiene más Mac.
const MAX_APARATOS: usize = 32;
/// Una semana seguida: nada dura más.
const MAX_SEGUNDOS: f64 = 604_800.0;

/// Lo que la persona ha hecho a propósito: manda sobre ir más adelante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AProposito {
    /// Se acabó.
    Acabado,
    /// Se ha vuelto a empezar.
    Empezado,
}

/// Dónde se está.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sitio {
    /// En un vídeo o en algo que se oye.
    Segundo(f64),
    /// En algo que se lee: por qué parte, de cuántas, y el sitio exacto como lo escribe su visor.
    Leido { parte: u32, de: u32, donde: String },
}

/// Con qué se sabe que es el mismo archivo aunque se llame de otra manera.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Archivo {
    pub tamano: u64,
    /// La de [`crate::ajuste::huella`].
    pub huella: String,
    pub duracion: Option<f64>,
}

/// Por dónde iba una cosa en un Mac.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Punto {
    /// El que hace en su Mac. Siempre sube.
    pub numero: u64,
    /// La obra, sin ninguna ruta.
    pub obra: String,
    /// Qué episodio es, para compararlo con otro de la misma obra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parte: Option<String>,
    pub sitio: Sitio,
    #[serde(default)]
    pub archivo: Archivo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a_proposito: Option<AProposito>,
    /// El último de cada uno de los otros que se conocía al apuntar este.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sabe: BTreeMap<String, u64>,
}

/// Lo que un Mac cuenta a otro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ficha {
    Va(Punto),
    /// De esa obra ya no se cuenta nada: olvídala.
    Olvida {
        numero: u64,
        obra: String,
    },
}

impl Ficha {
    #[must_use]
    pub fn numero(&self) -> u64 {
        match self {
            Self::Va(p) => p.numero,
            Self::Olvida { numero, .. } => *numero,
        }
    }

    #[must_use]
    pub fn obra(&self) -> &str {
        match self {
            Self::Va(p) => &p.obra,
            Self::Olvida { obra, .. } => obra,
        }
    }

    /// ¿Se puede guardar? Viene de otro: lo que no tenga sentido se tira.
    #[must_use]
    pub fn vale(&self) -> bool {
        let texto = |t: &str| t.len() <= MAX_TEXTO && !t.contains(|c: char| c.is_control());
        // Una clave con una ruta dentro diría cómo tiene ordenado su disco, y aquí no sirve.
        let ruta = |o: &str| {
            let sueltos = o.split("://");
            sueltos
                .into_iter()
                .any(|t| t.starts_with('/') || t.contains(":/"))
        };
        let obra = |o: &str| !o.is_empty() && texto(o) && !ruta(o);
        let dura = |s: f64| s.is_finite() && (0.0..=MAX_SEGUNDOS).contains(&s);
        match self {
            Self::Olvida { numero, obra: o } => *numero > 0 && obra(o),
            Self::Va(p) => {
                p.numero > 0
                    && obra(&p.obra)
                    && p.parte.as_deref().is_none_or(texto)
                    && match &p.sitio {
                        Sitio::Segundo(s) => dura(*s),
                        Sitio::Leido { parte, de, donde } => parte <= de && texto(donde),
                    }
                    && p.archivo.huella.len() <= 64
                    && texto(&p.archivo.huella)
                    && p.archivo.duracion.is_none_or(dura)
                    && p.sabe.len() <= MAX_APARATOS
                    && p.sabe.keys().all(|a| a.len() <= 128 && texto(a))
            }
        }
    }
}

/// El punto que vale y, si otro iba por su cuenta, a cuál se puede volver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eleccion<'a> {
    /// De qué aparato es.
    pub de: &'a str,
    pub punto: &'a Punto,
    pub volver: Option<(&'a str, &'a Punto)>,
}

/// ¿Quien apuntó `este` conocía ya `otro`?
fn conocia(este: (&str, &Punto), otro: (&str, &Punto)) -> bool {
    if este.0 == otro.0 {
        return este.1.numero > otro.1.numero;
    }
    este.1.sabe.get(otro.0).is_some_and(|n| *n >= otro.1.numero)
}

/// Cuál vale de los que hay de una obra, cada uno con su aparato. Los dos Mac eligen el mismo, lo miren en el orden que
/// lo miren. `partes` compara dos episodios; de dos que no se puedan comparar, da igual cuál.
#[must_use]
pub fn elegir<'a>(
    hay: &[(&'a str, &'a Punto)],
    partes: impl Fn(&str, &str) -> std::cmp::Ordering,
) -> Option<Eleccion<'a>> {
    use std::cmp::Ordering;
    // Lo que otro ya conocía cuando apuntó lo suyo es de antes, aunque vaya más adelante: se ha vuelto atrás queriendo.
    let mut quedan: Vec<_> = hay
        .iter()
        .copied()
        .filter(|a| !hay.iter().any(|b| conocia(*b, *a)))
        .collect();
    let empezado = |p: &Punto| p.a_proposito == Some(AProposito::Empezado);
    let acabado = |p: &Punto| p.a_proposito == Some(AProposito::Acabado);
    let avance = |p: &Punto| match &p.sitio {
        Sitio::Segundo(s) => *s,
        Sitio::Leido { parte, .. } => f64::from(*parte),
    };
    quedan.sort_by(|(da, a), (db, b)| {
        let parte = match (&a.parte, &b.parte) {
            (Some(a), Some(b)) => partes(a, b),
            _ => Ordering::Equal,
        };
        // Volver a empezar manda sobre todo, y haberlo acabado, sobre el mismo episodio a medias.
        empezado(a)
            .cmp(&empezado(b))
            .then(parte)
            .then(acabado(a).cmp(&acabado(b)))
            .then(avance(a).total_cmp(&avance(b)))
            .then(da.cmp(db))
    });
    let (de, punto) = quedan.pop()?;
    let volver = quedan
        .pop()
        .filter(|(_, p)| (&p.parte, &p.sitio) != (&punto.parte, &punto.sitio));
    Some(Eleccion { de, punto, volver })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn punto(numero: u64, parte: &str, segundo: f64) -> Punto {
        Punto {
            numero,
            obra: "serie:silo".into(),
            parte: Some(parte.into()),
            sitio: Sitio::Segundo(segundo),
            archivo: Archivo::default(),
            a_proposito: None,
            sabe: BTreeMap::new(),
        }
    }

    fn sabiendo(p: Punto, de: &str, numero: u64) -> Punto {
        let mut p = p;
        p.sabe.insert(de.into(), numero);
        p
    }

    /// Los dos Mac, cada uno con el suyo primero, tienen que elegir lo mismo. Da de cuál es y a cuál se puede volver.
    fn entre<'a>(a: &'a Punto, b: &'a Punto) -> (&'a str, Option<&'a str>) {
        let en = |hay: &[(&'a str, &'a Punto)]| {
            let e = elegir(hay, Ord::cmp).expect("hay alguno");
            (e.de, e.volver.map(|(de, _)| de))
        };
        let uno = en(&[("a", a), ("b", b)]);
        assert_eq!(uno, en(&[("b", b), ("a", a)]), "eligen lo mismo");
        uno
    }

    #[test]
    fn si_ninguno_sabia_del_otro_gana_el_que_va_mas_adelante_y_se_puede_volver() {
        assert_eq!(
            entre(&punto(1, "1.03", 750.0), &punto(9, "1.03", 1_900.0)),
            ("b", Some("a"))
        );
        // Un episodio posterior va más adelante aunque esté en su principio.
        assert_eq!(
            entre(&punto(1, "1.04", 40.0), &punto(9, "1.03", 1_900.0)),
            ("a", Some("b"))
        );
        assert_eq!(
            entre(&punto(1, "1.03", 750.0), &punto(9, "1.03", 750.0)).1,
            None,
            "al mismo sitio no hay que volver"
        );
    }

    #[test]
    fn quien_sabia_del_otro_manda_aunque_vaya_hacia_atras() {
        let lejos = punto(9, "1.03", 1_900.0);
        let atras = sabiendo(punto(2, "1.03", 60.0), "b", 9);
        assert_eq!(entre(&atras, &lejos), ("a", None));
        // Pero solo del que conocía: el siguiente del otro ya es por su cuenta.
        let mas = punto(10, "1.03", 2_000.0);
        assert_eq!(entre(&atras, &mas), ("b", Some("a")));
    }

    #[test]
    fn lo_hecho_a_proposito_manda_sobre_ir_mas_adelante() {
        let con = |p: Punto, que| Punto {
            a_proposito: Some(que),
            ..p
        };
        let lejos = punto(9, "1.03", 2_500.0);
        let empezado = con(punto(1, "1.03", 45.0), AProposito::Empezado);
        assert_eq!(entre(&empezado, &lejos), ("a", Some("b")));
        // Los créditos no se vieron: va por detrás en segundos, y está acabado.
        let acabado = con(punto(1, "1.03", 2_400.0), AProposito::Acabado);
        assert_eq!(entre(&acabado, &lejos), ("a", Some("b")));
        // Haber acabado un episodio no hace volver a él a quien va por el siguiente.
        assert_eq!(entre(&acabado, &punto(9, "1.04", 90.0)), ("b", Some("a")));
        assert_eq!(
            entre(&acabado, &con(punto(9, "1.03", 10.0), AProposito::Empezado)).0,
            "b"
        );
    }

    #[test]
    fn con_tres_mac_no_vuelve_lo_que_ya_se_habia_dejado_atras() {
        let a = punto(5, "1.02", 100.0);
        let b = sabiendo(punto(3, "1.03", 100.0), "a", 5);
        let c = sabiendo(punto(7, "1.01", 100.0), "b", 2);
        let e = elegir(&[("a", &a), ("b", &b), ("c", &c)], Ord::cmp).expect("hay");
        assert_eq!((e.de, e.volver.map(|v| v.0)), ("b", Some("c")));
        assert!(elegir(&[], Ord::cmp).is_none());
    }

    #[test]
    fn lo_que_no_tiene_sentido_no_se_guarda() {
        let vale = |p: Punto| Ficha::Va(p).vale();
        let bueno = punto(1, "1.03", 750.0);
        assert!(vale(bueno.clone()));
        let con = |cambia: fn(&mut Punto)| {
            let mut p = bueno.clone();
            cambia(&mut p);
            p
        };
        for malo in [
            con(|p| p.numero = 0),
            con(|p| p.obra.clear()),
            con(|p| p.obra = "archivo:/Users/ana/x.mkv".into()),
            con(|p| p.obra = "a\nb".into()),
            con(|p| p.obra = "a".repeat(3_000)),
            con(|p| p.sitio = Sitio::Segundo(f64::NAN)),
            con(|p| p.sitio = Sitio::Segundo(-1.0)),
            con(|p| p.sitio = Sitio::Segundo(1e12)),
            con(|p| p.archivo.duracion = Some(f64::INFINITY)),
            con(|p| p.archivo.huella = "f".repeat(65)),
            con(|p| {
                p.sitio = Sitio::Leido {
                    parte: 9,
                    de: 3,
                    donde: String::new(),
                };
            }),
            con(|p| p.sabe = (0..40).map(|n| (n.to_string(), 1)).collect()),
        ] {
            assert!(!vale(malo.clone()), "{malo:?}");
        }
        let olvida = |obra: &str| Ficha::Olvida {
            numero: 1,
            obra: obra.into(),
        };
        assert!(olvida("serie:silo").vale() && !olvida("/Users/ana").vale());
        // La de un episodio de un pódcast es la dirección de su web, que no es un sitio de su disco.
        assert!(olvida("linea:episodio:https://ejemplo.org/a/b.mp3").vale());
        assert!(!olvida("linea:file:///Users/ana/x.mp3").vale());
    }

    #[test]
    fn se_escribe_y_se_lee_igual_y_lo_que_no_conoce_no_estorba() {
        let f = Ficha::Va(sabiendo(punto(4, "1.03", 750.5), "b", 9));
        let texto = serde_json::to_string(&f).expect("escribe");
        assert_eq!(serde_json::from_str::<Ficha>(&texto).expect("lee"), f);
        let de_otra = texto.replacen("\"numero\"", "\"nuevo\":[1],\"numero\"", 1);
        assert_eq!(serde_json::from_str::<Ficha>(&de_otra).expect("lee"), f);
    }
}
