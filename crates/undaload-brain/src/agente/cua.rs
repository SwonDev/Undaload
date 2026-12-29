//! Lo que da `cua-driver` de una ventana, pasado a lo nuestro. Sin procesos ni enchufes: solo datos.
//!
//! De quién es la ventana, de si macOS pide una clave y de si hay un campo de contraseña que él no enseñe como tal no se fía de
//! él: eso lo mira la app.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::ventana::{Control, NO, Papel, SEPARA, SI, Tecla, Toque, Ventana};

/// Elementos que se le piden. Un panel de Ajustes no llega a la cuarta parte; una página larga puede pasar.
pub const ELEMENTOS: u32 = 2_000;
/// Lo que baja o sube de una vez.
const TRAMO: u32 = 5;
/// Lo que se dice de una fila, en letras: su nombre y sus columnas.
const DE_FILA: usize = 160;

/// Lo que la app sabe de la ventana por su cuenta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aparte {
    /// Identificador de su app, comprobado.
    pub de: Option<String>,
    /// Título que da macOS.
    pub titulo: String,
    /// macOS está pidiendo una clave o un permiso.
    pub pide_clave: bool,
}

/// Un rectángulo en la pantalla: x, y, ancho y alto.
type Marco = [f64; 4];

/// Un texto que se lee y no se pulsa, y dónde está.
struct Letrero {
    pone: String,
    marco: Marco,
    /// Cuelga de una fila.
    en_fila: bool,
}

/// Lo que puede separar, en puntos, a un texto del control al que nombra desde arriba.
const ENCIMA: f64 = 28.0;

/// Lo que ordena una ventana por dentro. Lo de cada parte se lee seguido.
const PARTES: &[&str] = &[
    "AXWindow",
    "AXSheet",
    "AXToolbar",
    "AXOutline",
    "AXTable",
    "AXList",
    "AXScrollArea",
    "AXWebArea",
    "AXBrowser",
    "AXTabGroup",
];

/// Quién cuelga de quién.
struct Arbol<'a>(HashMap<u64, (&'a str, Option<u64>)>);

impl Arbol<'_> {
    /// El primero hacia arriba que sea uno de esos.
    fn dentro_de(&self, e: &Value, cuales: &[&str]) -> Option<u64> {
        let mut sube = e["parent_index"].as_u64();
        // Con tope: si se nombran en círculo no se acaba nunca.
        for _ in 0..self.0.len() {
            let n = sube?;
            let (papel, suyo) = self.0.get(&n)?;
            if cuales.contains(papel) {
                return Some(n);
            }
            sube = *suyo;
        }
        None
    }
}

/// Entiende una lectura (`structuredContent` de `get_window_state`, con `tree_format: elements`). Nada si no se entiende.
#[must_use]
pub fn leer(dicho: &Value, aparte: Aparte) -> Option<Ventana> {
    let elementos = dicho["elements"].as_array()?;
    let textos = dicho["observations"].as_array()?;
    let primero = elementos.first()?;
    let mut de_quien = HashMap::new();
    for e in elementos {
        let papel = e["role"].as_str()?;
        e["depth"].as_u64()?;
        de_quien.insert(
            e["element_index"].as_u64()?,
            (papel, e["parent_index"].as_u64()),
        );
    }
    let arbol = Arbol(de_quien);
    let es_texto = |e: &&Value| e["role"] == json!("AXStaticText");
    let en_fila = |e: &Value| arbol.dentro_de(e, &["AXRow"]);
    // De cada fila, lo que dicen sus columnas. En el Finder el nombre va en la propia celda, y es ella la que se abre.
    let mut se_abre: HashMap<u64, String> = HashMap::new();
    let mut de_fila: HashMap<u64, Vec<(i64, String)>> = HashMap::new();
    for e in textos.iter().chain(elementos) {
        let dice = matches!(
            e["role"].as_str(),
            Some("AXStaticText" | "AXTextField" | "AXCell")
        ) && e["subrole"] != json!("AXSecureTextField");
        if let (true, Some(fila)) = (dice, en_fila(e)) {
            if e["role"] == json!("AXCell") && tiene(e, "AXOpen") {
                let senal = e["element_token"].as_str().unwrap_or_default();
                se_abre.entry(fila).or_insert_with(|| senal.to_owned());
            }
            let pone = de(e, &["value", "title", "label"]);
            let suyas = de_fila.entry(fila).or_default();
            if !pone.is_empty() && !suyas.iter().any(|(_, ya)| *ya == pone) {
                suyas.push((marco(e).unwrap_or_default()[0] as i64, pone));
            }
        }
    }
    for suyas in de_fila.values_mut() {
        suyas.sort_by_key(|(x, _)| *x);
    }
    // Lo que hay escrito en un campo es su valor: ni nombra a lo de al lado ni se cuenta otra vez.
    let en_un_campo = |e: &Value| {
        arbol
            .dentro_de(e, &["AXTextField", "AXTextArea", "AXComboBox"])
            .is_some()
    };
    // En Ajustes, desde macOS 27, cada apartado es un botón dentro de su fila, y es el botón el que lleva a él.
    let mut boton_de: HashMap<u64, Vec<(String, String)>> = HashMap::new();
    for e in elementos.iter().filter(|e| e["role"] == json!("AXButton")) {
        let nombre = de(e, &["title", "description", "label"]);
        // Solo si cuelga de una fila: uno que esté solo en su grupo es un botón como otro cualquiera.
        let fila = e["parent_index"]
            .as_u64()
            .filter(|n| arbol.0.get(n).is_some_and(|(papel, _)| *papel == "AXRow"));
        if let (Some(fila), Some(senal), false) =
            (fila, e["element_token"].as_str(), nombre.is_empty())
        {
            let suyos = boton_de.entry(fila).or_default();
            suyos.push((nombre, senal.to_owned()));
        }
    }
    boton_de.retain(|fila, suyos| suyos.len() == 1 && !de_fila.contains_key(fila));
    let letreros: Vec<Letrero> = textos
        .iter()
        .chain(elementos)
        .filter(es_texto)
        .filter(|e| !en_un_campo(e))
        .filter_map(|e| {
            let pone = de(e, &["value", "title", "label"]);
            Some(Letrero {
                marco: marco(e).filter(|_| !pone.is_empty())?,
                en_fila: en_fila(e).is_some(),
                pone,
            })
        })
        .collect();
    // La ventana es el primero, y lo que se sale de ella no se ve. Lo que queda debajo de su barra de título sí cuenta como
    // dentro, y por ahí no se sube: vale el que esté más cerca del centro.
    let ventana = marco(primero);
    let del_centro = |e: &Value| {
        let ([vx, vy, va, vl], [x, y, a, l]) = (ventana?, marco(e)?);
        let (cx, cy) = (x + a / 2.0, y + l / 2.0);
        let dentro = (vx..vx + va).contains(&cx) && (vy..vy + vl).contains(&cy);
        dentro.then(|| (cx - vx - va / 2.0).hypot(cy - vy - vl / 2.0))
    };
    // Cada cosa con su sitio: la parte de la ventana en la que está y, dentro de ella, de arriba abajo.
    let mut sitios: Vec<((u64, i64, i64), Control)> = Vec::new();
    let sitio = |e: &Value| {
        let [x, y, _, l] = marco(e).unwrap_or_default();
        // Lo de una misma línea no está justo a la misma altura.
        let linea = ((y + l / 2.0) / 12.0).round() as i64;
        let parte = arbol.dentro_de(e, PARTES).unwrap_or_default();
        (parte, linea, x as i64)
    };
    let mut desplaza: Option<(f64, String)> = None;
    for e in elementos.iter().filter(|e| !es_texto(e)) {
        let papel = e["role"].as_str()?;
        let fila = en_fila(e).is_some();
        let junto = if papel == "AXRow" {
            let suyas = e["element_index"].as_u64().and_then(|n| de_fila.get(&n));
            let suyas = suyas.into_iter().flatten().map(|(_, pone)| pone.as_str());
            let dice = suyas.collect::<Vec<_>>().join(SEPARA);
            dice.chars().take(DE_FILA).collect()
        } else {
            nombrado(e, &letreros, fila)
        };
        // Lo de dentro de una fila ya lo dice ella; quedan los botones y las casillas.
        if fila
            && !matches!(
                papel,
                "AXButton"
                    | "AXCheckBox"
                    | "AXMenuButton"
                    | "AXPopUpButton"
                    | "AXDisclosureTriangle"
            )
        {
            continue;
        }
        // Ya va con su fila.
        let suyo = e["parent_index"].as_u64();
        if papel == "AXButton" && suyo.is_some_and(|n| boton_de.contains_key(&n)) {
            continue;
        }
        let Some(mut c) = control(e, papel, &junto) else {
            continue;
        };
        c.en_web = arbol.dentro_de(e, &["AXWebArea"]).is_some();
        if papel == "AXRow" {
            let n = e["element_index"].as_u64();
            if let Some([(nombre, senal)]) = n.and_then(|n| boton_de.get(&n)).map(Vec::as_slice) {
                c.rotulo.clone_from(nombre);
                c.senal.clone_from(senal);
            }
            // Las que no dicen nada son los títulos de cada apartado.
            if c.rotulo.is_empty() {
                continue;
            }
            c.abre = e["element_index"].as_u64().and_then(|n| se_abre.remove(&n));
        }
        // Por uno que tiene valor no: bajar no se pregunta, y podría cambiárselo.
        let sin_valor = matches!(
            c.papel,
            Papel::Boton
                | Papel::Interruptor
                | Papel::Pestana
                | Papel::Despliega
                | Papel::Enlace
                | Papel::Otro
                | Papel::Archivo
                | Papel::Fila
        );
        // Por la barra lateral tampoco: bajaría ella.
        let de_lado = papel == "AXRow"
            && matches!((ventana, marco(e)), (Some([vx, _, va, _]), Some([x, _, a, _])) if x + a / 2.0 < vx + va * 0.3);
        if sin_valor
            && !de_lado
            && let Some(lejos) = del_centro(e)
            && desplaza.as_ref().is_none_or(|(d, _)| lejos < *d)
        {
            desplaza = Some((lejos, c.senal.clone()));
        }
        sitios.push((sitio(e), c));
    }
    // «Conectar» necesita decir de quién es cuando hay varios. Si es el único, sobra, y al cambiar lo de al lado parecería otro.
    let mut cuantos: HashMap<(Papel, String), usize> = HashMap::new();
    for (_, c) in &sitios {
        *cuantos.entry((c.papel, c.rotulo.clone())).or_default() += 1;
    }
    for (_, c) in &mut sitios {
        if !c.rotulo.is_empty() && cuantos[&(c.papel, c.rotulo.clone())] == 1 {
            c.junto.clear();
        }
    }
    let dichos = sitios.iter().flat_map(|(_, c)| [&c.rotulo, &c.junto]);
    let nombres: HashSet<String> = dichos.cloned().collect();
    // Los textos sueltos, menos los que ya se han dicho al nombrar un control.
    let sueltos = textos.iter().chain(elementos).filter(es_texto);
    for e in sueltos.filter(|e| en_fila(e).is_none() && !en_un_campo(e)) {
        let pone = de(e, &["value", "title", "label"]);
        if pone.is_empty() || nombres.contains(&pone) {
            continue;
        }
        let texto = Control {
            junto: String::new(),
            senal: String::new(),
            papel: Papel::Letrero,
            rotulo: pone,
            valor: String::new(),
            abre: None,
            en_web: false,
            elegido: false,
            activo: true,
        };
        sitios.push((sitio(e), texto));
    }
    sitios.sort_by_key(|(donde, _)| *donde);
    // Una ventana sin título es la del apartado que esté elegido.
    let elegida = sitios
        .iter()
        .find(|(_, c)| c.papel == Papel::Fila && c.elegido)
        .map(|(_, c)| c.rotulo.clone());
    let titulo = if aparte.titulo.trim().is_empty() {
        elegida.unwrap_or_default()
    } else {
        aparte.titulo
    };
    Some(Ventana {
        proceso: i32::try_from(dicho["pid"].as_i64()?).ok()?,
        numero: dicho["window_id"].as_u64()?,
        de: aparte.de,
        titulo,
        controles: sitios.into_iter().map(|(_, c)| c).collect(),
        // El primero es el de Apple.
        menus: elementos
            .iter()
            .filter(|e| e["role"] == json!("AXMenuBarItem"))
            .map(|e| de(e, &["title", "label"]))
            .filter(|t| !t.is_empty())
            .skip(1)
            .collect(),
        pide_clave: aparte.pide_clave,
        a_medias: !entera(dicho, elementos.len()),
        desplaza: desplaza.map(|(_, senal)| senal),
    })
}

fn tiene(e: &Value, accion: &str) -> bool {
    e["actions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|a| *a == json!(accion)))
}

/// ¿Ha llegado todo? En macOS su `elements_complete` es siempre falso, así que se cuadra lo que dice con lo que da.
fn entera(dicho: &Value, llegan: usize) -> bool {
    let cuantos = |campo: &str| dicho[campo].as_u64();
    let llegan = u64::try_from(llegan).ok();
    dicho["truncated"] == json!(false)
        && dicho["observations_truncated"] != json!(true)
        && llegan.is_some_and(|n| n < u64::from(ELEMENTOS))
        && cuantos("total_element_count") == llegan
        && cuantos("returned_element_count") == llegan
}

fn marco(e: &Value) -> Option<Marco> {
    let lado = |cual: &str| e["frame"][cual].as_f64();
    Some([lado("x")?, lado("y")?, lado("w")?, lado("h")?])
}

/// El texto que nombra a un control: el que tiene a su izquierda, en su misma línea, o si no el de justo encima. Es una
/// suposición, y por eso se le enseña a la persona.
fn nombrado(e: &Value, letreros: &[Letrero], en_fila: bool) -> String {
    let Some([x, y, _, alto]) = marco(e) else {
        return String::new();
    };
    let suyos = || letreros.iter().filter(|t| t.en_fila == en_fila);
    let medio = y + alto / 2.0;
    let izquierda = suyos()
        .filter(|t| t.marco[0] < x && (t.marco[1]..=t.marco[1] + t.marco[3]).contains(&medio))
        .max_by(|a, b| a.marco[0].total_cmp(&b.marco[0]));
    // Con el texto más alto que ancho el control, o con su explicación debajo, no coinciden justo en el medio.
    let casi = || {
        suyos()
            .filter(|t| t.marco[0] < x && t.marco[1] < y + alto && t.marco[1] + t.marco[3] > y)
            .min_by(|a, b| a.marco[1].total_cmp(&b.marco[1]))
    };
    let encima = || {
        suyos()
            .filter(|t| (0.0..ENCIMA).contains(&(y - t.marco[1] - t.marco[3])))
            .filter(|t| (t.marco[0] - x).abs() < ENCIMA)
            .max_by(|a, b| a.marco[1].total_cmp(&b.marco[1]))
    };
    let cual = izquierda.or_else(casi).or_else(encima);
    cual.map(|t| t.pone.clone()).unwrap_or_default()
}

/// El primero de estos campos que diga algo.
fn de(e: &Value, campos: &[&str]) -> String {
    let dicho = campos
        .iter()
        .filter_map(|c| e[*c].as_str())
        .map(str::trim)
        .find(|t| !t.is_empty());
    dicho.unwrap_or_default().to_owned()
}

/// Un elemento que se pueda usar. Los que solo ordenan la ventana no lo son.
fn control(e: &Value, papel: &str, junto: &str) -> Option<Control> {
    let senal = e["element_token"].as_str()?.to_owned();
    let subpapel = e["subrole"].as_str().unwrap_or_default();
    let es = match (papel, subpapel) {
        (_, "AXSecureTextField") => Papel::Secreto,
        ("AXRow", _) => Papel::Fila,
        // La ventana, lo que solo la ordena y las flechas de sus barras de desplazamiento.
        (
            "AXWindow" | "AXSheet" | "AXOutline" | "AXTable" | "AXToolbar" | "AXScrollArea"
            | "AXScrollBar" | "AXWebArea" | "AXSplitter" | "AXSplitGroup" | "AXColumn" | "AXList"
            | "AXBrowser" | "AXTabGroup" | "AXMenuBar" | "AXMenuBarItem" | "AXMenuItem"
            | "AXValueIndicator" | "AXHeading" | "AXCell",
            _,
        )
        | (
            _,
            "AXCloseButton" | "AXMinimizeButton" | "AXZoomButton" | "AXFullScreenButton"
            | "AXIncrementArrow" | "AXDecrementArrow" | "AXIncrementPage" | "AXDecrementPage",
        ) => return None,
        ("AXRadioButton", _) => Papel::Pestana,
        ("AXDisclosureTriangle", _) => Papel::Despliega,
        ("AXCheckBox", _) => Papel::Interruptor,
        ("AXPopUpButton" | "AXComboBox", _) => Papel::Lista,
        ("AXSlider" | "AXIncrementor", _) => Papel::Regulador,
        ("AXTextField", _) => Papel::Texto,
        ("AXTextArea", _) => Papel::Parrafo,
        ("AXButton" | "AXMenuButton", _) => Papel::Boton,
        ("AXLink", _) => Papel::Enlace,
        // Un archivo suelto en el Finder: no se elige pulsándolo.
        _ if tiene(e, "AXOpen") && !tiene(e, "AXPress") => Papel::Archivo,
        _ if e["actions"].as_array().is_some_and(|a| !a.is_empty()) => Papel::Otro,
        _ => return None,
    };
    let propio = de(e, &["title", "description", "placeholder", "label"]);
    // Un campo sin nombre dice en su sitio lo que lleva escrito.
    let propio = if es.se_escribe() && e["value"] == json!(propio) {
        String::new()
    } else {
        propio
    };
    // De un grupo que solo se puede señalar y no dice nada no hay nada que contar.
    if es == Papel::Otro && propio.is_empty() && de(e, &["value"]).is_empty() {
        return None;
    }
    // Muchos interruptores de Ajustes no se llaman nada: su nombre es el texto que llevan al lado.
    let rotulo = match es {
        // Ni siquiera cómo se llama: si le han puesto el título de otra cosa, confunde.
        Papel::Secreto => String::new(),
        Papel::Fila if !junto.is_empty() => junto.to_owned(),
        _ if propio.is_empty() => junto.to_owned(),
        _ => propio,
    };
    let valor = match (es, e["value"].as_str().unwrap_or_default()) {
        // Ni siquiera cuántas letras lleva.
        (Papel::Secreto, _) => String::new(),
        (Papel::Interruptor | Papel::Pestana, "1") => SI.to_owned(),
        (Papel::Interruptor | Papel::Pestana, "0") => NO.to_owned(),
        (_, v) => v.trim().to_owned(),
    };
    Some(Control {
        senal,
        papel: es,
        // «Conectar» no dice qué: lo dice el texto que lleva al lado.
        junto: match es {
            Papel::Boton | Papel::Enlace if rotulo != junto => junto.to_owned(),
            _ => String::new(),
        },
        rotulo,
        valor,
        abre: None,
        en_web: false,
        elegido: e["selected"] == json!(true),
        activo: e["enabled"].as_bool().unwrap_or(true),
    })
}

/// Lo que se le pide, en orden, para un toque. Casi siempre es una sola cosa: en una web el valor de un campo no se cambia de
/// golpe, porque la página no se entera, y se escribe encima de lo que haya.
#[must_use]
pub fn pedidos(
    ventana: &Ventana,
    sobre: Option<&Control>,
    toque: &Toque,
) -> Vec<(&'static str, Value)> {
    if let (Some(c), Toque::Poner(valor)) = (sobre, toque)
        && c.en_web
        && c.papel.se_escribe()
    {
        let todo = Toque::Tecla(Tecla {
            con: vec!["cmd"],
            cual: "a".to_owned(),
        });
        let escribe = if valor.is_empty() {
            Toque::Tecla(Tecla {
                con: Vec::new(),
                cual: "delete".to_owned(),
            })
        } else {
            Toque::Escribir(valor.clone())
        };
        return [todo, escribe]
            .iter()
            .filter_map(|t| pedido(ventana, sobre, t))
            .collect();
    }
    // Se escribe detrás de lo que haya: al entrar en un campo, el cursor puede estar al principio.
    let al_final = match (sobre, toque) {
        (Some(c), Toque::Escribir(_)) if !c.valor.is_empty() && c.papel.se_escribe() => {
            let hacia = if c.papel == Papel::Parrafo {
                "down"
            } else {
                "right"
            };
            Some(Toque::Tecla(Tecla {
                con: vec!["cmd"],
                cual: hacia.to_owned(),
            }))
        }
        _ => None,
    };
    al_final
        .iter()
        .chain([toque])
        .filter_map(|t| pedido(ventana, sobre, t))
        .collect()
}

/// La herramienta de `cua-driver` y sus argumentos para un toque. Siempre por la señal de un control o a esa ventana, y sin
/// traerla delante; nunca por coordenadas. Se desplaza por algo que se ve y no tiene valor: a la ventana entera le llega como una
/// tecla, que en Ajustes no baja y puede llevar a otro panel. Nada, si no hay por dónde.
fn pedido(
    ventana: &Ventana,
    sobre: Option<&Control>,
    toque: &Toque,
) -> Option<(&'static str, Value)> {
    let desplaza = matches!(toque, Toque::Abajo | Toque::Arriba);
    let por = ventana.desplaza.as_ref().filter(|_| desplaza);
    let senal = sobre.map(|c| &c.senal).or(por);
    let en_la_ventana = || json!({"pid": ventana.proceso, "window_id": ventana.numero});
    let en_el_control = || senal.map(|s| json!({"element_token": s}));
    Some(match toque {
        Toque::Pulsar => ("click", en_el_control()?),
        Toque::Abrir => {
            let senal = sobre?;
            let senal = senal.abre.as_ref().unwrap_or(&senal.senal);
            ("click", json!({"element_token": senal, "count": 2}))
        }
        Toque::Poner(valor) => {
            let mut en = en_el_control()?;
            en["value"] = json!(valor);
            ("set_value", en)
        }
        Toque::Escribir(texto) => {
            let mut en = en_el_control().unwrap_or_else(en_la_ventana);
            en["text"] = json!(texto);
            ("type_text", en)
        }
        Toque::Tecla(tecla) => {
            let mut en = en_la_ventana();
            if let Some(senal) = senal {
                en["element_token"] = json!(senal);
            }
            en["key"] = json!(tecla.cual);
            if !tecla.con.is_empty() {
                en["modifiers"] = json!(tecla.con);
            }
            ("press_key", en)
        }
        Toque::Menu(ruta) => {
            let mut en = en_la_ventana();
            en["path"] = json!(ruta);
            ("invoke_menu", en)
        }
        Toque::Abajo | Toque::Arriba => {
            let hacia = if *toque == Toque::Abajo { "down" } else { "up" };
            let mut en = en_el_control()?;
            en["direction"] = json!(hacia);
            en["amount"] = json!(TRAMO);
            ("scroll", en)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que contestó `cua-driver` 0.87.0 en macOS 27.2 de una ventana hecha como las de Ajustes: barra lateral y
    /// formulario de `SwiftUI`. Con respuestas inventadas aquí se daba por bueno algo que él no dice.
    const DE_VERDAD: &str = include_str!("cua-ventana.json");

    fn aparte() -> Aparte {
        Aparte {
            de: Some("com.apple.systempreferences".into()),
            titulo: "Sonido".into(),
            pide_clave: false,
        }
    }

    fn de_verdad() -> Value {
        serde_json::from_str(DE_VERDAD).expect("lectura")
    }

    fn cual<'a>(v: &'a Ventana, papel: Papel, rotulo: &str) -> &'a Control {
        let igual = |c: &&Control| c.papel == papel && c.rotulo == rotulo;
        v.controles.iter().find(igual).expect(rotulo)
    }

    #[test]
    fn una_ventana_de_verdad_se_lee_con_cada_cosa_por_su_nombre() {
        let v = leer(&de_verdad(), aparte()).expect("se entiende");
        let laterales: Vec<_> = v
            .controles
            .iter()
            .filter(|c| c.papel == Papel::Fila)
            .map(|c| c.rotulo.as_str())
            .collect();
        assert_eq!(
            laterales,
            ["Wi-Fi", "Bluetooth", "Sonido", "Pantallas", "Teclado"]
        );
        let interruptor = |cual_: &str| cual(&v, Papel::Interruptor, cual_).valor.clone();
        assert_eq!(interruptor("Reproducir efectos de sonido"), SI);
        // Con una explicación debajo, su nombre sigue siendo el suyo.
        assert_eq!(interruptor("Sonido al arrancar"), NO);
        assert_eq!(cual(&v, Papel::Lista, "Salida").valor, "Altavoces");
        assert_eq!(cual(&v, Papel::Regulador, "Volumen").valor, "0.5");
        assert_eq!(cual(&v, Papel::Texto, "Nombre").valor, "Mac");
        let de_quien: Vec<_> = v
            .controles
            .iter()
            .filter(|c| c.rotulo == "Conectar")
            .map(|c| (c.papel, c.junto.as_str()))
            .collect();
        assert_eq!(
            de_quien,
            [
                (Papel::Boton, "Teclado de Ana"),
                (Papel::Boton, "Ratón de Ana")
            ]
        );
        assert!(!v.controles.iter().any(|c| c.papel == Papel::Secreto));
        // Se baja por algo del formulario que se ve, no por la barra lateral.
        let por = v.desplaza.as_deref().expect("por dónde");
        assert!(
            v.controles
                .iter()
                .any(|c| c.senal == por && c.papel != Papel::Fila)
        );
    }

    #[test]
    fn un_control_sin_nombre_se_llama_como_el_texto_de_su_linea() {
        let mut dicho = de_verdad();
        for e in dicho["elements"].as_array_mut().expect("elementos") {
            if e["role"] == json!("AXCheckBox") {
                let e = e.as_object_mut().expect("campos");
                for campo in ["title", "label", "description"] {
                    e.remove(campo);
                }
            }
        }
        let v = leer(&dicho, aparte()).expect("se entiende");
        for nombre in [
            "Reproducir efectos de sonido",
            "Sonido al arrancar",
            "Opción 3",
        ] {
            cual(&v, Papel::Interruptor, nombre);
        }
    }

    #[test]
    fn un_campo_de_contrasena_se_ve_y_no_dice_lo_que_lleva() {
        let mut dicho = de_verdad();
        let campo = dicho["elements"].as_array_mut().expect("elementos");
        let campo = campo
            .iter_mut()
            .find(|e| e["role"] == json!("AXTextField"))
            .expect("campo");
        campo["subrole"] = json!("AXSecureTextField");
        campo["value"] = json!("••••");
        let v = leer(&dicho, aparte()).expect("se entiende");
        let secreto = v.controles.iter().find(|c| c.papel == Papel::Secreto);
        let secreto = secreto.expect("está");
        assert_eq!((secreto.rotulo.as_str(), secreto.valor.as_str()), ("", ""));
    }

    #[test]
    fn una_lectura_a_medias_lo_dice_y_una_rara_no_vale() {
        let entera = de_verdad();
        assert!(!leer(&entera, aparte()).expect("se entiende").a_medias);
        for (campo, valor) in [
            ("truncated", json!(true)),
            ("truncated", Value::Null),
            ("observations_truncated", json!(true)),
            ("total_element_count", json!(900)),
            ("returned_element_count", json!(3)),
        ] {
            let mut v = entera.clone();
            v[campo] = valor.clone();
            let leida = leer(&v, aparte()).expect("se entiende");
            assert!(leida.a_medias, "{campo} {valor}");
        }
        for (campo, valor) in [
            ("elements", Value::Null),
            ("elements", json!([])),
            ("observations", Value::Null),
            ("pid", json!("40")),
            ("pid", json!(1_u64 << 40)),
            ("window_id", json!(-1)),
        ] {
            let mut v = entera.clone();
            v[campo] = valor.clone();
            assert!(leer(&v, aparte()).is_none(), "{campo} {valor}");
        }
        // Dos que dicen colgar el uno del otro no la dejan dando vueltas.
        let mut circulo = entera;
        circulo["elements"][1]["parent_index"] = json!(2);
        circulo["elements"][1]["role"] = json!("AXGroup");
        circulo["elements"][2]["parent_index"] = json!(1);
        assert!(leer(&circulo, aparte()).is_some());
    }

    /// Una carpeta del Finder en lista: el nombre va en un campo, y lo demás en textos de la misma fila.
    #[test]
    fn una_fila_dice_su_nombre_y_sus_columnas() {
        let fila = |n: u64, y: f64| {
            json!({"role": "AXRow", "depth": 2, "element_index": n, "parent_index": 1, "element_token": format!("s:{n}"),
                "actions": ["AXOpen"], "frame": {"x": 0.0, "y": y, "w": 400.0, "h": 20.0}})
        };
        let campo = |n: u64, de: u64, y: f64, pone: &str| {
            json!({"role": "AXTextField", "depth": 4, "element_index": n, "parent_index": de, "element_token": format!("s:{n}"),
                "value": pone, "actions": ["AXConfirm"], "frame": {"x": 20.0, "y": y, "w": 200.0, "h": 20.0}})
        };
        let texto = |de: u64, x: f64, y: f64, pone: &str| {
            json!({"role": "AXStaticText", "depth": 4, "parent_index": de, "value": pone,
                "frame": {"x": x, "y": y, "w": 80.0, "h": 20.0}})
        };
        let dicho = json!({
            "pid": 40, "window_id": 7, "truncated": false, "total_element_count": 10, "returned_element_count": 10,
            "elements": [
                {"role": "AXWindow", "depth": 0, "element_index": 0, "element_token": "s:0", "title": "Facturas",
                    "frame": {"x": 0.0, "y": 0.0, "w": 400.0, "h": 300.0}},
                {"role": "AXOutline", "depth": 1, "element_index": 1, "parent_index": 0, "element_token": "s:1",
                    "actions": ["AXShowMenu"], "frame": {"x": 0.0, "y": 40.0, "w": 400.0, "h": 200.0}},
                fila(2, 40.0), campo(3, 2, 40.0, "luz.pdf"), fila(4, 60.0),
                {"role": "AXCell", "depth": 3, "element_index": 5, "parent_index": 4, "element_token": "s:5",
                    "title": "Viejas", "actions": ["AXOpen"], "frame": {"x": 20.0, "y": 60.0, "w": 200.0, "h": 20.0}},
                {"role": "AXButton", "depth": 1, "element_index": 6, "parent_index": 0, "element_token": "s:6",
                    "description": "Atrás", "actions": ["AXPress"], "frame": {"x": 5.0, "y": 5.0, "w": 20.0, "h": 20.0}},
                {"role": "AXMenuBarItem", "depth": 1, "element_index": 7, "element_token": "s:7", "title": "Apple"},
                {"role": "AXMenuBarItem", "depth": 1, "element_index": 8, "element_token": "s:8", "title": "Archivo"},
                {"role": "AXImage", "depth": 1, "element_index": 9, "parent_index": 0, "element_token": "s:9",
                    "title": "gas.pdf", "actions": ["AXOpen"], "frame": {"x": 300.0, "y": 260.0, "w": 60.0, "h": 60.0}},
            ],
            "observations": [texto(2, 250.0, 40.0, "84 KB"), texto(4, 250.0, 60.0, "--"),
                texto(0, 10.0, 280.0, "2 ítems")],
        });
        let v = leer(&dicho, aparte()).expect("se entiende");
        let dice: Vec<_> = v
            .controles
            .iter()
            .map(|c| (c.papel, c.rotulo.as_str()))
            .collect();
        assert_eq!(
            dice,
            [
                (Papel::Boton, "Atrás"),
                (Papel::Letrero, "2 ítems"),
                (Papel::Archivo, "gas.pdf"),
                (Papel::Fila, "luz.pdf · 84 KB"),
                (Papel::Fila, "Viejas · --"),
            ]
        );
        assert_eq!(v.menus, ["Archivo"]);
        // Se abre su celda, que es la que sabe hacerlo; se elige la fila.
        let abre = |c: &Control, toque| {
            pedido(&v, Some(c), &toque).map(|(_, en)| en["element_token"].clone())
        };
        assert_eq!(abre(&v.controles[4], Toque::Abrir), Some(json!("s:5")));
        assert_eq!(abre(&v.controles[4], Toque::Pulsar), Some(json!("s:4")));
    }

    /// Medido: por un interruptor que ha quedado debajo de la barra de título, la ventana no sube.
    #[test]
    fn se_baja_por_lo_que_esta_mas_cerca_del_centro() {
        let dicho = de_verdad();
        let v = leer(&dicho, aparte()).expect("se entiende");
        let por = v.desplaza.expect("por dónde");
        let alto = |e: &Value| {
            let [_, y, _, l] = marco(e).expect("marco");
            y + l / 2.0
        };
        let todos = dicho["elements"].as_array().expect("elementos");
        let suyo = todos.iter().find(|e| e["element_token"] == json!(por));
        let [_, y, _, l] = marco(&todos[0]).expect("ventana");
        let lejos = (alto(suyo.expect("está")) - y - l / 2.0).abs();
        assert!(lejos < l / 4.0, "{lejos} de {l}");
    }

    /// Bajar no se pregunta nunca, así que no puede ir por algo a lo que le cambie el valor.
    #[test]
    fn no_se_baja_por_un_control_que_tiene_valor() {
        let mut dicho = de_verdad();
        let senal = leer(&dicho, aparte()).and_then(|v| v.desplaza);
        let senal = json!(senal.expect("por dónde"));
        // Ese pasa a ser un regulador.
        for e in dicho["elements"].as_array_mut().expect("elementos") {
            if e["element_token"] == senal {
                e["role"] = json!("AXSlider");
            }
        }
        let v = leer(&dicho, aparte()).expect("se entiende");
        let por = v.desplaza.as_deref().expect("por otro");
        assert_ne!(json!(por), senal);
        let suyo = v.controles.iter().find(|c| c.senal == por).expect("está");
        assert!(!matches!(
            suyo.papel,
            Papel::Regulador | Papel::Lista | Papel::Texto
        ));
        // Si solo hay de esos, no se baja.
        for e in dicho["elements"].as_array_mut().expect("elementos") {
            let papel = e["role"].as_str().unwrap_or_default();
            if ["AXCheckBox", "AXButton"].contains(&papel) {
                e["role"] = json!("AXSlider");
            }
        }
        let v = leer(&dicho, aparte()).expect("se entiende");
        assert_eq!(v.desplaza, None);
        assert_eq!(pedido(&v, None, &Toque::Abajo), None);
    }

    /// Los Ajustes de macOS 27.2: sin título, y cada apartado, un botón dentro de una fila que no dice nada.
    #[test]
    fn un_apartado_que_es_un_boton_se_lee_como_su_fila() {
        let e = |n: u64, de: u64, papel: &str, nombre: &str, elegido: bool| {
            json!({"role": papel, "depth": 2, "element_index": n, "parent_index": de, "element_token": format!("s:{n}"),
                "description": nombre, "selected": elegido, "actions": ["AXPress"],
                "frame": {"x": 0.0, "y": 30.0 * n as f64, "w": 200.0, "h": 30.0}})
        };
        let fila = |n, elegido| e(n, 1, "AXRow", "", elegido);
        let dicho = json!({
            "pid": 40, "window_id": 7, "truncated": false, "total_element_count": 7, "returned_element_count": 7,
            "observations": [],
            "elements": [
                {"role": "AXWindow", "depth": 0, "element_index": 0, "element_token": "s:0"},
                {"role": "AXOutline", "depth": 1, "element_index": 1, "parent_index": 0, "element_token": "s:1"},
                fila(2, false), e(3, 2, "AXButton", "Sonido", false),
                fila(4, true), e(5, 4, "AXButton", "Aspecto", false),
                e(6, 0, "AXButton", "Oscuro", true),
            ],
        });
        let v = leer(
            &dicho,
            Aparte {
                titulo: String::new(),
                ..aparte()
            },
        )
        .expect("se entiende");
        assert_eq!(v.titulo, "Aspecto");
        let sonido = cual(&v, Papel::Fila, "Sonido");
        assert_eq!(sonido.senal, "s:3", "se pulsa el botón");
        assert!(cual(&v, Papel::Boton, "Oscuro").elegido);
        assert_eq!(v.controles.len(), 3, "{:?}", v.controles);
    }

    #[test]
    fn un_boton_que_no_se_repite_es_el_mismo_aunque_cambie_lo_de_al_lado() {
        let mut dicho = de_verdad();
        let quita = |e: &Value| e["element_index"] == json!(13);
        let solo = dicho["elements"].as_array_mut().expect("elementos");
        solo.retain(|e| !quita(e));
        let v = leer(&dicho, aparte()).expect("se entiende");
        assert_eq!(cual(&v, Papel::Boton, "Conectar").junto, "");
        // Y lo de al lado no se pierde: puede ser el cuerpo de un correo encima de «Responder».
        cual(&v, Papel::Letrero, "Teclado de Ana");
    }

    #[test]
    fn en_una_web_se_escribe_encima_y_fuera_se_pone() {
        let v = leer(&de_verdad(), aparte()).expect("se entiende");
        let mut campo = cual(&v, Papel::Texto, "Nombre").clone();
        let pone = |c: &Control, valor: &str| {
            let hechos = pedidos(&v, Some(c), &Toque::Poner(valor.into()));
            hechos.iter().map(|(n, _)| *n).collect::<Vec<_>>()
        };
        assert_eq!(pone(&campo, "Ana"), ["set_value"]);
        // Lleva «Mac» escrito: primero, al final.
        let detras = pedidos(&v, Some(&campo), &Toque::Escribir("x".into()));
        assert_eq!(detras.len(), 2, "{detras:?}");
        assert_eq!((detras[0].0, detras[1].0), ("press_key", "type_text"));
        campo.en_web = true;
        assert_eq!(pone(&campo, "Ana"), ["press_key", "type_text"]);
        assert_eq!(pone(&campo, ""), ["press_key", "press_key"]);
    }

    #[test]
    fn se_toca_por_la_senal_y_nunca_por_coordenadas_ni_delante() {
        let mut v = leer(&de_verdad(), aparte()).expect("se entiende");
        let c = Some(cual(&v, Papel::Lista, "Salida").clone());
        let casos = [
            (pedido(&v, c.as_ref(), &Toque::Pulsar), "click"),
            (
                pedido(&v, c.as_ref(), &Toque::Poner("Altavoces".into())),
                "set_value",
            ),
            (pedido(&v, None, &Toque::Abajo), "scroll"),
        ];
        for (hecho, esperado) in casos {
            let (nombre, en) = hecho.expect("se puede");
            assert_eq!(nombre, esperado);
            for vedado in ["x", "y", "delivery_mode", "pid", "window_id"] {
                assert!(en[vedado].is_null(), "{nombre}: {en}");
            }
            assert!(en["element_token"].is_string(), "{nombre}: {en}");
        }
        // Sin nada a la vista no se manda a la ventana: allí es una tecla, y puede llevar a otro panel.
        v.desplaza = None;
        assert_eq!(pedido(&v, None, &Toque::Abajo), None);
    }
}
