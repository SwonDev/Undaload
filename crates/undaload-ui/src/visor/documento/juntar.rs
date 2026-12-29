//! Los apuntes de un mismo archivo en dos Macs, juntos. Lo de aquí se queda como está y se añade lo que falta; donde los
//! dos subrayan lo mismo, queda uno que coge lo de los dos, con el color de aquí y las dos notas.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::apuntes::{Apuntes, Subrayado};
use super::papel::Notas;

/// Con qué se guarda. Nada, si no añade nada, o si uno de los dos lo escribió otra versión y no se entiende.
pub(crate) fn juntar(aqui: Option<&str>, alli: &str) -> Option<String> {
    // Los de un PDF se distinguen por sus marcas.
    if es_de_papel(alli) {
        con(aqui, alli, notas)
    } else {
        con(aqui, alli, apuntes)
    }
}

/// De qué archivo dicen que son: su título y dónde estaba. Para saber si se pueden enseñar.
pub(crate) fn de_que_son(datos: &str) -> Vec<String> {
    let Ok(Value::Object(todo)) = serde_json::from_str(datos) else {
        return Vec::new();
    };
    ["titulo", "ruta"]
        .iter()
        .filter_map(|campo| Some(todo.get(*campo)?.as_str()?.to_owned()))
        .collect()
}

fn es_de_papel(datos: &str) -> bool {
    serde_json::from_str::<Value>(datos).is_ok_and(|v| v.get("marcas").is_some())
}

fn con<T>(aqui: Option<&str>, alli: &str, sumar: fn(&mut T, T)) -> Option<String>
where
    T: Clone + PartialEq + DeserializeOwned + serde::Serialize,
{
    let suyos: T = serde_json::from_str(alli).ok()?;
    let Some(aqui) = aqui else {
        return Some(alli.to_owned());
    };
    let mios: T = serde_json::from_str(aqui).ok()?;
    let mut juntos = mios.clone();
    sumar(&mut juntos, suyos);
    (juntos != mios)
        .then(|| serde_json::to_string(&juntos).ok())
        .flatten()
}

fn nota(aqui: &mut String, alli: &str) {
    // Que sus letras salgan dentro de otra palabra no es que ya esté: «no», en «notable».
    if alli.is_empty() || format!("\n{aqui}\n").contains(&format!("\n{alli}\n")) {
        return;
    }
    if !aqui.is_empty() {
        aqui.push('\n');
    }
    aqui.push_str(alli);
}

fn es_el_mismo(a: &Subrayado, b: &Subrayado) -> bool {
    a.vino.is_some() && a.vino == b.vino
        || a.de < b.a && b.de < a.a
        || (a.de, a.a, &a.dice) == (b.de, b.a, &b.dice)
}

/// Lo que dicen dos trozos que se pisan, si se puede saber sin el libro: cuando uno coge al otro, o cuando lo que
/// sobresale es del mismo párrafo.
fn dicen_los_dos(a: &Subrayado, b: &Subrayado) -> Option<String> {
    let (uno, otro) = if a.de <= b.de { (a, b) } else { (b, a) };
    if otro.a <= uno.a {
        return Some(uno.dice.clone());
    }
    if (uno.a.capitulo, uno.a.bloque) != (otro.a.capitulo, otro.a.bloque) {
        return None;
    }
    let sobra = (otro.a.byte - uno.a.byte) as usize;
    let sobra = otro.dice.get(otro.dice.len().checked_sub(sobra)?..)?;
    Some(format!("{}{sobra}", uno.dice))
}

/// Suma a uno lo que tiene otro que es el mismo. Nada, si no se puede saber qué dirían juntos.
fn sumar(mut suma: Subrayado, y: &Subrayado) -> Option<Subrayado> {
    let antes = suma.clone();
    if suma.de < y.a && y.de < suma.a {
        if !(suma.de <= y.de && y.a <= suma.a) {
            suma.dice = dicen_los_dos(&suma, y)?;
            (suma.de, suma.a) = (suma.de.min(y.de), suma.a.max(y.a));
            // Al abrir el libro se vuelve a mirar qué tiene a los lados.
            suma.alrededor = None;
        }
    } else if !es_el_mismo(&suma, y) {
        return None;
    }
    nota(&mut suma.nota, &y.nota);
    if suma != antes && suma.vino != y.vino {
        // Junto a uno propio, ya no es solo lo que se trajo.
        suma.vino = None;
    }
    Some(suma)
}

/// Pone un subrayado donde le toca. Si pisa a otros, son uno solo.
fn poner(aqui: &mut Apuntes, x: Subrayado) {
    let (mut pisa, mut resto): (Vec<_>, Vec<_>) = std::mem::take(&mut aqui.subrayados)
        .into_iter()
        .partition(|y| es_el_mismo(y, &x));
    let suma = pisa.split_first().map(|(primero, otros)| {
        let con_el = sumar(primero.clone(), &x)?;
        otros.iter().try_fold(con_el, sumar)
    });
    match suma {
        None => resto.push(x),
        Some(Some(suma)) => resto.push(suma),
        Some(None) => {
            // Se queda el de aquí, y el otro, con los que no tienen sitio.
            resto.append(&mut pisa);
            match aqui.sueltos.iter_mut().find(|y| y.dice == x.dice) {
                Some(y) => nota(&mut y.nota, &x.nota),
                None => aqui.sueltos.push(x),
            }
        }
    }
    resto.sort_by_key(|y| y.de);
    aqui.subrayados = resto;
}

fn apuntes(aqui: &mut Apuntes, alli: Apuntes) {
    for x in alli.senales {
        if !aqui.senales.iter().any(|y| y.sitio == x.sitio) {
            aqui.senales.push(x);
        }
    }
    aqui.senales.sort_by_key(|x| x.sitio);
    for x in alli.subrayados {
        poner(aqui, x);
    }
    for x in alli.sueltos {
        let mut puestos = aqui.subrayados.iter_mut().chain(&mut aqui.sueltos);
        match puestos.find(|y| y.dice == x.dice) {
            Some(y) => nota(&mut y.nota, &x.nota),
            None => aqui.sueltos.push(x),
        }
    }
    aqui.traidos |= alli.traidos;
    aqui.obra = aqui.obra.take().or(alli.obra);
    aqui.titulo = aqui.titulo.take().or(alli.titulo);
    aqui.autor = aqui.autor.take().or(alli.autor);
    aqui.ruta = aqui.ruta.take().or(alli.ruta);
    aqui.parte = aqui.parte.or(alli.parte);
}

fn notas(aqui: &mut Notas, alli: Notas) {
    for x in alli.marcas {
        let mismo = |y: &&mut super::papel::Anotado| {
            (y.pagina, y.de, y.a, y.como) == (x.pagina, x.de, x.a, x.como)
        };
        match aqui.marcas.iter_mut().find(mismo) {
            Some(y) => nota(&mut y.nota, &x.nota),
            None => aqui.marcas.push(x),
        }
    }
    super::papel::formulario::juntar(&mut aqui.rellenos, alli.rellenos);
    aqui.senales.extend(alli.senales);
    // Se buscan por mitades.
    aqui.senales.sort_unstable();
    aqui.senales.dedup();
    aqui.titulo = aqui.titulo.take().or(alli.titulo);
    aqui.ruta = aqui.ruta.take().or(alli.ruta);
}

#[cfg(test)]
mod tests {
    use undaload_engines::taller::lectura::Sitio;

    use super::*;
    use crate::visor::documento::apuntes::{Rotulador, Senal};
    use crate::visor::documento::papel::{Anotado, Como};

    fn sitio(byte: u32) -> Sitio {
        Sitio {
            byte,
            ..Sitio::default()
        }
    }

    fn subrayado(de: u32, a: u32, dice: &str, nota: &str) -> Subrayado {
        Subrayado {
            de: sitio(de),
            a: sitio(a),
            color: Rotulador::Sol,
            dice: dice.into(),
            nota: nota.into(),
            cuando: 1,
            alrededor: None,
            vino: None,
        }
    }

    fn escrito(x: &impl serde::Serialize) -> String {
        serde_json::to_string(x).expect("json")
    }

    #[test]
    fn un_libro_subrayado_en_dos_macs_queda_con_lo_de_los_dos() {
        let senal = |byte| Senal {
            sitio: sitio(byte),
            dice: "a".into(),
            cuando: 1,
            alrededor: None,
        };
        let aqui = Apuntes {
            senales: vec![senal(9)],
            subrayados: vec![
                subrayado(0, 5, "uno y", "mía"),
                subrayado(20, 24, "tres", ""),
            ],
            ..Apuntes::default()
        };
        let alli = Apuntes {
            senales: vec![senal(3), senal(9)],
            subrayados: vec![
                subrayado(4, 10, "y pico", "suya"),
                subrayado(12, 15, "dos", ""),
            ],
            titulo: Some("Los pazos".into()),
            ..Apuntes::default()
        };
        let una = juntar(Some(&escrito(&aqui)), &escrito(&alli)).expect("añade");
        let junto: Apuntes = serde_json::from_str(&una).expect("json");
        let dicen: Vec<(&str, &str)> = junto
            .subrayados
            .iter()
            .map(|s| (s.dice.as_str(), s.nota.as_str()))
            .collect();
        // Antes se quedaba en «uno y»: lo que solo estaba subrayado en el otro Mac se perdía.
        assert_eq!(
            dicen,
            [("uno y pico", "mía\nsuya"), ("dos", ""), ("tres", "")]
        );
        assert_eq!(junto.subrayados[0].a, sitio(10));
        let senales: Vec<u32> = junto.senales.iter().map(|x| x.sitio.byte).collect();
        assert_eq!(senales, [3, 9]);
        assert_eq!(junto.titulo.as_deref(), Some("Los pazos"));
        // Otra vez no cambia nada.
        assert_eq!(juntar(Some(&una), &escrito(&alli)), None);
        // Si aquí no hay, van tal cual.
        let solos = escrito(&alli);
        assert_eq!(juntar(None, &solos).as_deref(), Some(solos.as_str()));
    }

    /// Un párrafo entero allí, y dos palabras suyas aquí; una nota cuyas letras salen dentro de otra; y uno que acaba en
    /// otro párrafo, que sin el libro no se puede juntar.
    #[test]
    fn al_juntar_no_se_recorta_ni_se_calla_nada() {
        let de = |subrayados| Apuntes {
            subrayados,
            ..Apuntes::default()
        };
        let mut lejos = subrayado(18, 4, "tres\ny más", "lejos");
        lejos.a.bloque = 1;
        let aqui = de(vec![
            subrayado(0, 3, "uno", "notable"),
            subrayado(6, 9, "dos", "otra"),
            subrayado(16, 20, "tres", ""),
        ]);
        let alli = de(vec![subrayado(0, 14, "uno y dos y ya", "no"), lejos]);
        let una = juntar(Some(&escrito(&aqui)), &escrito(&alli)).expect("añade");
        let junto: Apuntes = serde_json::from_str(&una).expect("json");
        let dicen = |de: &[Subrayado]| -> Vec<(String, String)> {
            de.iter()
                .map(|s| (s.dice.clone(), s.nota.clone()))
                .collect()
        };
        let par = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            dicen(&junto.subrayados),
            [par("uno y dos y ya", "notable\nno\notra"), par("tres", "")]
        );
        assert_eq!(dicen(&junto.sueltos), [par("tres\ny más", "lejos")]);
        assert_eq!(juntar(Some(&una), &escrito(&alli)), None);
    }

    #[test]
    fn un_pdf_marcado_en_dos_macs_tambien() {
        let marca = |pagina, nota: &str| Anotado {
            pagina,
            de: 1,
            a: 4,
            cajas: Vec::new(),
            como: Como::Resaltar,
            color: Rotulador::Agua,
            dice: "x".into(),
            nota: nota.into(),
        };
        let aqui = Notas {
            marcas: vec![marca(1, "")],
            senales: vec![4],
            noche: true,
            ..Notas::default()
        };
        let alli = Notas {
            marcas: vec![marca(1, "suya"), marca(2, "")],
            senales: vec![2, 4],
            ..Notas::default()
        };
        let una = juntar(Some(&escrito(&aqui)), &escrito(&alli)).expect("añade");
        let junto: Notas = serde_json::from_str(&una).expect("json");
        assert_eq!((junto.marcas.len(), &*junto.marcas[0].nota), (2, "suya"));
        assert_eq!((junto.senales.as_slice(), junto.noche), (&[2, 4][..], true));
        assert_eq!(juntar(Some(&una), &escrito(&alli)), None);
    }

    /// Lo escribió otra versión: ni se pisa ni se trae a medias.
    #[test]
    fn lo_que_no_se_entiende_se_deja() {
        let bueno = escrito(&Apuntes {
            subrayados: vec![subrayado(0, 5, "uno", "")],
            ..Apuntes::default()
        });
        assert_eq!(juntar(Some(r#"{"subrayados":7}"#), &bueno), None);
        assert_eq!(juntar(Some(&bueno), "[]"), None);
        assert_eq!(juntar(None, r#"{"subrayados":7}"#), None);
        assert_eq!(
            de_que_son(r#"{"titulo":"A","ruta":"/b.pdf"}"#),
            ["A", "/b.pdf"]
        );
    }
}
