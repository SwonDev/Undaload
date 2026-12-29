//! Los dibujos de LibreOffice, `.odg`: cada página, figura a figura. Lo que se calcula con fórmulas también, que así van las
//! flechas, las nubes y los bocadillos.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;

use crate::arbol::{self, IGUAL, Matriz, Nodo, junta, numeros};
use crate::dibujos::{self, Hoja, Lado, Letra, Parrafo, en_svg, n};
use crate::paquete::{Paquete, junto_a};
use crate::{Falla, Fuente, Res};

const MAX_FIGURAS: usize = 200_000;
const MAX_HONDO: usize = 32;
/// Lo que ocupa una imagen de dentro.
const MAX_IMAGEN: u64 = 64 << 20;
/// Lo que tarda como mucho una figura en calcularse, en pasos.
const MAX_PASOS: usize = 20_000;

pub(crate) fn leer(fuente: &mut dyn Fuente) -> Res<Vec<Hoja>> {
    let mut cabeza = [0; 4];
    fuente.rewind()?;
    fuente.read_exact(&mut cabeza)?;
    fuente.rewind()?;
    if cabeza != *b"PK\x03\x04" {
        // El de un solo archivo.
        let mut todo = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(fuente, crate::MAX_TEXTO as u64),
            &mut todo,
        )?;
        let marcado = crate::texto::descifrar_marcado(&todo);
        let raiz = arbol::leer(&marcado, true)?;
        return Dibujante::nuevo(None, &[&raiz]).todo(&raiz);
    }
    let mut p = Paquete::abrir(fuente)?;
    if p.texto("META-INF/manifest.xml")
        .is_ok_and(|m| m.contains("encryption-data"))
    {
        return Err(Falla::ConClave);
    }
    let marcado = p.texto("content.xml")?;
    let estilos = p.texto("styles.xml").unwrap_or_default();
    let raiz = arbol::leer(&marcado, true)?;
    let estilos = arbol::leer(&estilos, true).ok();
    // Los del propio dibujo mandan: los dos numeran los suyos igual.
    let de: Vec<&Nodo<'_>> = estilos.iter().chain([&raiz]).collect();
    Dibujante::nuevo(Some(&mut p), &de).todo(&raiz)
}

/// «2.54cm», en puntos.
fn largo(t: &str) -> Option<f64> {
    let t = t.trim();
    let hasta = t
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(t.len());
    let k = match &t[hasta..] {
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "in" | "inch" => 72.0,
        "pt" => 1.0,
        "pc" => 12.0,
        "px" => 0.75,
        "" => 72.0 / 2540.0,
        _ => return None,
    };
    let x = t[..hasta].trim().parse::<f64>().ok()?;
    x.is_finite().then_some((x * k).clamp(-1e6, 1e6))
}

fn mide(nodo: &Nodo<'_>, cual: &str) -> Option<f64> {
    largo(&nodo.dice(cual)?)
}

fn cien(t: &str) -> Option<f64> {
    let x = t.trim().strip_suffix('%')?.trim().parse::<f64>().ok()?;
    x.is_finite().then_some(x / 100.0)
}

/// Un estilo: de quién hereda y lo que dice.
struct Estilo<'a> {
    padre: Option<String>,
    dice: Vec<&'a Nodo<'a>>,
}

struct Dibujante<'a, 'p, 'f> {
    p: Option<&'p mut Paquete<'f>>,
    estilos: HashMap<(String, String), Estilo<'a>>,
    /// Degradados, rayas, imágenes de relleno y puntas de flecha, por su nombre.
    definidos: HashMap<(String, String), &'a Nodo<'a>>,
    /// Las páginas de fondo y cuánto miden.
    fondos: HashMap<String, &'a Nodo<'a>>,
    papeles: HashMap<String, &'a Nodo<'a>>,
    imagenes: HashMap<String, Option<String>>,
    figuras: usize,
    /// Para dar nombre a lo que se define en cada página.
    van: usize,
}

/// Lo que se va escribiendo de una página.
#[derive(Default)]
struct Pagina {
    dentro: String,
    defs: String,
}

impl<'a, 'p, 'f> Dibujante<'a, 'p, 'f> {
    fn nuevo(p: Option<&'p mut Paquete<'f>>, de: &[&'a Nodo<'a>]) -> Self {
        let mut d = Self {
            p,
            estilos: HashMap::new(),
            definidos: HashMap::new(),
            fondos: HashMap::new(),
            papeles: HashMap::new(),
            imagenes: HashMap::new(),
            figuras: 0,
            van: 0,
        };
        for raiz in de {
            for grupo in &raiz.hijos {
                if !matches!(
                    &*grupo.nombre,
                    "styles" | "automatic-styles" | "master-styles"
                ) {
                    continue;
                }
                for e in &grupo.hijos {
                    d.apuntar(e);
                }
            }
        }
        d
    }

    fn apuntar(&mut self, e: &'a Nodo<'a>) {
        let nombre = || e.dice("name").unwrap_or_default();
        match &*e.nombre {
            "style" | "default-style" => {
                let clave = (e.dice("family").unwrap_or_default(), nombre());
                let suyo = Estilo {
                    padre: e.dice("parent-style-name"),
                    dice: e.hijos.iter().collect(),
                };
                self.estilos.insert(clave, suyo);
            }
            "page-layout" | "page-master" => {
                self.papeles.insert(nombre(), e);
            }
            "master-page" => {
                self.fondos.insert(nombre(), e);
            }
            "gradient" | "stroke-dash" | "fill-image" | "marker" | "hatch" | "opacity" => {
                self.definidos.insert((e.nombre.to_string(), nombre()), e);
            }
            _ => {}
        }
    }

    /// Lo que dice un estilo, o de quien hereda, o el de serie de su familia.
    fn prop(&self, familia: &str, nombre: &str, cual: &str) -> Option<String> {
        let mut va = Some(nombre.to_owned());
        for _ in 0..32 {
            let Some(este) = va.take() else { break };
            let Some(e) = self.estilos.get(&(familia.to_owned(), este)) else {
                break;
            };
            if let Some(v) = e.dice.iter().find_map(|n| n.dice(cual)) {
                return Some(v);
            }
            va.clone_from(&e.padre);
        }
        let serie = self.estilos.get(&(familia.to_owned(), String::new()))?;
        serie.dice.iter().find_map(|n| n.dice(cual))
    }

    fn todo(mut self, raiz: &'a Nodo<'a>) -> Res<Vec<Hoja>> {
        let cuerpo = raiz.hijo("body").ok_or(Falla::Danado)?;
        // En los de antes las páginas cuelgan del cuerpo.
        let suyo = cuerpo
            .hijo("drawing")
            .or_else(|| cuerpo.hijo("presentation"))
            .unwrap_or(cuerpo);
        let mut hojas = Vec::new();
        let mut ocupa = 0;
        for pagina in suyo.todos("page") {
            let mut va = Pagina::default();
            let fondo = pagina
                .dice("master-page-name")
                .and_then(|f| self.fondos.get(&f).copied());
            let papel = fondo
                .and_then(|f| {
                    f.dice("page-layout-name")
                        .or_else(|| f.dice("page-master-name"))
                })
                .and_then(|l| self.papeles.get(&l).copied())
                .and_then(|l| l.hijos.iter().find(|h| h.nombre.ends_with("properties")));
            let lado = |cual, si_no| papel.and_then(|p| mide(p, cual)).unwrap_or(si_no);
            let (ancho, alto) = (lado("page-width", 595.0), lado("page-height", 842.0));
            let estilo = pagina.dice("style-name").unwrap_or_default();
            let suyo_fondo = fondo.and_then(|f| f.dice("style-name")).unwrap_or_default();
            for e in [&estilo, &suyo_fondo] {
                if self
                    .prop("drawing-page", e, "fill")
                    .is_some_and(|f| f != "none")
                {
                    let relleno = self.relleno(&mut va, "drawing-page", e);
                    let _ = write!(
                        va.dentro,
                        r#"<rect width="{}" height="{}" {relleno}/>"#,
                        n(ancho),
                        n(alto)
                    );
                    break;
                }
            }
            let se_ve = self.prop("drawing-page", &estilo, "background-objects-visible");
            if let Some(f) = fondo.filter(|_| se_ve.as_deref() != Some("false")) {
                for figura in &f.hijos {
                    // Los huecos de una plantilla no se imprimen.
                    if figura.dice("placeholder").as_deref() != Some("true")
                        && figura.dice("class").is_none()
                    {
                        self.figura(&mut va, figura, 0)?;
                    }
                }
            }
            for figura in &pagina.hijos {
                self.figura(&mut va, figura, 0)?;
            }
            let dentro = format!("<defs>{}</defs>{}", va.defs, va.dentro);
            ocupa += dentro.len();
            if ocupa > dibujos::MAX_TODO {
                return Err(Falla::Demasiado);
            }
            hojas.push(dibujos::hoja(ancho, alto, &dentro));
            if hojas.len() > dibujos::MAX_PAGINAS {
                return Err(Falla::Demasiado);
            }
        }
        dibujos::mide(&hojas)?;
        Ok(hojas)
    }

    fn figura(&mut self, va: &mut Pagina, f: &'a Nodo<'a>, hondo: usize) -> Res<()> {
        self.figuras += 1;
        if self.figuras > MAX_FIGURAS || hondo > MAX_HONDO || va.dentro.len() > dibujos::MAX_TODO {
            return Err(Falla::Demasiado);
        }
        if f.dice("visibility")
            .is_some_and(|v| v == "hidden" || v == "collapse")
        {
            return Ok(());
        }
        // Un enlace envuelve a la figura que lo lleva.
        if matches!(&*f.nombre, "g" | "a") {
            va.dentro.push_str("<g>");
            for h in &f.hijos {
                self.figura(va, h, hondo + 1)?;
            }
            va.dentro.push_str("</g>");
            return Ok(());
        }
        let (familia, estilo) = match f.dice("style-name") {
            Some(e)
                if self
                    .estilos
                    .contains_key(&("graphic".to_owned(), e.clone())) =>
            {
                ("graphic", e)
            }
            Some(e)
                if self
                    .estilos
                    .contains_key(&("graphics".to_owned(), e.clone())) =>
            {
                ("graphics", e)
            }
            Some(e)
                if self
                    .estilos
                    .contains_key(&("presentation".to_owned(), e.clone())) =>
            {
                ("presentation", e)
            }
            _ => ("graphic", String::new()),
        };
        let caja = [
            mide(f, "x").unwrap_or(0.0),
            mide(f, "y").unwrap_or(0.0),
            mide(f, "width").unwrap_or(0.0).abs(),
            mide(f, "height").unwrap_or(0.0).abs(),
        ];
        let gira = f.dice("transform").and_then(|t| transforma(&t));
        if let Some(m) = gira {
            let _ = write!(va.dentro, r#"<g transform="{}">"#, en_svg(m));
        }
        self.forma(va, f, familia, &estilo, caja)?;
        if gira.is_some() {
            va.dentro.push_str("</g>");
        }
        Ok(())
    }

    fn forma(
        &mut self,
        va: &mut Pagina,
        f: &'a Nodo<'a>,
        familia: &str,
        estilo: &str,
        caja: [f64; 4],
    ) -> Res<()> {
        let [x, y, w, h] = caja;
        let mut del_texto = caja;
        // Cada trazo, con si se rellena y si lleva raya.
        let mut trazos: Vec<(String, bool, bool)> = Vec::new();
        match &*f.nombre {
            "rect" => trazos.push((
                rectangulo(caja, mide(f, "corner-radius").unwrap_or(0.0)),
                true,
                true,
            )),
            "circle" | "ellipse" => {
                let grados = |cual| f.numero(cual);
                let clase = f.dice("kind").unwrap_or_default();
                let trazo = match (&*clase, grados("start-angle"), grados("end-angle")) {
                    ("section" | "cut" | "arc", Some(a), Some(b)) => {
                        trozo_de_elipse(caja, a, b, &clase)
                    }
                    _ => elipse(caja),
                };
                trazos.push((trazo, clase != "arc", true));
            }
            "line" => {
                let de = |cual| mide(f, cual).unwrap_or(0.0);
                let (a, b) = ([de("x1"), de("y1")], [de("x2"), de("y2")]);
                del_texto = [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    (a[0] - b[0]).abs(),
                    (a[1] - b[1]).abs(),
                ];
                trazos.push((
                    format!("M{} {}L{} {}", n(a[0]), n(a[1]), n(b[0]), n(b[1])),
                    false,
                    true,
                ));
            }
            "polyline" | "polygon" => {
                let puntos = numeros(&f.dice("points").unwrap_or_default());
                let m = de_su_caja(f, caja);
                let mut d = String::new();
                for (i, p) in puntos.as_chunks::<2>().0.iter().enumerate() {
                    let q = lleva(m, *p);
                    let _ = write!(
                        d,
                        "{}{} {}",
                        if i == 0 { 'M' } else { 'L' },
                        n(q[0]),
                        n(q[1])
                    );
                }
                let cierra = f.nombre == "polygon";
                if cierra {
                    d.push('Z');
                }
                trazos.push((d, cierra, true));
            }
            "path" | "connector" => {
                let Some(d) = f.dice("d") else {
                    let de = |cual| mide(f, cual).unwrap_or(0.0);
                    trazos.push((
                        format!(
                            "M{} {}L{} {}",
                            n(de("x1")),
                            n(de("y1")),
                            n(de("x2")),
                            n(de("y2"))
                        ),
                        false,
                        true,
                    ));
                    self.pintar(va, familia, estilo, &trazos, caja);
                    return Ok(());
                };
                let mut t = crate::xps::Trazo::default();
                let m = if f.nombre == "connector" {
                    // El de un conector va en centésimas de milímetro y en su sitio, diga lo que diga su caja.
                    let k = 72.0 / 2540.0;
                    [k, 0.0, 0.0, k, 0.0, 0.0]
                } else {
                    de_su_caja(f, caja)
                };
                t.seguir(&d);
                let d = t.en_svg(m);
                let cierra = d.contains('Z');
                trazos.push((d, cierra || f.nombre == "path", true));
            }
            "custom-shape" => {
                if let Some(g) = f.hijo("enhanced-geometry") {
                    let (suyos, donde) = Calculada::nueva(g, caja).trazos();
                    trazos = suyos;
                    del_texto = donde.unwrap_or(caja);
                }
            }
            "frame" | "image" | "text-box" => {
                if !estilo.is_empty() {
                    let marco = [(rectangulo(caja, 0.0), true, true)];
                    self.pintar(va, familia, estilo, &marco, caja);
                }
                let suyos: Vec<&'a Nodo<'a>> = if f.nombre == "frame" {
                    f.hijos.iter().collect()
                } else {
                    vec![f]
                };
                for s in suyos {
                    match &*s.nombre {
                        "image" => {
                            if self.imagen(va, s, caja) {
                                break;
                            }
                        }
                        "text-box" => {
                            self.texto(va, s, familia, estilo, caja);
                            break;
                        }
                        "table" => {
                            self.tabla(va, s, caja);
                            break;
                        }
                        _ => {}
                    }
                }
                return Ok(());
            }
            "caption" | "measure" | "control" => {
                if w > 0.0 && h > 0.0 {
                    trazos.push((rectangulo([x, y, w, h], 0.0), true, true));
                }
            }
            _ => return Ok(()),
        }
        self.pintar(va, familia, estilo, &trazos, caja);
        self.texto(va, f, familia, estilo, del_texto);
        Ok(())
    }

    /// El relleno de un estilo, en atributos.
    fn relleno(&mut self, va: &mut Pagina, familia: &str, estilo: &str) -> String {
        let p = |cual: &str| self.prop(familia, estilo, cual);
        let claro = p("fill-color").and_then(|c| dibujos::color(&c));
        let opaco = p("draw:opacity")
            .and_then(|o| cien(&o))
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let de = |color: &str| {
            let mut s = format!(r#"fill="{color}""#);
            if opaco < 1.0 {
                let _ = write!(s, r#" fill-opacity="{opaco:.3}""#);
            }
            s
        };
        match p("fill").as_deref() {
            Some("none") => r#"fill="none""#.to_owned(),
            Some("gradient") => {
                let suyo = p("fill-gradient-name")
                    .and_then(|g| self.definidos.get(&("gradient".to_owned(), g)).copied());
                let Some(g) = suyo else {
                    return de(claro.as_deref().unwrap_or("#cccccc"));
                };
                self.van += 1;
                let id = format!("g{}", self.van);
                va.defs.push_str(&degradado(g, &id));
                de(&format!("url(#{id})"))
            }
            // Con una imagen lo pinta [`Self::con_imagen`]; si no se puede, de su color.
            Some("bitmap") => de(claro.as_deref().unwrap_or("#cccccc")),
            Some("hatch") => {
                let suyo = p("fill-hatch-name")
                    .and_then(|i| self.definidos.get(&("hatch".to_owned(), i)).copied())
                    .and_then(|i| dibujos::color(&i.dice("color")?));
                let mut s = de(suyo.as_deref().unwrap_or("#808080"));
                s.push_str(r#" fill-opacity="0.3""#);
                s
            }
            Some("solid") => de(claro.as_deref().unwrap_or("#729fcf")),
            _ if claro.is_some() => de(claro.as_deref().unwrap_or_default()),
            _ => r#"fill="none""#.to_owned(),
        }
    }

    /// Un relleno con una imagen, estirada o repetida, recortada por su figura. Dice si se ha podido.
    fn con_imagen(
        &mut self,
        va: &mut Pagina,
        familia: &str,
        estilo: &str,
        d: &str,
        caja: [f64; 4],
    ) -> bool {
        const VECES: f64 = 400.0;
        if self.prop(familia, estilo, "fill").as_deref() != Some("bitmap") {
            return false;
        }
        let nombre = self.prop(familia, estilo, "fill-image-name");
        let suya = nombre.and_then(|i| self.definidos.get(&("fill-image".to_owned(), i)).copied());
        let Some(suya) = suya.and_then(|i| self.dato(i)) else {
            return false;
        };
        let p = |cual: &str| self.prop(familia, estilo, cual);
        let lado = |cual: &str, si_no: f64| {
            let suyo = p(cual).and_then(|t| largo(&t)).filter(|x| *x > 1.0);
            suyo.unwrap_or(si_no)
        };
        let (mut w, mut h) = (caja[2].max(1.0), caja[3].max(1.0));
        if p("repeat").as_deref() != Some("stretch") {
            let (una, otra) = (lado("fill-image-width", w), lado("fill-image-height", h));
            if (w / una).ceil() * (h / otra).ceil() <= VECES {
                (w, h) = (una, otra);
            }
        }
        self.van += 1;
        let id = format!("r{}", self.van);
        let _ = write!(va.defs, r#"<clipPath id="{id}"><path d="{d}"/></clipPath>"#);
        let _ = write!(va.dentro, r#"<g clip-path="url(#{id})">"#);
        for j in 0..(caja[3] / h).ceil().max(1.0) as usize {
            for i in 0..(caja[2] / w).ceil().max(1.0) as usize {
                let _ = write!(
                    va.dentro,
                    r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" xlink:href="{suya}"/>"#,
                    n(caja[0] + i as f64 * w),
                    n(caja[1] + j as f64 * h),
                    n(w),
                    n(h)
                );
            }
        }
        va.dentro.push_str("</g>");
        true
    }

    fn pintar(
        &mut self,
        va: &mut Pagina,
        familia: &str,
        estilo: &str,
        trazos: &[(String, bool, bool)],
        caja: [f64; 4],
    ) {
        if trazos.iter().all(|t| t.0.is_empty()) {
            return;
        }
        let relleno = if trazos.iter().any(|t| t.1) {
            self.relleno(va, familia, estilo)
        } else {
            r#"fill="none""#.to_owned()
        };
        let p = |cual: &str| self.prop(familia, estilo, cual);
        let clase = p("stroke").unwrap_or_else(|| "solid".to_owned());
        let grueso = p("stroke-width")
            .and_then(|g| largo(&g))
            .unwrap_or(0.0)
            .max(0.35);
        let mut raya = String::new();
        if clase == "none" {
            raya.push_str(r#"stroke="none""#);
        } else {
            let color = p("stroke-color").and_then(|c| dibujos::color(&c));
            let _ = write!(
                raya,
                r#"stroke="{}" stroke-width="{}""#,
                color.as_deref().unwrap_or("#000000"),
                n(grueso)
            );
            let opaco = p("stroke-opacity").and_then(|o| cien(&o)).unwrap_or(1.0);
            if opaco < 1.0 {
                let _ = write!(raya, r#" stroke-opacity="{:.3}""#, opaco.max(0.0));
            }
            let une = match p("stroke-linejoin").as_deref() {
                Some("miter") => "miter",
                Some("bevel") => "bevel",
                _ => "round",
            };
            let _ = write!(raya, r#" stroke-linejoin="{une}""#);
            if let Some(acaba) = p("stroke-linecap").filter(|a| a == "round" || a == "square") {
                let _ = write!(raya, r#" stroke-linecap="{acaba}""#);
            }
            if clase == "dash"
                && let Some(d) = p("stroke-dash")
                    .and_then(|d| self.definidos.get(&("stroke-dash".to_owned(), d)))
            {
                let _ = write!(raya, r#" stroke-dasharray="{}""#, discontinua(d, grueso));
            }
        }
        for (d, llena, con_raya) in trazos.iter().filter(|t| !t.0.is_empty()) {
            let llena = &(*llena && !self.con_imagen(va, familia, estilo, d, caja));
            let _ = write!(
                va.dentro,
                r#"<path d="{d}" fill-rule="evenodd" {} {}/>"#,
                if *llena { &relleno } else { r#"fill="none""# },
                if *con_raya { &raya } else { r#"stroke="none""# },
            );
        }
        // Las puntas, solo en lo que tiene dos extremos.
        if clase == "none" {
            return;
        }
        let p = |cual: &str| self.prop(familia, estilo, cual);
        let color = p("stroke-color").and_then(|c| dibujos::color(&c));
        let color = color.as_deref().unwrap_or("#000000");
        for (marca, mide, al_principio) in [
            ("marker-start", "marker-start-width", true),
            ("marker-end", "marker-end-width", false),
        ] {
            let Some(m) =
                p(marca).and_then(|m| self.definidos.get(&("marker".to_owned(), m)).copied())
            else {
                continue;
            };
            let ancho = p(mide)
                .and_then(|t| largo(&t))
                .unwrap_or(grueso * 3.0)
                .max(1.0);
            for (d, llena, _) in trazos {
                if let Some(punta) = (!llena).then(|| extremo(d, al_principio)).flatten() {
                    va.dentro.push_str(&flecha(m, punta, ancho, color));
                }
            }
        }
    }

    /// Una imagen del paquete, o escrita en el propio XML, ya lista para citarla. Lo de fuera no se pide.
    fn dato(&mut self, i: &Nodo<'_>) -> Option<String> {
        if let Some(escrita) = i.hijo("binary-data") {
            let limpio: String = escrita
                .letras(0)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            let vale = limpio
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b));
            let clase = match limpio.get(..4)? {
                "iVBO" => "png",
                "/9j/" => "jpeg",
                "R0lG" => "gif",
                _ => return None,
            };
            return vale.then(|| format!("data:image/{clase};base64,{limpio}"));
        }
        let cita = i.dice("href")?;
        if crate::epub::es_de_fuera(&cita) {
            return None;
        }
        let ruta = junto_a("", cita.trim_start_matches('#').trim_start_matches("./"));
        if let Some(ya) = self.imagenes.get(&ruta) {
            return ya.clone();
        }
        let suya = self.p.as_mut().and_then(|p| p.leer(&ruta, MAX_IMAGEN).ok());
        let suya = suya.and_then(|b| dibujos::imagen(&b));
        self.imagenes.insert(ruta, suya.clone());
        suya
    }

    fn imagen(&mut self, va: &mut Pagina, i: &Nodo<'_>, [x, y, w, h]: [f64; 4]) -> bool {
        let Some(suya) = self.dato(i) else {
            return false;
        };
        let _ = write!(
            va.dentro,
            r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" xlink:href="{suya}"/>"#,
            n(x),
            n(y),
            n(w),
            n(h)
        );
        true
    }

    fn tabla(&mut self, va: &mut Pagina, t: &'a Nodo<'a>, caja: [f64; 4]) {
        let mide = |d: &Self, familia: &str, nodo: &Nodo<'_>, cual: &str| {
            let suyo = d.prop(familia, &nodo.dice("style-name")?, cual)?;
            largo(&suyo).filter(|x| *x > 0.0)
        };
        let columnas: Vec<Option<f64>> = t
            .todos("table-column")
            .flat_map(|c| {
                let veces = c.numero("number-columns-repeated").unwrap_or(1.0);
                let suya = mide(self, "table-column", c, "column-width");
                std::iter::repeat_n(suya, veces.clamp(1.0, 200.0) as usize)
            })
            .take(500)
            .collect();
        // Las que no dicen lo que miden se reparten la caja.
        let cada = caja[2] / columnas.len().max(1) as f64;
        let columnas: Vec<f64> = columnas.into_iter().map(|c| c.unwrap_or(cada)).collect();
        let cada_fila = caja[3] / t.todos("table-row").count().max(1) as f64;
        let mut y = caja[1];
        for f in t.todos("table-row").take(5000) {
            let alto = mide(self, "table-row", f, "row-height").unwrap_or(cada_fila);
            let (mut x, mut i) = (caja[0], 0);
            for c in &f.hijos {
                let abarca = c
                    .numero("number-columns-spanned")
                    .unwrap_or(1.0)
                    .clamp(1.0, 500.0) as usize;
                let ancho: f64 = columnas.iter().skip(i).take(abarca).sum();
                if c.nombre == "table-cell" {
                    let estilo = c.dice("style-name").unwrap_or_default();
                    let suya = [x, y, ancho, alto];
                    let relleno = self.relleno(va, "table-cell", &estilo);
                    let _ = write!(
                        va.dentro,
                        r##"<path d="{}" {relleno} stroke="#808080" stroke-width="0.5"/>"##,
                        rectangulo(suya, 0.0)
                    );
                    self.texto(va, c, "table-cell", &estilo, suya);
                    x += ancho;
                    i += abarca;
                }
            }
            y += alto;
        }
    }

    /// Los párrafos de una figura, en su caja.
    fn texto(
        &mut self,
        va: &mut Pagina,
        f: &Nodo<'_>,
        familia: &str,
        estilo: &str,
        caja: [f64; 4],
    ) {
        let mut parrafos = Vec::new();
        self.parrafos(f, familia, estilo, 0, &mut parrafos);
        if parrafos
            .iter()
            .all(|p: &Parrafo| p.trozos.iter().all(|t| t.0.trim().is_empty()))
        {
            return;
        }
        let p = |cual: &str| self.prop(familia, estilo, cual);
        let margen = |cual: &str, si_no: f64| {
            let suyo = p(cual).or_else(|| p("padding")).and_then(|t| largo(&t));
            suyo.unwrap_or(si_no)
        };
        let (iz, de) = (margen("padding-left", 7.1), margen("padding-right", 7.1));
        let (ar, ab) = (margen("padding-top", 3.5), margen("padding-bottom", 3.5));
        let alto = match p("textarea-vertical-align")
            .or_else(|| p("vertical-align"))
            .as_deref()
        {
            Some("top") => Lado::Principio,
            Some("bottom") => Lado::Final,
            Some("middle") => Lado::Medio,
            _ if f.nombre == "text-box" => Lado::Principio,
            _ => Lado::Medio,
        };
        let dentro = [
            caja[0] + iz,
            caja[1] + ar,
            (caja[2] - iz - de).max(1.0),
            (caja[3] - ar - ab).max(0.0),
        ];
        let cabe = p("fit-to-size").is_some_and(|c| c != "false")
            || p("shrink-to-fit").as_deref() == Some("true");
        if cabe {
            dibujos::encoger(&mut parrafos, dentro[2], dentro[3].max(1.0));
        }
        let pasa = p("wrap-option").as_deref() != Some("no-wrap") && caja[2] > iz + de + 1.0;
        dibujos::escribir(&mut va.dentro, &parrafos, dentro, alto, pasa);
    }

    fn parrafos(
        &self,
        f: &Nodo<'_>,
        familia: &str,
        estilo: &str,
        hondo: usize,
        salen: &mut Vec<Parrafo>,
    ) {
        for h in &f.hijos {
            match &*h.nombre {
                "p" | "h" => {
                    if salen.len() > MAX_FIGURAS {
                        return;
                    }
                    let suyo = h.dice("style-name").unwrap_or_default();
                    let mut letra = self.letra(familia, estilo, Letra::default());
                    letra = self.letra("paragraph", &suyo, letra);
                    let lado = self
                        .prop("paragraph", &suyo, "text-align")
                        .or_else(|| self.prop(familia, estilo, "text-align"));
                    let mut p = Parrafo {
                        lado: match lado.as_deref() {
                            Some("center") => Lado::Medio,
                            Some("end" | "right") => Lado::Final,
                            _ => Lado::Principio,
                        },
                        sangra: hondo as f64 * 14.0,
                        letra: letra.clone(),
                        trozos: Vec::new(),
                    };
                    if hondo > 0 {
                        p.trozos.push(("• ".to_owned(), letra.clone()));
                    }
                    self.trozos(h, &letra, 0, &mut p.trozos);
                    salen.push(p);
                }
                "list" | "ordered-list" | "unordered-list" => {
                    self.parrafos(h, familia, estilo, (hondo + 1).min(10), salen);
                }
                "list-item" | "list-header" => self.parrafos(h, familia, estilo, hondo, salen),
                _ => {}
            }
        }
    }

    fn trozos(&self, p: &Nodo<'_>, letra: &Letra, hondo: usize, salen: &mut Vec<(String, Letra)>) {
        let poner = |t: &str, salen: &mut Vec<(String, Letra)>| {
            // Los saltos del XML son huecos.
            let junto: String = t.split(['\n', '\r', '\t']).collect::<Vec<_>>().join(" ");
            if !junto.is_empty() {
                salen.push((junto, letra.clone()));
            }
        };
        for (i, h) in p.hijos.iter().enumerate() {
            poner(p.letras(i), salen);
            match &*h.nombre {
                "span" | "a" if hondo < MAX_HONDO => {
                    let suya = h
                        .dice("style-name")
                        .map(|e| self.letra("text", &e, letra.clone()));
                    self.trozos(h, suya.as_ref().unwrap_or(letra), hondo + 1, salen);
                }
                "s" => {
                    let cuantos = h.numero("c").unwrap_or(1.0).clamp(1.0, 200.0) as usize;
                    salen.push((" ".repeat(cuantos), letra.clone()));
                }
                "tab" | "tab-stop" => salen.push(("    ".to_owned(), letra.clone())),
                "line-break" => salen.push(("\n".to_owned(), letra.clone())),
                // Los campos, como el número de la página, llevan escrito lo último que valían.
                _ if hondo < MAX_HONDO => self.trozos(h, letra, hondo + 1, salen),
                _ => {}
            }
        }
        poner(p.letras(p.hijos.len()), salen);
    }

    /// La letra de un estilo, sobre la que ya había.
    fn letra(&self, familia: &str, estilo: &str, mut l: Letra) -> Letra {
        let p = |cual: &str| self.prop(familia, estilo, cual);
        if let Some(f) = p("font-family").or_else(|| p("font-name")) {
            f.trim_matches(['\'', '"', ' ']).clone_into(&mut l.familia);
        }
        if let Some(t) = p("fo:font-size") {
            if let Some(k) = cien(&t) {
                l.cuerpo *= k;
            } else if let Some(c) = largo(&t) {
                l.cuerpo = c;
            }
            l.cuerpo = l.cuerpo.clamp(0.5, 2000.0);
        }
        if let Some(c) = p("fo:color").and_then(|c| dibujos::color(&c)) {
            l.color = c;
        }
        if let Some(g) = p("font-weight") {
            l.negrita = g == "bold" || g.parse::<u32>().is_ok_and(|g| g >= 600);
        }
        if let Some(c) = p("font-style") {
            l.cursiva = c == "italic" || c == "oblique";
        }
        if let Some(s) = p("text-underline-style").or_else(|| p("text-underline")) {
            l.subrayada = s != "none";
        }
        if let Some(s) = p("text-line-through-style").or_else(|| p("text-crossing-out")) {
            l.tachada = s != "none";
        }
        l
    }
}

// ------------------------------------------------------------------------------------------------ figuras

fn lleva(m: Matriz, [x, y]: [f64; 2]) -> [f64; 2] {
    [x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]]
}

/// De las medidas de su `viewBox` a la caja en la que va.
fn de_su_caja(f: &Nodo<'_>, [x, y, w, h]: [f64; 4]) -> Matriz {
    let Ok([vx, vy, vw, vh]) =
        <[f64; 4]>::try_from(numeros(&f.dice("viewBox").unwrap_or_default()))
    else {
        let k = 72.0 / 2540.0;
        return [k, 0.0, 0.0, k, x, y];
    };
    let (kx, ky) = (
        if vw.abs() > 1e-6 { w / vw } else { 1.0 },
        if vh.abs() > 1e-6 { h / vh } else { 1.0 },
    );
    [kx, 0.0, 0.0, ky, x - vx * kx, y - vy * ky]
}

/// «rotate (0.32) translate (2.8cm 4.4cm)»: se aplican por su orden, y se gira al revés que en un SVG.
fn transforma(t: &str) -> Option<Matriz> {
    let mut m = IGUAL;
    let mut hay = false;
    for trozo in t.split(')').take(32) {
        let Some((que, con)) = trozo.split_once('(') else {
            continue;
        };
        let partes: Vec<&str> = con.split([' ', ',']).filter(|p| !p.is_empty()).collect();
        let numero = |i: usize| {
            partes
                .get(i)
                .and_then(|p| p.parse::<f64>().ok())
                .filter(|n| n.is_finite())
        };
        let l = |i: usize| partes.get(i).and_then(|p| largo(p));
        let suya = match que.trim().trim_start_matches(',').trim() {
            "rotate" => {
                let (s, c) = (-numero(0)?).sin_cos();
                [c, s, -s, c, 0.0, 0.0]
            }
            "translate" => [1.0, 0.0, 0.0, 1.0, l(0)?, l(1).unwrap_or(0.0)],
            "scale" => [numero(0)?, 0.0, 0.0, numero(1).or(numero(0))?, 0.0, 0.0],
            "skewX" => [1.0, 0.0, (-numero(0)?).tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, (-numero(0)?).tan(), 0.0, 1.0, 0.0, 0.0],
            "matrix" => [numero(0)?, numero(1)?, numero(2)?, numero(3)?, l(4)?, l(5)?],
            _ => continue,
        };
        m = junta(m, suya);
        hay = true;
    }
    hay.then_some(m)
}

fn rectangulo([x, y, w, h]: [f64; 4], r: f64) -> String {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return format!("M{} {}h{}v{}h{}Z", n(x), n(y), n(w), n(h), n(-w));
    }
    let (ancho, alto) = (n(w - 2.0 * r), n(h - 2.0 * r));
    let (menos_ancho, menos_alto) = (n(2.0 * r - w), n(2.0 * r - h));
    let esquina = |x: &str, y: &str| ["a", &n(r), " ", &n(r), " 0 0 1 ", x, " ", y].concat();
    let (mas, menos) = (n(r), n(-r));
    [
        &format!("M{} {}h{ancho}", n(x + r), n(y)),
        &esquina(&mas, &mas),
        &format!("v{alto}"),
        &esquina(&menos, &mas),
        &format!("h{menos_ancho}"),
        &esquina(&menos, &menos),
        &format!("v{menos_alto}"),
        &esquina(&mas, &menos),
        "Z",
    ]
    .concat()
}

fn elipse([x, y, w, h]: [f64; 4]) -> String {
    let (rx, ry) = (w / 2.0, h / 2.0);
    format!(
        "M{} {}a{rx} {ry} 0 1 0 {w} 0a{rx} {ry} 0 1 0 -{w} 0Z",
        n(x),
        n(y + ry),
        rx = n(rx),
        ry = n(ry),
        w = n(w)
    )
}

/// Los grados van al revés que el reloj y empiezan a la derecha.
fn trozo_de_elipse([x, y, w, h]: [f64; 4], de: f64, a: f64, clase: &str) -> String {
    let (cx, cy, rx, ry) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
    let en = |g: f64| {
        let (s, c) = g.to_radians().sin_cos();
        [cx + rx * c, cy - ry * s]
    };
    let barre = (a - de).rem_euclid(360.0);
    let (p, q) = (en(de), en(a));
    let mut d = format!(
        "M{} {}A{} {} 0 {} 0 {} {}",
        n(p[0]),
        n(p[1]),
        n(rx),
        n(ry),
        u8::from(barre > 180.0),
        n(q[0]),
        n(q[1])
    );
    match clase {
        "section" => {
            let _ = write!(d, "L{} {}Z", n(cx), n(cy));
        }
        "cut" => d.push('Z'),
        _ => {}
    }
    d
}

fn discontinua(d: &Nodo<'_>, grueso: f64) -> String {
    let l = |cual: &str, si_no: f64| {
        let dicho = d.dice(cual);
        let suyo = dicho.and_then(|t| cien(&t).map(|k| k * grueso).or_else(|| largo(&t)));
        suyo.unwrap_or(si_no).max(0.1)
    };
    let hueco = l("distance", grueso * 2.0);
    let mut van = Vec::new();
    for (cuantos, mide) in [("dots1", "dots1-length"), ("dots2", "dots2-length")] {
        let veces = d.numero(cuantos).unwrap_or(0.0).clamp(0.0, 20.0) as usize;
        for _ in 0..veces {
            van.push(n(l(mide, grueso)));
            van.push(n(hueco));
        }
    }
    van.join(" ")
}

fn degradado(g: &Nodo<'_>, id: &str) -> String {
    let c = |cual| g.dice(cual).and_then(|c| dibujos::color(&c));
    let (de, a) = (
        c("start-color").unwrap_or_else(|| "#000000".into()),
        c("end-color").unwrap_or_else(|| "#ffffff".into()),
    );
    let borde = g
        .dice("border")
        .and_then(|b| cien(&b))
        .unwrap_or(0.0)
        .clamp(0.0, 0.99);
    let clase = g.dice("style").unwrap_or_default();
    // Los que traen más de dos colores.
    let mut paradas: Vec<(f64, String)> = g
        .todos("gradient-stop")
        .take(64)
        .filter_map(|p| {
            Some((
                p.numero("offset")?.clamp(0.0, 1.0),
                dibujos::color(&p.dice("color-value")?)?,
            ))
        })
        .collect();
    if paradas.len() < 2 {
        paradas = vec![(0.0, de), (1.0, a)];
    }
    let recta = matches!(&*clase, "linear" | "axial" | "");
    let mut van: Vec<(f64, String)> = if clase == "axial" {
        // Del medio a los dos lados.
        let ida = paradas
            .iter()
            .rev()
            .map(|(o, c)| ((1.0 - o) / 2.0, c.clone()));
        let vuelta = paradas.iter().map(|(o, c)| (0.5 + o / 2.0, c.clone()));
        ida.chain(vuelta).collect()
    } else if recta {
        paradas
            .iter()
            .map(|(o, c)| (borde + o * (1.0 - borde), c.clone()))
            .collect()
    } else {
        // Los redondos empiezan por fuera.
        paradas
            .iter()
            .map(|(o, c)| ((1.0 - o) * (1.0 - borde), c.clone()))
            .collect()
    };
    van.sort_by(|a, b| a.0.total_cmp(&b.0));
    let paradas: String = van
        .iter()
        .map(|(o, c)| format!(r#"<stop offset="{o:.3}" stop-color="{c}"/>"#))
        .collect();
    if recta {
        // En grados, o en décimas los de antes, y al revés que el reloj.
        let dicho = g.dice("angle").unwrap_or_default();
        let grados = match dicho.strip_suffix("deg") {
            Some(g) => g.trim().parse::<f64>().unwrap_or(0.0),
            None => dicho.trim().parse::<f64>().unwrap_or(0.0) / 10.0,
        };
        let (s, c) = (-grados.rem_euclid(360.0)).to_radians().sin_cos();
        let (dx, dy) = (-s / 2.0, c / 2.0);
        return format!(
            r#"<linearGradient id="{id}" x1="{:.3}" y1="{:.3}" x2="{:.3}" y2="{:.3}">{paradas}</linearGradient>"#,
            0.5 - dx,
            0.5 - dy,
            0.5 + dx,
            0.5 + dy
        );
    }
    let centro = |cual| g.dice(cual).and_then(|c| cien(&c)).unwrap_or(0.5);
    format!(
        r#"<radialGradient id="{id}" cx="{:.3}" cy="{:.3}" r="0.71">{paradas}</radialGradient>"#,
        centro("cx"),
        centro("cy")
    )
}

/// Dónde acaba un trazo y hacia dónde apunta, en radianes. Solo si lo que hay ahí es una recta o una curva.
pub(crate) fn extremo(d: &str, al_principio: bool) -> Option<[f64; 3]> {
    if d.contains('Z') {
        return None;
    }
    let mut puntos: Vec<[f64; 2]> = Vec::new();
    for trozo in d
        .split(|c: char| c.is_ascii_alphabetic())
        .filter(|t| !t.is_empty())
    {
        puntos.extend(numeros(trozo).as_chunks::<2>().0);
    }
    if al_principio {
        puntos.reverse();
    }
    let ultimo = *puntos.last()?;
    let antes = puntos
        .iter()
        .rev()
        .find(|p| (p[0] - ultimo[0]).hypot(p[1] - ultimo[1]) > 0.01)?;
    Some([
        ultimo[0],
        ultimo[1],
        (ultimo[1] - antes[1]).atan2(ultimo[0] - antes[0]),
    ])
}

fn flecha(m: &Nodo<'_>, [x, y, hacia]: [f64; 3], ancho: f64, color: &str) -> String {
    let caja = numeros(&m.dice("viewBox").unwrap_or_default());
    let (Ok([vx, vy, vw, _]), Some(d)) = (<[f64; 4]>::try_from(caja), m.dice("d")) else {
        return String::new();
    };
    if vw <= 0.0 {
        return String::new();
    }
    let k = ancho / vw;
    // Apunta hacia arriba, con la punta en medio del borde de arriba.
    let pone = [k, 0.0, 0.0, k, -(vx + vw / 2.0) * k, -vy * k];
    let (s, c) = (hacia + std::f64::consts::FRAC_PI_2).sin_cos();
    let m = junta(pone, [c, s, -s, c, x, y]);
    let mut t = crate::xps::Trazo::default();
    t.seguir(&d);
    format!(r#"<path d="{}" fill="{color}"/>"#, t.en_svg(m))
}

// ------------------------------------------------------------------------------- las que van con fórmulas

/// Una figura que se calcula: sus puntos salen de fórmulas y de los tiradores que se mueven a mano.
struct Calculada<'a> {
    caja: [f64; 4],
    ve: [f64; 4],
    formulas: HashMap<String, String>,
    tiradores: Vec<f64>,
    camino: String,
    espejo: [bool; 2],
    texto: Option<String>,
    hechas: HashMap<String, Option<f64>>,
    pasos: usize,
    _de: std::marker::PhantomData<&'a ()>,
}

/// Los trazos de una figura, cada uno con si se rellena y si lleva raya, y dónde va su texto.
type Trazados = (Vec<(String, bool, bool)>, Option<[f64; 4]>);

impl<'a> Calculada<'a> {
    fn nueva(g: &'a Nodo<'a>, caja: [f64; 4]) -> Self {
        let ve = <[f64; 4]>::try_from(numeros(&g.dice("viewBox").unwrap_or_default()));
        let si = |cual| g.dice(cual).as_deref() == Some("true");
        Self {
            caja,
            ve: ve.unwrap_or([0.0, 0.0, 21600.0, 21600.0]),
            formulas: g
                .todos("equation")
                .take(5000)
                .filter_map(|e| Some((e.dice("name")?, e.dice("formula")?)))
                .collect(),
            tiradores: numeros(&g.dice("modifiers").unwrap_or_default()),
            camino: g.dice("enhanced-path").unwrap_or_default(),
            espejo: [si("mirror-horizontal"), si("mirror-vertical")],
            texto: g.dice("text-areas"),
            hechas: HashMap::new(),
            pasos: 0,
            _de: std::marker::PhantomData,
        }
    }

    fn a_su_sitio(&self) -> Matriz {
        let [x, y, w, h] = self.caja;
        let [vx, vy, vw, vh] = self.ve;
        let (kx, ky) = (
            w / if vw == 0.0 { w.max(1.0) } else { vw },
            h / if vh == 0.0 { h.max(1.0) } else { vh },
        );
        let mut m = [kx, 0.0, 0.0, ky, x - vx * kx, y - vy * ky];
        if self.espejo[0] {
            (m[0], m[4]) = (-kx, x + w + vx * kx);
        }
        if self.espejo[1] {
            (m[3], m[5]) = (-ky, y + h + vy * ky);
        }
        m
    }

    fn valor(&mut self, t: &str, hondo: usize) -> Option<f64> {
        self.pasos += 1;
        if self.pasos > MAX_PASOS || hondo > 64 {
            return None;
        }
        if let Some(f) = t.strip_prefix('?') {
            if let Some(ya) = self.hechas.get(f) {
                return *ya;
            }
            // Mientras se calcula vale nada: una que se llame a sí misma no acaba.
            self.hechas.insert(f.to_owned(), None);
            let formula = self.formulas.get(f)?.clone();
            let suyo = Cuenta {
                de: self,
                b: formula.as_bytes(),
                i: 0,
                hondo: hondo + 1,
            }
            .toda();
            self.hechas.insert(f.to_owned(), suyo);
            return suyo;
        }
        if let Some(i) = t.strip_prefix('$') {
            return Some(
                i.parse::<usize>()
                    .ok()
                    .and_then(|i| self.tiradores.get(i).copied())
                    .unwrap_or(0.0),
            );
        }
        let [vx, vy, vw, vh] = self.ve;
        Some(match t {
            "left" => vx,
            "top" => vy,
            "right" => vx + vw,
            "bottom" => vy + vh,
            "width" => vw,
            "height" => vh,
            "logwidth" => self.caja[2] * 2540.0 / 72.0,
            "logheight" => self.caja[3] * 2540.0 / 72.0,
            "xstretch" | "ystretch" => 0.0,
            "hasstroke" | "hasfill" => 1.0,
            "pi" => std::f64::consts::PI,
            _ => t.parse::<f64>().ok().filter(|n| n.is_finite())?,
        })
    }

    /// Los trazos, cada uno con si se rellena y si lleva raya, y dónde va el texto.
    fn trazos(mut self) -> Trazados {
        let m = self.a_su_sitio();
        let camino = std::mem::take(&mut self.camino);
        let fichas: Vec<&str> = camino
            .split(|c: char| c.is_whitespace() || c == ',')
            .flat_map(partir)
            .filter(|t| !t.is_empty())
            .take(100_000)
            .collect();
        let mut salen = Vec::new();
        let mut t = crate::xps::Trazo::default();
        let (mut llena, mut raya) = (true, true);
        let mut va = [0.0; 2];
        let mut i = 0;
        while i < fichas.len() {
            let orden = fichas[i];
            i += 1;
            let desde = i;
            while i < fichas.len() && !es_orden(fichas[i]) {
                i += 1;
            }
            let con: Vec<f64> = (desde..i)
                .map(|j| self.valor(fichas[j], 0).unwrap_or(0.0))
                .collect();
            self.orden(orden, &con, &mut t, &mut va);
            match orden {
                "F" => llena = false,
                "S" => raya = false,
                "N" => {
                    salen.push((std::mem::take(&mut t).en_svg(m), llena, raya));
                    (llena, raya) = (true, true);
                }
                _ => {}
            }
        }
        salen.push((t.en_svg(m), llena, raya));
        salen.retain(|s| !s.0.is_empty());
        let texto = self.texto.take().and_then(|t| {
            let suyas: Vec<f64> = t
                .split_whitespace()
                .take(4)
                .filter_map(|t| self.valor(t, 0))
                .collect();
            let [a, b, c, d] = suyas[..] else { return None };
            let (p, q) = (lleva(m, [a, b]), lleva(m, [c, d]));
            Some([
                p[0].min(q[0]),
                p[1].min(q[1]),
                (p[0] - q[0]).abs(),
                (p[1] - q[1]).abs(),
            ])
        });
        (salen, texto)
    }

    fn orden(&self, orden: &str, con: &[f64], t: &mut crate::xps::Trazo, va: &mut [f64; 2]) {
        let pares = con.as_chunks::<2>().0;
        match orden {
            "M" => {
                for (i, p) in pares.iter().enumerate() {
                    if i == 0 {
                        t.mover(*p)
                    } else {
                        t.recta(*p)
                    }
                    *va = *p;
                }
            }
            "L" => {
                for p in pares {
                    t.recta(*p);
                    *va = *p;
                }
            }
            "C" => {
                for c in pares.as_chunks::<3>().0 {
                    t.curva(c[0], c[1], c[2]);
                    *va = c[2];
                }
            }
            "Q" => {
                for c in pares.as_chunks::<2>().0 {
                    t.cuadratica(*va, c[0], c[1]);
                    *va = c[1];
                }
            }
            "Z" => t.cerrar(),
            // Un cuarto de elipse, saliendo a lo ancho o a lo alto, y cambiando en cada uno.
            "X" | "Y" => {
                const K: f64 = 0.552_284_75;
                for (i, p) in pares.iter().enumerate() {
                    let a_lo_ancho = (orden == "X") == (i % 2 == 0);
                    let d = [p[0] - va[0], p[1] - va[1]];
                    let (a, b) = if a_lo_ancho {
                        ([va[0] + d[0] * K, va[1]], [p[0], p[1] - d[1] * K])
                    } else {
                        ([va[0], va[1] + d[1] * K], [p[0] - d[0] * K, p[1]])
                    };
                    t.curva(a, b, *p);
                    *va = *p;
                }
            }
            // Con su centro, sus radios y dos ángulos.
            "T" | "U" => {
                for c in con.as_chunks::<6>().0 {
                    let [cx, cy, rx, ry, de, a] = *c;
                    let en = |g: f64| {
                        let (s, c) = g.to_radians().sin_cos();
                        [cx + rx * c, cy + ry * s]
                    };
                    let p = en(de);
                    if orden == "U" {
                        t.mover(p)
                    } else {
                        t.recta(p)
                    }
                    *va = vuelta(t, [cx, cy], [rx, ry], de, a - de);
                }
            }
            // Dentro de una caja, de un punto a otro, al revés que el reloj o como él.
            "A" | "B" | "W" | "V" => {
                for c in pares.as_chunks::<4>().0 {
                    let (cx, cy) = (
                        f64::midpoint(c[0][0], c[1][0]),
                        f64::midpoint(c[0][1], c[1][1]),
                    );
                    let (rx, ry) = (
                        (c[1][0] - c[0][0]).abs() / 2.0,
                        (c[1][1] - c[0][1]).abs() / 2.0,
                    );
                    let grados = |p: [f64; 2]| {
                        ((p[1] - cy) / ry.max(1e-9))
                            .atan2((p[0] - cx) / rx.max(1e-9))
                            .to_degrees()
                    };
                    let (de, a) = (grados(c[2]), grados(c[3]));
                    let reloj = matches!(orden, "W" | "V");
                    let mut barre = (a - de).rem_euclid(360.0);
                    if !reloj {
                        barre -= 360.0;
                    }
                    let (s, k) = de.to_radians().sin_cos();
                    let p = [cx + rx * k, cy + ry * s];
                    if matches!(orden, "B" | "V") {
                        t.mover(p)
                    } else {
                        t.recta(p)
                    }
                    *va = vuelta(t, [cx, cy], [rx, ry], de, barre);
                }
            }
            // Desde donde está, con sus radios, un ángulo y lo que barre.
            "G" => {
                for c in con.as_chunks::<4>().0 {
                    let [rx, ry, de, barre] = *c;
                    let (s, k) = de.to_radians().sin_cos();
                    let centro = [va[0] - rx * k, va[1] - ry * s];
                    *va = vuelta(t, centro, [rx, ry], de, barre);
                }
            }
            _ => {}
        }
    }
}

/// Un arco de tantos grados desde el punto en el que ya se está. Da dónde acaba.
fn vuelta(t: &mut crate::xps::Trazo, c: [f64; 2], r: [f64; 2], de: f64, barre: f64) -> [f64; 2] {
    let barre = barre.clamp(-720.0, 720.0);
    let trozos = (barre.abs() / 90.0).ceil().max(1.0);
    let paso = (barre / trozos).to_radians();
    let tira = 4.0 / 3.0 * (paso / 4.0).tan();
    let en = |g: f64, s: f64| {
        let (sg, cg) = g.sin_cos();
        [c[0] + r[0] * (cg - s * sg), c[1] + r[1] * (sg + s * cg)]
    };
    let mut g = de.to_radians();
    for _ in 0..trozos as usize {
        t.curva(en(g, tira), en(g + paso, -tira), en(g + paso, 0.0));
        g += paso;
    }
    en(g, 0.0)
}

fn es_orden(t: &str) -> bool {
    t.len() == 1 && t.bytes().all(|b| b.is_ascii_uppercase())
}

/// «M0» son dos cosas; «?f12», una.
fn partir(t: &str) -> Vec<&str> {
    let mut salen = Vec::new();
    let mut desde = 0;
    let b = t.as_bytes();
    for i in 0..b.len() {
        let suelta = b[i].is_ascii_uppercase()
            && (i == 0
                || !b[i - 1].is_ascii_alphanumeric()
                || b[i - 1].is_ascii_uppercase()
                || b[i - 1].is_ascii_digit())
            && !t[desde..i].starts_with('?');
        if suelta {
            salen.push(&t[desde..i]);
            salen.push(&t[i..=i]);
            desde = i + 1;
        }
    }
    salen.push(&t[desde..]);
    salen
}

/// Una cuenta: sumas, productos, paréntesis y unas pocas funciones.
struct Cuenta<'b, 'a> {
    de: &'b mut Calculada<'a>,
    b: &'b [u8],
    i: usize,
    hondo: usize,
}

impl Cuenta<'_, '_> {
    fn toda(mut self) -> Option<f64> {
        self.suma().filter(|n| n.is_finite())
    }

    fn mira(&mut self) -> Option<u8> {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
        self.b.get(self.i).copied()
    }

    fn come(&mut self, c: u8) -> bool {
        let si = self.mira() == Some(c);
        self.i += usize::from(si);
        si
    }

    fn suma(&mut self) -> Option<f64> {
        self.hondo += 1;
        if self.hondo > 64 {
            return None;
        }
        let mut n = self.producto()?;
        loop {
            if self.come(b'+') {
                n += self.producto()?;
            } else if self.come(b'-') {
                n -= self.producto()?;
            } else {
                self.hondo -= 1;
                return Some(n);
            }
        }
    }

    fn producto(&mut self) -> Option<f64> {
        let mut n = self.uno()?;
        loop {
            if self.come(b'*') {
                n *= self.uno()?;
            } else if self.come(b'/') {
                let entre = self.uno()?;
                n = if entre == 0.0 { 0.0 } else { n / entre };
            } else {
                return Some(n);
            }
        }
    }

    fn uno(&mut self) -> Option<f64> {
        let mut signo = 1.0;
        while let Some(c @ (b'-' | b'+')) = self.mira() {
            self.i += 1;
            if c == b'-' {
                signo = -signo;
            }
        }
        if self.come(b'(') {
            let n = self.suma()?;
            return self.come(b')').then_some(signo * n);
        }
        let desde = self.i;
        while self
            .b
            .get(self.i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'?' | b'$' | b'_'))
        {
            self.i += 1;
        }
        let palabra: Range<usize> = desde..self.i;
        let palabra = std::str::from_utf8(&self.b[palabra]).ok()?.to_owned();
        if palabra.is_empty() {
            return None;
        }
        if !self.come(b'(') {
            return self.de.valor(&palabra, self.hondo).map(|n| signo * n);
        }
        let mut con = Vec::new();
        while !self.come(b')') {
            con.push(self.suma()?);
            if !self.come(b',') && self.mira() != Some(b')') {
                return None;
            }
        }
        let uno = || con.first().copied();
        let dos = || con.get(1).copied();
        let n = match &*palabra {
            "abs" => uno()?.abs(),
            "sqrt" => uno()?.max(0.0).sqrt(),
            "sin" => uno()?.sin(),
            "cos" => uno()?.cos(),
            "tan" => uno()?.tan(),
            "atan" => uno()?.atan(),
            "atan2" => uno()?.atan2(dos()?),
            "min" => uno()?.min(dos()?),
            "max" => uno()?.max(dos()?),
            "if" => {
                if uno()? > 0.0 {
                    dos()?
                } else {
                    con.get(2).copied()?
                }
            }
            _ => return None,
        };
        Some(signo * n)
    }
}

#[cfg(test)]
mod pruebas {
    use std::io::Cursor;

    use super::*;

    fn dibujo(estilos: &str, paginas: &str) -> Vec<Hoja> {
        let todo = format!(
            r##"<office:document office:mimetype="application/vnd.oasis.opendocument.graphics"><office:styles><style:default-style style:family="graphic"><style:graphic-properties draw:fill-color="#729fcf" svg:stroke-color="#3465a4"/><style:text-properties fo:font-size="18pt"/></style:default-style></office:styles><office:automatic-styles><style:page-layout style:name="P"><style:page-layout-properties fo:page-width="10in" fo:page-height="5in"/></style:page-layout>{estilos}</office:automatic-styles><office:master-styles><style:master-page style:name="D" style:page-layout-name="P"><draw:rect svg:x="0in" svg:y="0in" svg:width="1in" svg:height="1in"/></style:master-page></office:master-styles><office:body><office:drawing>{paginas}</office:drawing></office:body></office:document>"##
        );
        leer(&mut Cursor::new(todo)).expect("se dibuja")
    }

    #[test]
    fn las_figuras_van_en_su_sitio_con_su_color_y_su_texto() {
        let estilos = r##"<style:style style:name="a" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#ff0000" draw:opacity="50%" draw:stroke="none"/></style:style>
        <style:style style:name="b" style:family="graphic" style:parent-style-name="a"><style:graphic-properties draw:fill="gradient" draw:fill-gradient-name="g"/></style:style>
        <style:style style:name="c" style:family="paragraph"><style:paragraph-properties fo:text-align="center"/><style:text-properties fo:font-weight="bold"/></style:style>"##;
        let hojas = dibujo(
            estilos,
            r##"<draw:page draw:master-page-name="D"><draw:rect draw:style-name="a" svg:x="1in" svg:y="2in" svg:width="3in" svg:height="1in"><text:p text:style-name="c">Hola &lt;mar&gt; <text:span>azul</text:span></text:p></draw:rect>
            <draw:line svg:x1="0cm" svg:y1="0cm" svg:x2="2.54cm" svg:y2="0cm"/><draw:g><draw:ellipse svg:x="0in" svg:y="0in" svg:width="2in" svg:height="1in"/></draw:g>
            <draw:rect draw:transform="rotate (1.5707963) translate (1in 1in)" svg:width="1in" svg:height="1in"/>
            <draw:custom-shape svg:x="1in" svg:y="1in" svg:width="1in" svg:height="1in"><draw:enhanced-geometry svg:viewBox="0 0 100 100" draw:modifiers="25" draw:enhanced-path="M 0 ?f0 L 100 ?f1 Z N" draw:text-areas="0 0 50 50"><draw:equation draw:name="f0" draw:formula="$0 *2+min(1,2)-1"/><draw:equation draw:name="f1" draw:formula="if(?f0 -60,1,right-?f0 )"/></draw:enhanced-geometry></draw:custom-shape></draw:page>
            <draw:page draw:master-page-name="D"/>"##,
        );
        assert_eq!(hojas.len(), 2);
        assert_eq!((hojas[0].ancho, hojas[0].alto), (720.0, 360.0));
        let s = &hojas[0].svg;
        for que in [
            r##"<path d="M72 144h216v72h-216Z" fill-rule="evenodd" fill="#ff0000" fill-opacity="0.500" stroke="none"/>"##,
            // Centrado en su caja, y sin poder abrir otra etiqueta.
            r#"text-anchor="middle""#,
            r##"font-weight="bold">Hola &lt;mar&gt; "##,
            "M0 0L72 0",
            "matrix(0.00000 -1.00000 1.00000 0.00000 72.000 72.000)",
            "M72 108L144 108Z",
        ] {
            assert!(s.contains(que), "falta {que} en {s}");
        }
        // Lo de la plantilla sale en todas.
        assert!(hojas[1].svg.contains("M0 0h72v72h-72Z"));
    }

    #[test]
    fn los_hechos_para_hacer_dano_se_paran() {
        let hojas = dibujo(
            r##"<style:style style:name="a" style:family="graphic" style:parent-style-name="b"/><style:style style:name="b" style:family="graphic" style:parent-style-name="a"/>"##,
            r##"<draw:page><draw:custom-shape draw:style-name="a" svg:width="1e999in" svg:height="1in"><draw:enhanced-geometry draw:enhanced-path="M ?f0 0 L ?f1 NaN T 1 2 3 Z N"><draw:equation draw:name="f0" draw:formula="?f1 +1"/><draw:equation draw:name="f1" draw:formula="?f0 *2"/></draw:enhanced-geometry></draw:custom-shape>
            <draw:frame svg:width="1in" svg:height="1in"><draw:image xlink:href="http://127.0.0.1/a.png"/></draw:frame><draw:frame svg:width="1in" svg:height="1in"><draw:image xlink:href="file:///etc/passwd"/></draw:frame>
            <draw:rect draw:id="&quot;/&gt;&lt;script" svg:width="1in" svg:height="1in"><text:p>&lt;script&gt;</text:p></draw:rect></draw:page>"##,
        );
        let s = &hojas[0].svg;
        for no in ["<image", "http://127", "passwd", "<script", "NaN", "inf"] {
            assert!(!s.contains(no), "{no}: {s}");
        }
        let hondo = format!(
            "<office:document><office:body><draw:page>{}",
            "<draw:g>".repeat(5000)
        );
        assert!(leer(&mut Cursor::new(hondo)).is_err());
        for t in ["((((", "1+", "sqrt(", "f(1)", "1/0", "--3", "if(1,2)"] {
            let nodo = arbol::leer("<a/>", false).expect("uno");
            let mut c = Calculada::nueva(&nodo, [0.0, 0.0, 1.0, 1.0]);
            let _ = Cuenta {
                de: &mut c,
                b: t.as_bytes(),
                i: 0,
                hondo: 0,
            }
            .toda();
        }
    }
}
