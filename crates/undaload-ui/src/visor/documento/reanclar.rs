//! Los apuntes de un libro, en otra edición del mismo. Se guardan por archivo; al abrir uno que no tiene, se buscan los
//! que se hicieran en otro que se llame igual y sea de quien lo escribió, y cada subrayado se pone donde esté su texto.
//! Solo cuenta lo que se lee: ni comillas, ni guiones, ni espacios, que cambian de una edición a otra.

use std::collections::HashSet;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use undaload_engines::store::Store;
use undaload_engines::taller::lectura::{Bloque, Libro, Sitio};
use undaload_sources::publicacion::nombre_llano;

use super::apuntes::{Apuntes, Rotulador, Senal, Subrayado, entre};
use super::libro::llana;

/// Letras que se guardan de lo que hay a cada lado.
const AL_LADO: usize = 40;
/// Con menos letras, estar en el libro no quiere decir que sea ahí.
const DE_SOBRA: usize = 16;
/// Lo que mide cada trozo con el que se busca un párrafo retocado, y cada cuánto se coge uno.
const TROZO: usize = 10;
const PASO: usize = 5;

/// De qué libro son unos apuntes, en palabras llanas.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Obra {
    titulo: Vec<String>,
    autores: Vec<String>,
}

impl Obra {
    /// La de un libro del que solo se sabe eso.
    pub(super) fn con(titulo: &str, autor: &str) -> Self {
        Self {
            titulo: nombre_llano(titulo),
            autores: nombre_llano(autor),
        }
    }

    /// La de un libro; si no dice cómo se llama, la de su archivo.
    pub(super) fn de(libro: &Libro, nombre: &str) -> Self {
        let tallo = nombre.rsplit_once('.').map_or(nombre, |(t, _)| t);
        let titulo = libro.titulo.as_deref().filter(|t| !t.trim().is_empty());
        Self {
            titulo: nombre_llano(titulo.unwrap_or(tallo)),
            autores: nombre_llano(&libro.autores.join(" ")),
        }
    }

    /// Su título, con las palabras que quedan de él: «Los pazos».
    pub(super) fn en_palabras(&self) -> String {
        crate::formato::mayuscula(&self.titulo.join(" "))
    }

    /// Lo que se parecen: el mismo título, uno que contiene al otro («Don Quijote» y «El ingenioso hidalgo don
    /// Quijote…») o nada.
    pub(super) fn parecido(&self, otra: &Self) -> Parecido {
        let largas = |v: &[String]| -> HashSet<String> {
            let suyas = v.iter().filter(|p| p.chars().count() > 3);
            suyas.cloned().collect()
        };
        let (mios, suyos) = (largas(&self.autores), largas(&otra.autores));
        let de_quien = !mios.is_disjoint(&suyos);
        if self.titulo.is_empty() || !de_quien && !mios.is_empty() && !suyos.is_empty() {
            return Parecido::Otro;
        }
        if self.titulo == otra.titulo {
            return Parecido::Mismo;
        }
        let (a, b) = (largas(&self.titulo), largas(&otra.titulo));
        if de_quien && !a.is_empty() && !b.is_empty() && (a.is_subset(&b) || b.is_subset(&a)) {
            return Parecido::Quiza;
        }
        Parecido::Otro
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Parecido {
    Mismo,
    /// Lo dirá el texto.
    Quiza,
    Otro,
}

/// Lo que hay alrededor de un subrayado: con ello se sabe cuál es entre dos que dicen lo mismo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Alrededor {
    antes: String,
    despues: String,
    /// Cuánto libro había antes, de cero a uno.
    parte: f32,
}

impl Alrededor {
    pub(super) fn de(libro: &Libro, de: Sitio, a: Sitio) -> Self {
        let bloque = |s: Sitio, lejos: i64| Sitio {
            bloque: i64::from(s.bloque)
                .saturating_add(lejos)
                .clamp(0, i64::from(u32::MAX)) as u32,
            byte: 0,
            ..s
        };
        let antes = llano(&entre(libro, bloque(de, -2), de));
        let despues = llano(&entre(libro, a, bloque(a, 3)));
        let desde = antes
            .char_indices()
            .rev()
            .nth(AL_LADO - 1)
            .map_or(0, |(i, _)| i);
        let letras = libro.letras();
        let hasta = letras.get(de.capitulo as usize).copied().unwrap_or(0);
        let total = letras.last().copied().unwrap_or(0).max(1);
        Self {
            antes: antes[desde..].to_owned(),
            despues: despues.chars().take(AL_LADO).collect(),
            parte: hasta as f32 / total as f32,
        }
    }
}

/// Solo letras y cifras, sin tildes ni mayúsculas.
fn llano(texto: &str) -> String {
    texto
        .chars()
        .map(llana)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Un libro entero en llano, sabiendo de qué párrafo es cada letra.
struct Llano {
    texto: String,
    /// Dónde empieza cada párrafo en `texto`.
    parrafos: Vec<(usize, Sitio)>,
}

impl Llano {
    fn de(libro: &Libro) -> Self {
        let mut suyo = Self {
            texto: String::new(),
            parrafos: Vec::new(),
        };
        for (capitulo, c) in (0_u32..).zip(&libro.capitulos) {
            for (bloque, b) in (0_u32..).zip(&c.bloques) {
                if let Some(t) = b.texto() {
                    let sitio = Sitio {
                        capitulo,
                        bloque,
                        byte: 0,
                    };
                    suyo.parrafos.push((suyo.texto.len(), sitio));
                    suyo.texto.push_str(&llano(t));
                }
            }
        }
        suyo
    }

    /// El sitio de la letra que empieza en ese byte o, con `detras`, el de detrás de la que acaba en él.
    fn sitio(&self, libro: &Libro, byte: usize, detras: bool) -> Option<Sitio> {
        let mira = if detras { byte.checked_sub(1)? } else { byte };
        let cual = self
            .parrafos
            .partition_point(|(desde, _)| *desde <= mira)
            .checked_sub(1)?;
        // Un párrafo sin letras empieza donde el siguiente: vale el último, que es el que las tiene.
        let (desde, sitio) = self.parrafos[cual];
        let capitulo = libro.capitulos.get(sitio.capitulo as usize)?;
        let texto = capitulo.bloques.get(sitio.bloque as usize)?.texto()?;
        let mut va = desde;
        for (i, c) in texto.char_indices() {
            let suya = llana(c);
            if !suya.is_alphanumeric() {
                continue;
            }
            let fin = va + suya.len_utf8();
            if !detras && va >= byte || detras && fin >= byte {
                let i = if detras { i + c.len_utf8() } else { i };
                return Some(Sitio {
                    byte: i as u32,
                    ..sitio
                });
            }
            va = fin;
        }
        None
    }

    /// Dónde está ahora lo que se subrayó. Nada si su párrafo ya no existe, o si hay varios y nada dice cuál es.
    fn buscar(&self, dice: &str, al_lado: Option<&Alrededor>) -> Option<Range<usize>> {
        let que = llano(dice);
        let nada = Alrededor::default();
        let lado = al_lado.unwrap_or(&nada);
        if !que.is_empty() {
            let hay: Vec<usize> = self.texto.match_indices(&que).map(|(i, _)| i).collect();
            let vecinas = |i: usize| {
                let antes = self.texto[..i]
                    .chars()
                    .rev()
                    .zip(lado.antes.chars().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let despues = self.texto[i + que.len()..]
                    .chars()
                    .zip(lado.despues.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                antes + despues
            };
            let lejos = |i: usize| {
                let parte = i as f32 / self.texto.len().max(1) as f32;
                (parte - lado.parte).abs()
            };
            let mejor = hay.iter().copied().max_by(|a, b| {
                vecinas(*a)
                    .cmp(&vecinas(*b))
                    .then_with(|| lejos(*b).total_cmp(&lejos(*a)))
            });
            if let Some(i) = mejor {
                let seguro = que.chars().count() >= DE_SOBRA
                    || vecinas(i) >= DE_SOBRA / 2
                    || hay.len() == 1 && al_lado.is_none();
                if seguro {
                    return Some(i..i + que.len());
                }
            }
        }
        self.retocado(&que, lado)
    }

    /// Un párrafo al que le han cambiado algo: se busca por trozos, y tienen que estar casi todos y casi en su sitio.
    fn retocado(&self, que: &str, lado: &Alrededor) -> Option<Range<usize>> {
        let entero = format!("{}{que}{}", lado.antes, lado.despues);
        let letras: Vec<usize> = entero.char_indices().map(|(i, _)| i).collect();
        if letras.len() < TROZO * 2 {
            return None;
        }
        // Cada trozo dice dónde empezaría todo si ese fuera el suyo.
        let mut dichos: Vec<(usize, usize, usize)> = Vec::new();
        let mut trozos = 0;
        for i in (0..=letras.len() - TROZO).step_by(PASO) {
            let de = letras[i];
            let a = letras.get(i + TROZO).copied().unwrap_or(entero.len());
            trozos += 1;
            // Lo que se repite mucho no ayuda a encontrar nada.
            let suyos = self.texto.match_indices(&entero[de..a]).take(64);
            dichos.extend(suyos.map(|(j, _)| ((j + entero.len()).saturating_sub(de), de, j)));
        }
        dichos.sort_unstable();
        let holgura = entero.len() / 6 + 12;
        let mut mejor: &[(usize, usize, usize)] = &[];
        let mut de = 0;
        for a in 0..dichos.len() {
            while dichos[a].0 - dichos[de].0 > holgura {
                de += 1;
            }
            if a + 1 - de > mejor.len() {
                mejor = &dichos[de..=a];
            }
        }
        if mejor.len() * 2 < trozos {
            return None;
        }
        // De los trozos que han salido, los que caen más cerca de cada punta dicen dónde está ahora.
        let (empieza, acaba) = (lado.antes.len(), lado.antes.len() + que.len());
        let llevar = |punta: usize| {
            let cerca = mejor.iter().min_by_key(|(_, de, _)| de.abs_diff(punta));
            let (_, de, j) = cerca?;
            let sitio = (j + punta).saturating_sub(*de).min(self.texto.len());
            Some(self.texto.floor_char_boundary(sitio))
        };
        let (a, b) = (llevar(empieza)?, llevar(acaba)?);
        (a < b).then_some(a..b)
    }
}

/// Lleva una punta hasta donde empieza o acaba su palabra: en un párrafo retocado puede caer en medio.
fn a_la_palabra(libro: &Libro, s: Sitio, atras: bool) -> Sitio {
    let texto = libro
        .capitulos
        .get(s.capitulo as usize)
        .and_then(|c| c.bloques.get(s.bloque as usize))
        .and_then(Bloque::texto)
        .unwrap_or_default();
    let i = texto.floor_char_boundary(s.byte as usize);
    let byte = if atras {
        texto[..i]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphanumeric())
            .last()
            .map_or(i, |(n, _)| n)
    } else {
        i + texto[i..]
            .chars()
            .take_while(|c| c.is_alphanumeric())
            .map(char::len_utf8)
            .sum::<usize>()
    };
    Sitio {
        byte: byte as u32,
        ..s
    }
}

/// Pone en `libro` lo que se apuntó en otra edición. Lo que ya no está se queda aparte, con lo que decía.
pub(super) fn llevar(de: &Apuntes, libro: &Libro) -> Apuntes {
    let entero = Llano::de(libro);
    let buscar = |dice: &str, lado: Option<&Alrededor>| {
        let r = entero.buscar(dice, lado)?;
        let (a, b) = (
            entero.sitio(libro, r.start, false)?,
            entero.sitio(libro, r.end, true)?,
        );
        Some((a_la_palabra(libro, a, true), a_la_palabra(libro, b, false)))
    };
    let mut nuevos = Apuntes::default();
    for s in &de.subrayados {
        match buscar(&s.dice, s.alrededor.as_ref()) {
            Some((desde, hasta)) => {
                nuevos.subrayar(
                    Subrayado {
                        de: desde,
                        a: hasta,
                        ..s.clone()
                    },
                    libro,
                );
            }
            None => nuevos.sueltos.push(s.clone()),
        }
    }
    for s in &de.senales {
        match buscar(&s.dice, s.alrededor.as_ref()) {
            Some((sitio, _)) => {
                let mut suya = s.clone();
                suya.sitio = sitio;
                suya.alrededor = Some(Alrededor::de(libro, sitio, sitio));
                let donde = nuevos.senales.partition_point(|x| x.sitio < sitio);
                nuevos.senales.insert(donde, suya);
            }
            None => nuevos.sueltos.push(Subrayado {
                de: s.sitio,
                a: s.sitio,
                color: Rotulador::default(),
                dice: s.dice.clone(),
                nota: String::new(),
                cuando: s.cuando,
                alrededor: None,
                vino: None,
            }),
        }
    }
    nuevos.por_avisar = nuevos.sueltos.len();
    // Lo que ya faltaba en la de antes puede haber vuelto; si no, sigue esperando sin volver a decirlo.
    for s in &de.sueltos {
        match buscar(&s.dice, s.alrededor.as_ref()) {
            Some((desde, hasta)) => {
                nuevos.subrayar(
                    Subrayado {
                        de: desde,
                        a: hasta,
                        ..s.clone()
                    },
                    libro,
                );
            }
            None => nuevos.sueltos.push(s.clone()),
        }
    }
    nuevos
}

/// ¿Está ahí lo que se subrayó? El mismo archivo puede leerse de otra manera en otra versión: un dibujo que antes no se
/// veía ocupa ahora su sitio, y lo de detrás cuenta uno más.
fn sigue_ahi(libro: &Libro, s: &Subrayado) -> bool {
    entre(libro, s.de, s.a) == s.dice
}

/// Lo mismo de una señal, que guarda las primeras palabras de su página.
fn sigue_senalada(libro: &Libro, s: &Senal) -> bool {
    /// Bloques que pueden hacer falta para juntar esas palabras.
    const DETRAS: u32 = 14;
    let hasta = Sitio {
        bloque: s.sitio.bloque.saturating_add(DETRAS),
        byte: 0,
        ..s.sitio
    };
    llano(&entre(libro, s.sitio, hasta)).starts_with(&llano(&s.dice))
}

/// Lleva a su texto lo que ya no está donde se apuntó, y lo demás ni lo toca. Dice si ha movido algo.
fn recolocar(suyos: &mut Apuntes, libro: &Libro) -> bool {
    let (siguen, movidos): (Vec<_>, Vec<_>) = std::mem::take(&mut suyos.subrayados)
        .into_iter()
        .partition(|s| sigue_ahi(libro, s));
    let (senales, movidas): (Vec<_>, Vec<_>) = std::mem::take(&mut suyos.senales)
        .into_iter()
        .partition(|s| sigue_senalada(libro, s));
    (suyos.subrayados, suyos.senales) = (siguen, senales);
    if movidos.is_empty() && movidas.is_empty() {
        return false;
    }
    let llevados = llevar(
        &Apuntes {
            subrayados: movidos,
            senales: movidas,
            ..Apuntes::default()
        },
        libro,
    );
    for s in llevados.subrayados {
        suyos.subrayar(s, libro);
    }
    suyos.senales.extend(llevados.senales);
    suyos.senales.sort_by_key(|s| s.sitio);
    suyos.por_avisar += llevados.sueltos.len();
    suyos.sueltos.extend(llevados.sueltos);
    true
}

/// Los apuntes con los que se abre un libro: los suyos o, si no tiene, los de otra edición. Lo que cambie se guarda.
/// Se llama en un hilo de fondo.
pub(super) fn al_abrir(
    store: &Store,
    clave: &str,
    libro: &Libro,
    nombre: &str,
    datos: &str,
) -> Apuntes {
    let leidos = (!datos.is_empty()).then(|| serde_json::from_str::<Apuntes>(datos));
    let mut suyos = match leidos {
        None => Apuntes::default(),
        Some(Ok(suyos)) => suyos,
        // Los escribió otra versión: ponerlos al día sería borrarlos.
        Some(Err(e)) => {
            undaload_sistema::diario::anotar("visor", e);
            return Apuntes::default();
        }
    };
    let obra = Obra::de(libro, nombre);
    let guardar = |a: &Apuntes| {
        let datos = serde_json::to_string(a).ok();
        let cuando = crate::consultor::ahora();
        if let Err(e) = store.guardar_apuntes(clave, datos.as_deref(), cuando) {
            undaload_sistema::diario::anotar("visor", e);
        }
    };
    if !datos.is_empty() {
        // Los de antes de saber esto: se les pone para cuando cambie el archivo.
        let sin = |a: &Option<Alrededor>| a.is_none();
        let faltan = suyos.subrayados.iter().any(|s| sin(&s.alrededor))
            || suyos.senales.iter().any(|s| sin(&s.alrededor));
        let movido = recolocar(&mut suyos, libro);
        if suyos.obra.as_ref() != Some(&obra) || faltan || movido {
            suyos.obra = Some(obra);
            for s in &mut suyos.subrayados {
                let suyo = || Alrededor::de(libro, s.de, s.a);
                s.alrededor = Some(s.alrededor.take().unwrap_or_else(suyo));
            }
            for s in &mut suyos.senales {
                let suyo = || Alrededor::de(libro, s.sitio, s.sitio);
                s.alrededor = Some(s.alrededor.take().unwrap_or_else(suyo));
            }
            guardar(&suyos);
        }
        return suyos;
    }
    let otros = store
        .apuntes_de_libros()
        .inspect_err(|e| undaload_sistema::diario::anotar("visor", e))
        .unwrap_or_default();
    // Vienen de lo último a lo primero: vale la edición en la que se apuntó por última vez.
    let traidos = otros
        .iter()
        // Los de otra app se ponen después, con los suyos.
        .filter(|(otra, _)| otra != clave && !super::traidos::es_de_otra(otra))
        .find_map(|(_, datos)| {
            let otro: Apuntes = serde_json::from_str(datos).ok()?;
            let como = otro.obra.as_ref()?.parecido(&obra);
            if como == Parecido::Otro || otro.sin_nada() {
                return None;
            }
            let nuevos = llevar(&otro, libro);
            let estan = nuevos.subrayados.len() + nuevos.senales.len();
            (como == Parecido::Mismo || estan > nuevos.sueltos.len()).then_some(nuevos)
        });
    let Some(mut nuevos) = traidos else {
        suyos.obra = Some(obra);
        return suyos;
    };
    nuevos.obra = Some(obra);
    nuevos.traidos = true;
    guardar(&nuevos);
    nuevos
}

/// Lo que se dice al abrirlo, si algo se ha quedado sin sitio.
pub(super) fn aviso(faltan: usize) -> Option<String> {
    match faltan {
        0 => None,
        1 => Some(
            t!("Uno de tus subrayados no está en esta edición. Lo tienes con los demás").to_owned(),
        ),
        n => Some(tf!(
            "{n} de tus subrayados no están en esta edición. Los tienes con los demás"
        )),
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_engines::taller::lectura::{Capitulo, Parrafo};

    use super::*;

    fn libro(titulo: &str, autor: &str, capitulos: &[&[&str]]) -> Libro {
        let p = |t: &&str| {
            Bloque::Parrafo(Parrafo {
                texto: (*t).to_owned(),
                ..Parrafo::default()
            })
        };
        Libro {
            titulo: Some(titulo.to_owned()),
            autores: vec![autor.to_owned()],
            capitulos: capitulos
                .iter()
                .map(|c| Capitulo {
                    bloques: c.iter().map(p).collect(),
                })
                .collect(),
            ..Libro::default()
        }
    }

    /// Subraya la vez número `cual` que sale `que`.
    fn subrayar(a: &mut Apuntes, l: &Libro, que: &str, cual: usize) {
        let mut hay = Vec::new();
        for (c, capitulo) in l.capitulos.iter().enumerate() {
            for (b, bloque) in capitulo.bloques.iter().enumerate() {
                let suyas = bloque.texto().unwrap_or_default().match_indices(que);
                hay.extend(suyas.map(|(i, _)| (c as u32, b as u32, i as u32)));
            }
        }
        let (capitulo, bloque, byte) = hay[cual];
        let de = Sitio {
            capitulo,
            bloque,
            byte,
        };
        let a_ = Sitio {
            byte: byte + que.len() as u32,
            ..de
        };
        let suyo = Subrayado {
            de,
            a: a_,
            color: Rotulador::Sol,
            dice: String::new(),
            nota: format!("sobre {que}"),
            cuando: 7,
            alrededor: None,
            vino: None,
        };
        a.subrayar(suyo, l);
    }

    const UNA: &[&[&str]] = &[
        &[
            "Capítulo I",
            "La mar en calma. Nadie venía por el camino del faro.",
        ],
        &[
            "Capítulo II",
            "La mar se fue. Dijo que volvería al día siguiente, y no volvió.",
            "Quien enciende la luz no la ve: la ven los que se han perdido.",
        ],
        &["Notas del editor de aquella primera edición de papel."],
    ];

    fn dicho(a: &Apuntes) -> Vec<&str> {
        a.subrayados.iter().map(|s| s.dice.as_str()).collect()
    }

    #[test]
    fn van_a_su_texto_aunque_cambien_los_capitulos_las_comillas_y_alguna_palabra() {
        let una = libro("El faro", "Ana Ría", UNA);
        let mut a = Apuntes::default();
        subrayar(&mut a, &una, "La mar", 1);
        subrayar(
            &mut a,
            &una,
            "Dijo que volvería al día siguiente, y no volvió.",
            0,
        );
        subrayar(&mut a, &una, "la ven los que se han perdido", 0);
        subrayar(
            &mut a,
            &una,
            "Notas del editor de aquella primera edición",
            0,
        );
        a.senales.push(Senal {
            sitio: Sitio {
                capitulo: 1,
                ..Sitio::default()
            },
            dice: "Capítulo II La mar se fue. Dijo que volvería al día".to_owned(),
            cuando: 0,
            alrededor: None,
        });
        // Todo seguido, con otro prólogo, otras comillas y una errata corregida.
        let otra = libro(
            "El faro",
            "Ría, Ana",
            &[&[
                "Un prólogo nuevo que habla de la mar y del faro.",
                "La mar en calma. Nadie venía por el camino del faro.",
                "Capítulo II",
                "La mar se fue. —Dijo que volvería al día siguiente y nunca volvió.",
                "«Quien enciende la luz no la ve; la ven los que se han perdido».",
            ]],
        );
        let nuevos = llevar(&a, &otra);
        assert_eq!(
            dicho(&nuevos),
            [
                "La mar",
                "Dijo que volvería al día siguiente y nunca volvió",
                "la ven los que se han perdido"
            ]
        );
        // De las dos «La mar», la que estaba delante de «se fue».
        assert_eq!(nuevos.subrayados[0].de.bloque, 3);
        assert_eq!(nuevos.subrayados[0].nota, "sobre La mar");
        assert_eq!(nuevos.senales[0].sitio.bloque, 2);
        assert_eq!((nuevos.sueltos.len(), nuevos.por_avisar), (1, 1));
        assert!(nuevos.sueltos[0].dice.starts_with("Notas del editor"));
        // Al volver a la primera, lo que faltaba vuelve a su sitio y no se dice nada.
        let vuelta = llevar(&nuevos, &una);
        assert_eq!((vuelta.subrayados.len(), vuelta.por_avisar), (4, 0));
    }

    #[test]
    fn una_palabra_que_sale_en_todas_partes_no_se_pone_en_cualquiera() {
        let entero = Llano::de(&libro("a", "b", UNA));
        assert_eq!(entero.buscar("la mar", None), None);
        assert!(entero.buscar("camino", None).is_some(), "solo sale una vez");
        assert_eq!(entero.buscar("—", None), None);
    }

    #[test]
    fn es_el_mismo_libro_si_se_llama_igual_y_es_de_quien_lo_escribio() {
        let de = |t: &str, a: &str| Obra::de(&libro(t, a, &[]), "x.epub");
        let quijote = de("Don Quijote", "Miguel de Cervantes Saavedra");
        let como = |t: &str, a: &str| quijote.parecido(&de(t, a));
        assert_eq!(como("DON QUIJOTE", "Cervantes, Miguel de"), Parecido::Mismo);
        assert_eq!(como("Don Quijote", ""), Parecido::Mismo);
        assert_eq!(
            como(
                "El ingenioso hidalgo don Quijote de la Mancha",
                "M. de Cervantes"
            ),
            Parecido::Quiza
        );
        assert_eq!(como("Don Quijote", "Kathy Acker"), Parecido::Otro);
        assert_eq!(
            como("Novelas ejemplares", "Miguel de Cervantes"),
            Parecido::Otro
        );
        // Sin decir cómo se llama, por su archivo.
        let mut sin = libro("", "", &[]);
        sin.titulo = None;
        let suelto = Obra::de(&sin, "Don Quijote.mobi");
        assert_eq!(suelto.parecido(&quijote), Parecido::Mismo);
    }

    #[test]
    fn al_abrir_otra_edicion_se_traen_una_vez_y_lo_que_se_quita_no_vuelve() {
        let store = Store::en_memoria().expect("base");
        let una = libro("El faro", "Ana Ría", UNA);
        // Como los guardaba la versión de antes: sin saber de qué libro son.
        let mut a = Apuntes::default();
        subrayar(&mut a, &una, "la ven los que se han perdido", 0);
        a.subrayados[0].alrededor = None;
        let viejos = serde_json::to_string(&a).expect("json");
        let abiertos = al_abrir(&store, "epub:1:1", &una, "faro.epub", &viejos);
        assert!(abiertos.obra.is_some() && abiertos.subrayados[0].alrededor.is_some());

        let otra = libro("El faro", "Ana Ría", &UNA[1..]);
        let nuevos = al_abrir(&store, "epub:2:2", &otra, "faro (2).epub", "");
        assert_eq!(dicho(&nuevos), ["la ven los que se han perdido"]);
        assert_eq!(nuevos.subrayados[0].de.capitulo, 0);
        assert_eq!(aviso(nuevos.por_avisar), None);
        let guardados = store.apuntes("epub:2:2").expect("base").expect("se guarda");
        assert_eq!(
            serde_json::from_str::<Apuntes>(&guardados).ok(),
            Some(nuevos)
        );

        // Los que escribió otra versión y aquí no se entienden se quedan como están.
        let raros = r#"{"subrayados":"de otra manera"}"#;
        store
            .guardar_apuntes("epub:9:9", Some(raros), 1)
            .expect("base");
        assert!(al_abrir(&store, "epub:9:9", &una, "faro.epub", raros).sin_nada());
        assert_eq!(
            store.apuntes("epub:9:9").expect("base").as_deref(),
            Some(raros)
        );

        // Otro libro no se los queda.
        let ajeno = libro("La ría", "Leo Mar", UNA);
        let suyos = al_abrir(&store, "epub:3:3", &ajeno, "ria.epub", "");
        assert!(suyos.sin_nada());

        // Quitarlos todos se recuerda.
        let mut sin = serde_json::from_str::<Apuntes>(&guardados).expect("json");
        sin.subrayados.clear();
        assert!(!sin.vacio());
        let vacios = serde_json::to_string(&sin).expect("json");
        assert!(al_abrir(&store, "epub:2:2", &otra, "faro (2).epub", &vacios).sin_nada());
    }

    /// Un dibujo que antes no se leía es ahora un bloque más, y lo de detrás se corre: los subrayados quedaban una línea
    /// más arriba.
    #[test]
    fn si_el_libro_se_lee_de_otra_manera_cada_uno_sigue_con_su_texto() {
        let store = Store::en_memoria().expect("base");
        let antes = libro("El faro", "Ana Ría", UNA);
        let mut a = Apuntes::default();
        let dice = "la ven los que se han perdido";
        subrayar(&mut a, &antes, dice, 0);
        let suyo = a.subrayados[0].clone();
        a.subrayados[0].nota = "qué verdad".to_owned();
        a.titulo = Some("El faro".to_owned());
        let datos = serde_json::to_string(&a).expect("json");
        // Igual que estaba, ni se mueve.
        let igual = al_abrir(&store, "epub:1:1", &antes, "faro.epub", &datos);
        assert_eq!(
            (igual.subrayados[0].de, igual.subrayados[0].a),
            (suyo.de, suyo.a)
        );

        let mut ahora = antes.clone();
        for c in &mut ahora.capitulos {
            c.bloques.insert(0, Bloque::Raya);
        }
        let abiertos = al_abrir(&store, "epub:1:1", &ahora, "faro.epub", &datos);
        let s = &abiertos.subrayados[0];
        assert_eq!(s.de.bloque, suyo.de.bloque + 1);
        assert_eq!(
            (entre(&ahora, s.de, s.a).as_str(), &*s.nota),
            (dice, "qué verdad")
        );
        assert_eq!(abiertos.titulo.as_deref(), Some("El faro"));
        assert_eq!(abiertos.por_avisar, 0);
    }
}
