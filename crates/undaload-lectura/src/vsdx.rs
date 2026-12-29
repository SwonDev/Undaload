//! Los diagramas de Visio, `.vsdx`: cada página, figura a figura. Casi todas son copias de una plantilla que va en el mismo
//! archivo, y solo dicen lo que cambian. Las fórmulas no se calculan: al lado está siempre lo último que valían.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::arbol::{self, Matriz, Nodo, junta};
use crate::dibujos::{self, Hoja, Lado, Letra, Parrafo, en_svg, n};
use crate::paquete::{Paquete, junto_a};
use crate::xps::Trazo;
use crate::{Falla, Fuente, Res};

const MAX_FIGURAS: usize = 200_000;
const MAX_HONDO: usize = 32;
const MAX_IMAGEN: u64 = 64 << 20;
/// Puntos en una pulgada, que es en lo que mide Visio.
const PUNTOS: f64 = 72.0;

/// Las relaciones de una pieza: qué archivo hay detrás de cada nombre.
fn relaciones(p: &mut Paquete<'_>, de: &str) -> HashMap<String, String> {
    let (carpeta, archivo) = de.rsplit_once('/').unwrap_or(("", de));
    let Ok(marcado) = p.texto(&format!("{carpeta}/_rels/{archivo}.rels")) else {
        return HashMap::new();
    };
    let Ok(raiz) = arbol::leer(&marcado, false) else {
        return HashMap::new();
    };
    raiz.todos("relationship")
        .filter(|r| r.dice("TargetMode").as_deref() != Some("External"))
        .filter_map(|r| Some((r.dice("Id")?, junto_a(de, &r.dice("Target")?))))
        .collect()
}

pub(crate) fn leer(fuente: &mut dyn Fuente) -> Res<Vec<Hoja>> {
    const PAGINAS: &str = "visio/pages/pages.xml";
    const PLANTILLAS: &str = "visio/masters/masters.xml";
    let mut p = Paquete::abrir(fuente)?;
    let indice = p.texto(PAGINAS).map_err(|f| {
        if f == Falla::Demasiado {
            f
        } else {
            Falla::NoEs
        }
    })?;
    let documento = p.texto("visio/document.xml").unwrap_or_default();
    let tema = p.texto("visio/theme/theme1.xml").unwrap_or_default();
    let plantillas = p.texto(PLANTILLAS).unwrap_or_default();
    let de_plantillas = relaciones(&mut p, PLANTILLAS);
    let mut suyas: Vec<(String, String, HashMap<String, String>)> = Vec::new();
    if let Ok(raiz) = arbol::leer(&plantillas, false) {
        for m in raiz.todos("master").take(5000) {
            let ruta = m
                .hijo("rel")
                .and_then(|r| de_plantillas.get(&r.dice("id")?));
            if let (Some(id), Some(ruta)) = (m.dice("ID"), ruta)
                && let Ok(marcado) = p.texto(ruta)
            {
                let citas = relaciones(&mut p, ruta);
                suyas.push((id, marcado, citas));
            }
        }
    }
    let mut d = Dibujante {
        estilos: HashMap::new(),
        plantillas: HashMap::new(),
        colores: colores_del_tema(&tema),
        letras: Vec::new(),
        figuras: 0,
        van: 0,
    };
    let documento = arbol::leer(&documento, false).ok();
    if let Some(doc) = &documento {
        for e in doc
            .hijo("stylesheets")
            .iter()
            .flat_map(|s| s.todos("stylesheet"))
        {
            d.estilos.insert(e.dice("ID").unwrap_or_default(), e);
        }
        d.letras = doc
            .hijo("facenames")
            .iter()
            .flat_map(|f| f.todos("facename"))
            .map(|f| {
                f.dice("NameU")
                    .or_else(|| f.dice("Name"))
                    .unwrap_or_default()
            })
            .collect();
    }
    let arboles: Vec<(&String, Nodo<'_>, &HashMap<String, String>)> = suyas
        .iter()
        .filter_map(|(id, m, r)| Some((id, arbol::leer(m, true).ok()?, r)))
        .collect();
    for (id, raiz, citas) in &arboles {
        d.plantillas.insert(id.as_str(), (raiz, citas));
    }
    let de_paginas = relaciones(&mut p, PAGINAS);
    let raiz = arbol::leer(&indice, false)?;
    let paginas: Vec<&Nodo<'_>> = raiz.todos("page").take(dibujos::MAX_PAGINAS + 1).collect();
    // Las de fondo se pintan debajo de las que las piden, y no salen solas.
    let mut contenidos: HashMap<String, (String, HashMap<String, String>)> = HashMap::new();
    for g in &paginas {
        let ruta = g.hijo("rel").and_then(|r| de_paginas.get(&r.dice("id")?));
        if let (Some(id), Some(ruta)) = (g.dice("ID"), ruta) {
            match p.texto(ruta) {
                Ok(m) => {
                    let citas = relaciones(&mut p, ruta);
                    contenidos.insert(id, (m, citas));
                }
                Err(Falla::Demasiado) => return Err(Falla::Demasiado),
                Err(_) => {}
            }
        }
    }
    let mut arboles: HashMap<&str, (Nodo<'_>, &HashMap<String, String>)> = HashMap::new();
    for (id, (m, citas)) in &contenidos {
        match arbol::leer(m, true) {
            Ok(raiz) => {
                arboles.insert(id, (raiz, citas));
            }
            // Una página rota sale en blanco; una sin fin no se da por leída.
            Err(Falla::Demasiado) => return Err(Falla::Demasiado),
            Err(_) => {}
        }
    }
    let mut hojas = Vec::new();
    let mut ocupa = 0;
    for g in &paginas {
        if g.dice("Background").as_deref() == Some("1") {
            continue;
        }
        let mide = |cual: &str, si_no: f64| {
            let suyo = g.hijo("pagesheet").and_then(|s| celda(s, cual));
            suyo.and_then(|v| v.parse::<f64>().ok())
                .filter(|x| *x > 0.0)
                .unwrap_or(si_no)
        };
        let (ancho, alto) = (
            mide("PageWidth", 8.5) * PUNTOS,
            mide("PageHeight", 11.0) * PUNTOS,
        );
        // De pulgadas hacia arriba a puntos hacia abajo.
        let papel = [PUNTOS, 0.0, 0.0, -PUNTOS, 0.0, alto];
        let mut va = Pagina::default();
        let mut debajo = Vec::new();
        let mut este = g.dice("BackPage");
        while let Some(id) = este.filter(|_| debajo.len() < 8) {
            debajo.push(id.clone());
            let fondo = paginas
                .iter()
                .find(|p| p.dice("ID").as_deref() == Some(&id));
            este = fondo.and_then(|f| f.dice("BackPage"));
        }
        for id in debajo.iter().rev().chain(&g.dice("ID")) {
            if let Some((raiz, citas)) = arboles.get(id.as_str()) {
                for f in raiz.hijo("shapes").iter().flat_map(|s| s.todos("shape")) {
                    d.figura(&mut p, &mut va, f, None, citas, papel, 0)?;
                }
            }
        }
        let dentro = format!("<defs>{}</defs>{}", va.defs, va.dentro);
        ocupa += dentro.len();
        if ocupa > dibujos::MAX_TODO {
            return Err(Falla::Demasiado);
        }
        hojas.push(dibujos::hoja(ancho, alto, &dentro));
    }
    dibujos::mide(&hojas)?;
    Ok(hojas)
}

/// Lo que vale una celda. Lo heredado o lo que pone el tema, nada: se mira en otra parte.
fn celda(de: &Nodo<'_>, cual: &str) -> Option<String> {
    let c = de
        .todos("cell")
        .find(|c| c.dice("N").as_deref() == Some(cual))?;
    c.dice("V").filter(|v| v != "Themed")
}

/// La sección de ese nombre y número.
fn secciones<'b, 'a>(de: &'b Nodo<'a>, cual: &'b str) -> impl Iterator<Item = &'b Nodo<'a>> {
    de.todos("section")
        .filter(move |s| s.dice("N").as_deref() == Some(cual))
}

/// Los colores del tema: letra, papel y los seis de adorno, por el orden en que los numera Visio.
fn colores_del_tema(tema: &str) -> Vec<String> {
    let mut salen = vec![
        "#000000".to_owned(),
        "#ffffff".to_owned(),
        "#5b9bd5".to_owned(),
        "#5b9bd5".to_owned(),
        "#5b9bd5".to_owned(),
        "#5b9bd5".to_owned(),
        "#5b9bd5".to_owned(),
        "#5b9bd5".to_owned(),
    ];
    let mut cual = None;
    for pieza in crate::html::Piezas::de(tema) {
        let crate::html::Pieza::Abre {
            nombre, atributos, ..
        } = pieza
        else {
            continue;
        };
        let puesto = [
            "dk1", "lt1", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
        ]
        .iter()
        .position(|c| *c == nombre);
        if puesto.is_some() {
            cual = puesto;
        } else if let Some(i) = cual.filter(|_| nombre == "srgbclr" || nombre == "sysclr") {
            let suyo = crate::html::atributo(atributos, "lastClr")
                .or_else(|| crate::html::atributo(atributos, "val"));
            if let Some(c) = suyo.and_then(|c| dibujos::color(&format!("#{c}"))) {
                salen[i] = c;
            }
            cual = None;
        }
    }
    salen
}

#[derive(Default)]
struct Pagina {
    dentro: String,
    defs: String,
}

#[derive(Clone, Copy)]
enum De {
    Raya,
    Relleno,
    Texto,
}

struct Dibujante<'a> {
    estilos: HashMap<String, &'a Nodo<'a>>,
    plantillas: HashMap<&'a str, (&'a Nodo<'a>, &'a HashMap<String, String>)>,
    colores: Vec<String>,
    letras: Vec<String>,
    figuras: usize,
    van: usize,
}

/// Una figura y la de la plantilla de la que es copia.
struct Figura<'b> {
    suya: &'b Nodo<'b>,
    de: Option<&'b Nodo<'b>>,
}

fn busca<'b, 'a>(raiz: &'b Nodo<'a>, id: &str, hondo: usize) -> Option<&'b Nodo<'a>> {
    if hondo > MAX_HONDO {
        return None;
    }
    raiz.hijo("shapes")?.todos("shape").find_map(|s| {
        if s.dice("ID").as_deref() == Some(id) {
            Some(s)
        } else {
            busca(s, id, hondo + 1)
        }
    })
}

impl<'a> Dibujante<'a> {
    fn valor(&self, f: &Figura<'_>, cual: &str, de: De) -> Option<String> {
        if let Some(v) = celda(f.suya, cual).or_else(|| celda(f.de?, cual)) {
            return Some(v);
        }
        let estilo = match de {
            De::Raya => "LineStyle",
            De::Relleno => "FillStyle",
            De::Texto => "TextStyle",
        };
        let mut va = f.suya.dice(estilo).or_else(|| f.de?.dice(estilo));
        for _ in 0..16 {
            let e = self.estilos.get(&va.take()?)?;
            if let Some(v) = celda(e, cual) {
                return Some(v);
            }
            va = e.dice(estilo);
        }
        None
    }

    fn numero(&self, f: &Figura<'_>, cual: &str, de: De) -> Option<f64> {
        let v = self.valor(f, cual, de)?.parse::<f64>().ok()?;
        v.is_finite().then_some(v.clamp(-1e6, 1e6))
    }

    /// «#5b9bd5», el número de uno de los de siempre o, si lo pone el tema, el suyo.
    fn color(&self, f: &Figura<'_>, cual: &str, de: De, del_tema: &str) -> Option<String> {
        const SIEMPRE: [&str; 24] = [
            "#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ff00ff", "#00ffff",
            "#800000", "#008000", "#000080", "#808000", "#800080", "#008080", "#c0c0c0", "#e6e6e6",
            "#cdcdcd", "#b3b3b3", "#9a9a9a", "#808080", "#666666", "#4d4d4d", "#333333", "#1a1a1a",
        ];
        if let Some(v) = self.valor(f, cual, de) {
            if let Some(c) = dibujos::color(&v) {
                return Some(c);
            }
            if let Some(c) = v.parse::<usize>().ok().and_then(|i| SIEMPRE.get(i)) {
                return Some((*c).to_owned());
            }
        }
        let i = self.numero(f, del_tema, de)?;
        self.colores.get(i as usize % 100).cloned()
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "una figura necesita saber dónde está y de qué es copia"
    )]
    fn figura(
        &mut self,
        p: &mut Paquete<'_>,
        va: &mut Pagina,
        suya: &Nodo<'_>,
        plantilla: Option<(&Nodo<'_>, &HashMap<String, String>)>,
        citas: &HashMap<String, String>,
        padre: Matriz,
        hondo: usize,
    ) -> Res<()> {
        self.figuras += 1;
        if self.figuras > MAX_FIGURAS || hondo > MAX_HONDO || va.dentro.len() > dibujos::MAX_TODO {
            return Err(Falla::Demasiado);
        }
        if suya.dice("Del").as_deref() == Some("1") {
            return Ok(());
        }
        // Una copia dice su plantilla; las que van dentro, cuál son de ella.
        let plantilla = suya
            .dice("Master")
            .and_then(|m| self.plantillas.get(m.as_str()).copied())
            .or(plantilla);
        let de = plantilla.and_then(|(raiz, _)| match suya.dice("MasterShape") {
            Some(id) => busca(raiz, &id, 0),
            None => raiz.hijo("shapes")?.hijo("shape"),
        });
        let f = Figura { suya, de };
        let g = |cual: &str| self.numero(&f, cual, De::Raya);
        let (w, h) = (g("Width").unwrap_or(0.0), g("Height").unwrap_or(0.0));
        let giro = g("Angle").unwrap_or(0.0);
        let voltea = |cual| {
            if g(cual).unwrap_or(0.0) == 0.0 {
                1.0
            } else {
                -1.0
            }
        };
        let (sx, sy) = (voltea("FlipX"), voltea("FlipY"));
        let (lx, ly) = (
            g("LocPinX").unwrap_or(w / 2.0),
            g("LocPinY").unwrap_or(h / 2.0),
        );
        let (s, c) = giro.sin_cos();
        let mut m = [1.0, 0.0, 0.0, 1.0, -lx, -ly];
        m = junta(m, [sx, 0.0, 0.0, sy, 0.0, 0.0]);
        m = junta(
            m,
            [
                c,
                s,
                -s,
                c,
                g("PinX").unwrap_or(0.0),
                g("PinY").unwrap_or(0.0),
            ],
        );
        let m = junta(m, padre);

        self.trazos(va, &f, [w, h], m);
        self.imagen(p, va, &f, citas, plantilla.map(|p| p.1), [w, h], m);
        // Las de dentro: las suyas y, si no las repite, las de la plantilla.
        match suya.hijo("shapes") {
            Some(dentro) => {
                for x in dentro.todos("shape") {
                    self.figura(p, va, x, plantilla, citas, m, hondo + 1)?;
                }
            }
            None => {
                if let (Some(dentro), Some((_, suyas))) =
                    (de.and_then(|d| d.hijo("shapes")), plantilla)
                {
                    for x in dentro.todos("shape") {
                        self.figura(p, va, x, None, suyas, m, hondo + 1)?;
                    }
                }
            }
        }
        self.texto(va, &f, [w, h], m);
        Ok(())
    }

    fn trazos(&mut self, va: &mut Pagina, f: &Figura<'_>, mide: [f64; 2], m: Matriz) {
        let mut geometrias: Vec<(String, &Nodo<'_>, Option<&Nodo<'_>>)> = Vec::new();
        let ix = |s: &Nodo<'_>| s.dice("IX").unwrap_or_default();
        for s in f.de.iter().flat_map(|d| secciones(d, "Geometry")) {
            geometrias.push((ix(s), s, None));
        }
        for s in secciones(f.suya, "Geometry") {
            match geometrias.iter_mut().find(|g| g.0 == ix(s)) {
                Some(ya) => *ya = (ix(s), s, Some(ya.1)),
                None => geometrias.push((ix(s), s, None)),
            }
        }
        if geometrias.is_empty() {
            return;
        }
        let patron = self.numero(f, "FillPattern", De::Relleno).unwrap_or(1.0);
        let relleno = if patron == 0.0 {
            None
        } else {
            self.color(f, "FillForegnd", De::Relleno, "QuickStyleFillColor")
        };
        let claro = 1.0
            - self
                .numero(f, "FillForegndTrans", De::Relleno)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
        let relleno = match relleno {
            Some(c) if (25.0..=40.0).contains(&patron) => {
                // De un color a otro.
                let otro = self.color(f, "FillBkgnd", De::Relleno, "QuickStyleFillColor");
                self.van += 1;
                let id = format!("g{}", self.van);
                let _ = write!(
                    va.defs,
                    r#"<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{c}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
                    otro.as_deref().unwrap_or("#ffffff")
                );
                format!(r#"fill="url(#{id})" fill-opacity="{claro:.3}""#)
            }
            Some(c) => format!(r#"fill="{c}" fill-opacity="{claro:.3}""#),
            None => r#"fill="none""#.to_owned(),
        };
        let raya = self.raya(f);
        let redondo = self.numero(f, "Rounding", De::Raya).unwrap_or(0.0) * PUNTOS;
        for (_, s, de) in &geometrias {
            let si = |cual: &str| {
                let v = celda(s, cual).or_else(|| celda((*de)?, cual));
                v.is_some_and(|v| v == "1")
            };
            if s.dice("Del").as_deref() == Some("1") || si("NoShow") {
                continue;
            }
            let t = geometria(s, *de, mide);
            let mut d = t.en_svg(m);
            if d.is_empty() {
                continue;
            }
            if redondo > 0.0 {
                d = redondear(&d, redondo);
            }
            let _ = write!(
                va.dentro,
                r#"<path d="{d}" fill-rule="evenodd" {} {}/>"#,
                if si("NoFill") {
                    r#"fill="none""#
                } else {
                    &relleno
                },
                match &raya {
                    Some(r) if !si("NoLine") => r,
                    _ => r#"stroke="none""#,
                }
            );
            if raya.is_some() && !si("NoLine") {
                self.puntas(va, f, &d);
            }
        }
    }

    fn raya(&self, f: &Figura<'_>) -> Option<String> {
        let patron = self.numero(f, "LinePattern", De::Raya).unwrap_or(1.0);
        if patron == 0.0 {
            return None;
        }
        let color = self.color(f, "LineColor", De::Raya, "QuickStyleLineColor");
        let grueso = self.numero(f, "LineWeight", De::Raya).unwrap_or(0.01) * PUNTOS;
        let grueso = grueso.clamp(0.25, 200.0);
        let claro = 1.0
            - self
                .numero(f, "LineColorTrans", De::Raya)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
        let mut r = format!(
            r#"stroke="{}" stroke-width="{}" stroke-opacity="{claro:.3}" stroke-linejoin="round""#,
            color.as_deref().unwrap_or("#000000"),
            n(grueso)
        );
        let trozos: &[f64] = match patron as i64 {
            2 | 9 | 16 => &[6.0, 3.0],
            3 | 10 | 17 => &[1.0, 3.0],
            4 | 11 | 18 => &[6.0, 3.0, 1.0, 3.0],
            5 | 12 | 19 => &[6.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            6 | 7 | 8 | 13 | 14 | 15 | 20..=23 => &[9.0, 3.0, 3.0, 3.0],
            _ => &[],
        };
        if !trozos.is_empty() {
            let van: Vec<String> = trozos.iter().map(|t| n(t * grueso.max(0.75))).collect();
            let _ = write!(r, r#" stroke-dasharray="{}""#, van.join(" "));
        }
        Some(r)
    }

    fn puntas(&self, va: &mut Pagina, f: &Figura<'_>, d: &str) {
        for (cual, mide, al_principio) in [
            ("BeginArrow", "BeginArrowSize", true),
            ("EndArrow", "EndArrowSize", false),
        ] {
            if self.numero(f, cual, De::Raya).unwrap_or(0.0) == 0.0 {
                continue;
            }
            let Some([x, y, hacia]) = crate::odg::extremo(d, al_principio) else {
                continue;
            };
            let grueso = self.numero(f, "LineWeight", De::Raya).unwrap_or(0.01) * PUNTOS;
            let cuanto = self
                .numero(f, mide, De::Raya)
                .unwrap_or(2.0)
                .clamp(0.0, 6.0);
            let l = (3.0 + cuanto * 1.5) * grueso.max(0.75);
            let (s, c) = hacia.sin_cos();
            let en = |a: f64, b: f64| format!("{} {}", n(x + a * c - b * s), n(y + a * s + b * c));
            let color = self.color(f, "LineColor", De::Raya, "QuickStyleLineColor");
            let _ = write!(
                va.dentro,
                r#"<path d="M{}L{}L{}Z" fill="{}"/>"#,
                en(0.0, 0.0),
                en(-l, l / 2.6),
                en(-l, -l / 2.6),
                color.as_deref().unwrap_or("#000000")
            );
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "la imagen puede ser suya o de la plantilla"
    )]
    fn imagen(
        &self,
        p: &mut Paquete<'_>,
        va: &mut Pagina,
        f: &Figura<'_>,
        citas: &HashMap<String, String>,
        de_plantilla: Option<&HashMap<String, String>>,
        [w, h]: [f64; 2],
        m: Matriz,
    ) {
        let suya = |x: &Nodo<'_>| x.hijo("foreigndata")?.hijo("rel")?.dice("id");
        let ruta = match suya(f.suya) {
            Some(id) => citas.get(&id),
            None => f.de.and_then(suya).and_then(|id| de_plantilla?.get(&id)),
        };
        let Some(suya) = ruta
            .and_then(|r| p.leer(r, MAX_IMAGEN).ok())
            .and_then(|b| dibujos::imagen(&b))
        else {
            return;
        };
        let g = |cual: &str, si_no: f64| self.numero(f, cual, De::Raya).unwrap_or(si_no);
        let (x, y) = (g("ImgOffsetX", 0.0), g("ImgOffsetY", 0.0));
        let (iw, ih) = (g("ImgWidth", w), g("ImgHeight", h));
        // La imagen va de arriba abajo, y Visio, al revés.
        let pone = junta([1.0, 0.0, 0.0, -1.0, x, y + ih], m);
        let _ = write!(
            va.dentro,
            r#"<g transform="{}"><image width="{iw:.4}" height="{ih:.4}" preserveAspectRatio="none" xlink:href="{suya}"/></g>"#,
            en_svg(pone)
        );
    }

    fn texto(&self, va: &mut Pagina, f: &Figura<'_>, [w, h]: [f64; 2], m: Matriz) {
        let Some(texto) = f.suya.hijo("text").or_else(|| f.de?.hijo("text")) else {
            return;
        };
        let parrafos = self.parrafos(f, texto);
        if parrafos
            .iter()
            .all(|p| p.trozos.iter().all(|t| t.0.trim().is_empty()))
        {
            return;
        }
        let g = |cual: &str, si_no: f64| self.numero(f, cual, De::Texto).unwrap_or(si_no);
        let (tw, th) = (g("TxtWidth", w).abs(), g("TxtHeight", h).abs());
        let (s, c) = g("TxtAngle", 0.0).sin_cos();
        let mut t = [
            1.0,
            0.0,
            0.0,
            1.0,
            -g("TxtLocPinX", tw / 2.0),
            -g("TxtLocPinY", th / 2.0),
        ];
        t = junta(
            t,
            [c, s, -s, c, g("TxtPinX", w / 2.0), g("TxtPinY", h / 2.0)],
        );
        // De la caja del texto, hacia abajo y en puntos, a la página.
        let k = 1.0 / PUNTOS;
        let mut t = junta(junta([k, 0.0, 0.0, -k, 0.0, th], t), m);
        // En una figura volteada el texto sigue leyéndose: se le quita la vuelta, y se queda en su sitio.
        if t[0] * t[3] - t[1] * t[2] < 0.0 {
            t = junta([-1.0, 0.0, 0.0, 1.0, tw * PUNTOS, 0.0], t);
        }
        let boca_abajo = t[0] < -0.01 && g("Angle", 0.0) == 0.0;
        if boca_abajo {
            t = junta([-1.0, 0.0, 0.0, -1.0, tw * PUNTOS, th * PUNTOS], t);
        }
        let margen = |cual| g(cual, 0.0555) * PUNTOS;
        let (iz, de) = (margen("LeftMargin"), margen("RightMargin"));
        let (ar, ab) = (margen("TopMargin"), margen("BottomMargin"));
        let alto = match g("VerticalAlign", 1.0) as i64 {
            0 => Lado::Principio,
            2 => Lado::Final,
            _ => Lado::Medio,
        };
        // Una línea no tiene ancho: su letrero no se parte.
        let pasa = tw > 0.15;
        let caja = [
            iz,
            ar,
            (tw * PUNTOS - iz - de).max(1.0),
            (th * PUNTOS - ar - ab).max(0.0),
        ];
        let _ = write!(va.dentro, r#"<g transform="{}">"#, en_svg(t));
        dibujos::escribir(&mut va.dentro, &parrafos, caja, alto, pasa);
        va.dentro.push_str("</g>");
    }

    /// Una celda de la fila `i` de una sección, suya, de la plantilla o de su estilo.
    fn de_fila(&self, f: &Figura<'_>, seccion: &str, i: &str, cual: &str) -> Option<String> {
        let en = |x: &Nodo<'_>, i: &str| {
            secciones(x, seccion)
                .flat_map(|s| s.todos("row"))
                .find(|r| r.dice("IX").as_deref() == Some(i))
                .and_then(|r| celda(r, cual))
        };
        if let Some(v) = en(f.suya, i)
            .or_else(|| en(f.de?, i))
            .or_else(|| en(f.de?, "0"))
        {
            return Some(v);
        }
        let mut va = f.suya.dice("TextStyle").or_else(|| f.de?.dice("TextStyle"));
        for _ in 0..16 {
            let e = self.estilos.get(&va.take()?)?;
            if let Some(v) = en(e, "0") {
                return Some(v);
            }
            va = e.dice("TextStyle");
        }
        None
    }

    fn letra(&self, f: &Figura<'_>, i: &str) -> Letra {
        let v = |cual: &str| self.de_fila(f, "Character", i, cual);
        let mut l = Letra::default();
        if let Some(c) = v("Size").and_then(|s| s.parse::<f64>().ok()) {
            l.cuerpo = (c * PUNTOS).clamp(1.0, 2000.0);
        } else {
            l.cuerpo = 8.0;
        }
        if let Some(nombre) = v("Font") {
            // Por su nombre, o por su número en la lista del documento los de antes.
            l.familia = match nombre.parse::<usize>() {
                Ok(i) => self.letras.get(i).cloned().unwrap_or_default(),
                Err(_) => nombre,
            };
        }
        let como = v("Style").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        (l.negrita, l.cursiva, l.subrayada) = (como & 1 != 0, como & 2 != 0, como & 4 != 0);
        l.tachada = v("Strikethru").as_deref() == Some("1");
        let color = v("Color");
        l.color = color
            .as_deref()
            .and_then(dibujos::color)
            .or_else(|| {
                let numero = color?.parse::<usize>().ok()?;
                ["#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff"]
                    .get(numero)
                    .map(|c| (*c).to_owned())
            })
            .or_else(|| {
                let i = self.numero(f, "QuickStyleFontColor", De::Texto)?;
                self.colores.get(i as usize % 100).cloned()
            })
            .unwrap_or_else(|| "#000000".to_owned());
        l
    }

    fn parrafos(&self, f: &Figura<'_>, texto: &Nodo<'_>) -> Vec<Parrafo> {
        let mut letra = self.letra(f, "0");
        let nuevo = |i: &str, letra: &Letra| {
            let lado = self.de_fila(f, "Paragraph", i, "HorzAlign");
            Parrafo {
                lado: match lado.as_deref() {
                    Some("0" | "3" | "4") => Lado::Principio,
                    Some("2") => Lado::Final,
                    _ => Lado::Medio,
                },
                letra: letra.clone(),
                ..Parrafo::default()
            }
        };
        let mut cual = "0".to_owned();
        let mut salen = vec![nuevo(&cual, &letra)];
        let poner = |t: &str, letra: &Letra, cual: &str, salen: &mut Vec<Parrafo>| {
            for (i, renglon) in t
                .replace('\r', "")
                .split(['\n', '\u{2028}', '\u{2029}'])
                .enumerate()
            {
                if i > 0 {
                    salen.push(nuevo(cual, letra));
                }
                if let Some(p) = salen.last_mut().filter(|_| !renglon.is_empty()) {
                    p.trozos.push((renglon.to_owned(), letra.clone()));
                }
            }
        };
        for (i, h) in texto.hijos.iter().enumerate() {
            poner(texto.letras(i), &letra, &cual, &mut salen);
            match &*h.nombre {
                "cp" => letra = self.letra(f, &h.dice("IX").unwrap_or_default()),
                "pp" => {
                    cual = h.dice("IX").unwrap_or_default();
                    let suyo = nuevo(&cual, &letra);
                    if let Some(p) = salen.last_mut().filter(|p| p.trozos.is_empty()) {
                        *p = suyo;
                    }
                }
                // Un campo lleva escrito lo último que valía.
                "fld" => poner(h.letras(0), &letra, &cual, &mut salen),
                _ => {}
            }
            if salen.len() > MAX_FIGURAS {
                break;
            }
        }
        poner(texto.letras(texto.hijos.len()), &letra, &cual, &mut salen);
        // El salto del final no es un renglón más.
        if salen.len() > 1 && salen.last().is_some_and(|p| p.trozos.is_empty()) {
            salen.pop();
        }
        salen
    }
}

/// Una sección de trazos, en las medidas de su figura. Las filas que no repite son las de la plantilla.
fn geometria(s: &Nodo<'_>, de: Option<&Nodo<'_>>, [w, h]: [f64; 2]) -> Trazo {
    let mut t = Trazo::default();
    let mut filas: Vec<(u32, &Nodo<'_>, Option<&Nodo<'_>>)> = Vec::new();
    let ix = |r: &Nodo<'_>| {
        r.dice("IX")
            .and_then(|i| i.parse::<u32>().ok())
            .unwrap_or(0)
    };
    for r in de.iter().flat_map(|d| d.todos("row")) {
        filas.push((ix(r), r, None));
    }
    for r in s.todos("row") {
        match filas.iter_mut().find(|f| f.0 == ix(r)) {
            Some(ya) => *ya = (ya.0, r, Some(ya.1)),
            None => filas.push((ix(r), r, None)),
        }
    }
    filas.sort_by_key(|f| f.0);
    let mut va = [0.0; 2];
    let mut empieza = [0.0; 2];
    for (_, r, de) in filas.iter().take(100_000) {
        if r.dice("Del").as_deref() == Some("1") {
            continue;
        }
        let v = |cual: &str| {
            let v = celda(r, cual).or_else(|| celda((*de)?, cual))?;
            v.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .map(|x| x.clamp(-1e6, 1e6))
        };
        let c = |cual: &str| v(cual).unwrap_or(0.0);
        let clase = r.dice("T").or_else(|| (*de)?.dice("T")).unwrap_or_default();
        // Las que empiezan por «Rel» van en partes de la figura.
        let (relativa, clase) = match clase.strip_prefix("Rel") {
            Some(c) => (true, c.to_owned()),
            None => (false, clase),
        };
        let p = |a: &str, b: &str| {
            if relativa {
                [c(a) * w, c(b) * h]
            } else {
                [c(a), c(b)]
            }
        };
        let hasta = p("X", "Y");
        match &*clase {
            "MoveTo" => {
                cerrar_si_vuelve(&mut t, va, empieza);
                t.mover(hasta);
                empieza = hasta;
            }
            "LineTo" => t.recta(hasta),
            "ArcTo" => comba(&mut t, va, hasta, c("A")),
            "EllipticalArcTo" => {
                let medio = p("A", "B");
                arco_por(&mut t, va, medio, hasta, c("C"), v("D").unwrap_or(1.0));
            }
            "CubBezTo" => t.curva(p("A", "B"), p("C", "D"), hasta),
            "QuadBezTo" => t.cuadratica(va, p("A", "B"), hasta),
            "Ellipse" => {
                let (a, b) = ([c("A"), c("B")], [c("C"), c("D")]);
                let centro = hasta;
                let eje = [a[0] - centro[0], a[1] - centro[1]];
                let otro = [b[0] - centro[0], b[1] - centro[1]];
                elipse(&mut t, centro, eje, otro);
                continue;
            }
            "InfiniteLine" => {
                t.mover(hasta);
                t.recta([c("A"), c("B")]);
                continue;
            }
            // De las curvas con nudos, sus puntos de paso: se ve por dónde van.
            "PolylineTo" | "NURBSTo" => {
                let escrita = celda(r, "A")
                    .filter(|_| clase == "PolylineTo")
                    .or_else(|| celda(r, "E"));
                puntos_de(
                    &mut t,
                    &escrita.unwrap_or_default(),
                    [w, h],
                    clase == "NURBSTo",
                );
                t.recta(hasta);
            }
            "SplineStart" | "SplineKnot" => t.recta(hasta),
            _ => continue,
        }
        va = hasta;
    }
    cerrar_si_vuelve(&mut t, va, empieza);
    t
}

fn cerrar_si_vuelve(t: &mut Trazo, va: [f64; 2], empieza: [f64; 2]) {
    if t.caja.is_some() && (va[0] - empieza[0]).hypot(va[1] - empieza[1]) < 1e-6 && t.abierto() {
        t.cerrar();
    }
}

/// «POLYLINE(1,1, x,y, x,y…)» o «NURBS(último, grado, x en partes, y en partes, x,y,nudo,peso, …)».
fn puntos_de(t: &mut Trazo, escrita: &str, [w, h]: [f64; 2], con_nudos: bool) {
    let Some((_, dentro)) = escrita.split_once('(') else {
        return;
    };
    let n = arbol::numeros(&dentro.trim_end_matches(')').replace(' ', ""));
    let (cabeza, cada) = if con_nudos { (4, 4) } else { (2, 2) };
    let Some(suyos) = n.get(cabeza..) else { return };
    // Cero es en partes de la figura; uno, en pulgadas.
    let en_partes = |i: usize| n.get(cabeza - 2 + i).is_some_and(|x| *x == 0.0);
    let (kx, ky) = (
        if en_partes(0) { w } else { 1.0 },
        if en_partes(1) { h } else { 1.0 },
    );
    for c in suyos.chunks_exact(cada).take(10_000) {
        t.recta([c[0] * kx, c[1] * ky]);
    }
}

/// Un arco que se separa `a` de la recta que une sus puntas.
fn comba(t: &mut Trazo, de: [f64; 2], hasta: [f64; 2], a: f64) {
    let d = [hasta[0] - de[0], hasta[1] - de[1]];
    let largo = d[0].hypot(d[1]);
    if a.abs() < 1e-9 || largo < 1e-9 {
        return t.recta(hasta);
    }
    let medio = [
        f64::midpoint(de[0], hasta[0]) + d[1] / largo * a,
        f64::midpoint(de[1], hasta[1]) - d[0] / largo * a,
    ];
    arco_por(t, de, medio, hasta, 0.0, 1.0);
}

/// Un arco de elipse que pasa por tres puntos, con su eje girado `giro` y la proporción de sus radios.
fn arco_por(
    t: &mut Trazo,
    de: [f64; 2],
    medio: [f64; 2],
    hasta: [f64; 2],
    giro: f64,
    proporcion: f64,
) {
    let k = if proporcion.abs() < 1e-6 {
        1.0
    } else {
        proporcion.abs()
    };
    let (s, c) = giro.sin_cos();
    // Enderezado y con los radios iguales es un círculo.
    let ida = |p: [f64; 2]| [(p[0] * c + p[1] * s) / k, p[1] * c - p[0] * s];
    let vuelta = |p: [f64; 2]| {
        let x = p[0] * k;
        [x * c - p[1] * s, x * s + p[1] * c]
    };
    let (a, b, d) = (ida(de), ida(medio), ida(hasta));
    let det = 2.0 * (a[0] * (b[1] - d[1]) + b[0] * (d[1] - a[1]) + d[0] * (a[1] - b[1]));
    if det.abs() < 1e-12 {
        return t.recta(hasta);
    }
    let q = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let centro = [
        (q(a) * (b[1] - d[1]) + q(b) * (d[1] - a[1]) + q(d) * (a[1] - b[1])) / det,
        (q(a) * (d[0] - b[0]) + q(b) * (a[0] - d[0]) + q(d) * (b[0] - a[0])) / det,
    ];
    let r = (a[0] - centro[0]).hypot(a[1] - centro[1]);
    let en = |p: [f64; 2]| (p[1] - centro[1]).atan2(p[0] - centro[0]);
    let vuelta_entera = std::f64::consts::TAU;
    let (g0, g1, g2) = (en(a), en(b), en(d));
    let mut barre = (g2 - g0).rem_euclid(vuelta_entera);
    if (g1 - g0).rem_euclid(vuelta_entera) > barre {
        barre -= vuelta_entera;
    }
    let trozos = (barre.abs() / std::f64::consts::FRAC_PI_2)
        .ceil()
        .clamp(1.0, 4.0);
    let paso = barre / trozos;
    let tira = 4.0 / 3.0 * (paso / 4.0).tan();
    let punto = |g: f64, s: f64| {
        let (sg, cg) = g.sin_cos();
        vuelta([centro[0] + r * (cg - s * sg), centro[1] + r * (sg + s * cg)])
    };
    let mut g = g0;
    for i in 0..trozos as usize {
        let fin = if i + 1 == trozos as usize {
            hasta
        } else {
            punto(g + paso, 0.0)
        };
        t.curva(punto(g, tira), punto(g + paso, -tira), fin);
        g += paso;
    }
}

fn elipse(t: &mut Trazo, c: [f64; 2], a: [f64; 2], b: [f64; 2]) {
    const K: f64 = 0.552_284_75;
    let en = |x: f64, y: f64| [c[0] + a[0] * x + b[0] * y, c[1] + a[1] * x + b[1] * y];
    t.mover(en(1.0, 0.0));
    t.curva(en(1.0, K), en(K, 1.0), en(0.0, 1.0));
    t.curva(en(-K, 1.0), en(-1.0, K), en(-1.0, 0.0));
    t.curva(en(-1.0, -K), en(-K, -1.0), en(0.0, -1.0));
    t.curva(en(K, -1.0), en(1.0, -K), en(1.0, 0.0));
    t.cerrar();
}

/// Redondea las esquinas de un trazo hecho solo de rectas.
fn redondear(d: &str, radio: f64) -> String {
    if d.contains('C') || d.matches('M').count() != 1 {
        return d.to_owned();
    }
    let cierra = d.ends_with('Z');
    let mut puntos: Vec<[f64; 2]> = d
        .split(['M', 'L', 'Z'])
        .filter_map(|p| <[f64; 2]>::try_from(arbol::numeros(p)).ok())
        .collect();
    let lejos = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    if cierra && puntos.len() > 2 && lejos(puntos[0], puntos[puntos.len() - 1]) < 0.01 {
        puntos.pop();
    }
    let cuantos = puntos.len();
    if cuantos < 3 {
        return d.to_owned();
    }
    let hacia = |a: [f64; 2], b: [f64; 2]| {
        let l = lejos(a, b).max(1e-9);
        let r = radio.min(l / 2.0);
        [a[0] + (b[0] - a[0]) / l * r, a[1] + (b[1] - a[1]) / l * r]
    };
    let p = |q: [f64; 2]| format!("{} {}", n(q[0]), n(q[1]));
    let mut s = String::new();
    let esquinas = if cierra { 0..cuantos } else { 1..cuantos - 1 };
    if !cierra {
        let _ = write!(s, "M{}", p(puntos[0]));
    }
    for i in esquinas {
        let (antes, esta, sigue) = (
            puntos[(i + cuantos - 1) % cuantos],
            puntos[i],
            puntos[(i + 1) % cuantos],
        );
        let orden = if s.is_empty() { 'M' } else { 'L' };
        let _ = write!(
            s,
            "{orden}{}Q{} {}",
            p(hacia(esta, antes)),
            p(esta),
            p(hacia(esta, sigue))
        );
    }
    if cierra {
        s.push('Z');
    } else {
        let _ = write!(s, "L{}", p(puntos[cuantos - 1]));
    }
    s
}

#[cfg(test)]
mod pruebas {
    use std::io::{Cursor, Write as _};

    use super::*;

    fn paquete(cosas: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (nombre, datos) in cosas {
            z.start_file(*nombre, zip::write::SimpleFileOptions::default())
                .expect("sitio");
            z.write_all(datos.as_bytes()).expect("escribir");
        }
        z.finish().expect("cerrar").into_inner()
    }

    fn celdas(de: &[(&str, &str)]) -> String {
        de.iter()
            .map(|(n, v)| format!("<Cell N='{n}' V='{v}'/>"))
            .collect()
    }

    fn visio(pagina: &str, plantilla: &str) -> Vec<u8> {
        let rel = |que: &str| {
            format!("<Relationships><Relationship Id='r1' Target='{que}'/></Relationships>")
        };
        paquete(&[
            (
                "visio/document.xml",
                "<VisioDocument><StyleSheets><StyleSheet ID='0'><Cell N='LineWeight' V='0.02'/><Cell N='LineColor' V='#112233'/><Cell N='FillForegnd' V='#445566'/><Section N='Character'><Row IX='0'><Cell N='Size' V='0.25'/><Cell N='Font' V='Arial'/></Row></Section></StyleSheet><StyleSheet ID='3' LineStyle='0' FillStyle='0' TextStyle='0'/></StyleSheets></VisioDocument>",
            ),
            (
                "visio/pages/pages.xml",
                "<Pages><Page ID='0'><PageSheet><Cell N='PageWidth' V='10'/><Cell N='PageHeight' V='5'/></PageSheet><Rel r:id='r1'/></Page></Pages>",
            ),
            ("visio/pages/_rels/pages.xml.rels", &rel("page1.xml")),
            (
                "visio/pages/page1.xml",
                &format!("<PageContents><Shapes>{pagina}</Shapes></PageContents>"),
            ),
            (
                "visio/masters/masters.xml",
                "<Masters><Master ID='7'><Rel r:id='r1'/></Master></Masters>",
            ),
            ("visio/masters/_rels/masters.xml.rels", &rel("master1.xml")),
            (
                "visio/masters/master1.xml",
                &format!("<MasterContents><Shapes>{plantilla}</Shapes></MasterContents>"),
            ),
        ])
    }

    #[test]
    fn un_visio_se_dibuja_con_lo_suyo_y_lo_de_su_plantilla() {
        let plantilla = format!(
            "<Shape ID='5' LineStyle='3' FillStyle='3' TextStyle='3'>{}<Section N='Geometry' IX='0'><Row T='RelMoveTo' IX='1'><Cell N='X' V='0'/><Cell N='Y' V='0'/></Row><Row T='RelLineTo' IX='2'><Cell N='X' V='1'/><Cell N='Y' V='0'/></Row><Row T='RelLineTo' IX='3'><Cell N='X' V='1'/><Cell N='Y' V='1'/></Row><Row T='RelLineTo' IX='4'><Cell N='X' V='0'/><Cell N='Y' V='0'/></Row></Section></Shape>",
            celdas(&[
                ("Width", "2"),
                ("Height", "1"),
                ("LocPinX", "1"),
                ("LocPinY", "0.5")
            ])
        );
        let pagina = format!(
            "<Shape ID='1' Master='7'>{}<Text><cp IX='0'/>Hola &lt;b&gt;\n<fld IX='0'>9</fld></Text></Shape><Shape ID='2' LineStyle='3' FillStyle='3'>{}<Section N='Geometry' IX='0'><Cell N='NoFill' V='1'/><Row T='MoveTo' IX='1'><Cell N='X' V='0'/><Cell N='Y' V='0'/></Row><Row T='ArcTo' IX='2'><Cell N='X' V='2'/><Cell N='Y' V='0'/><Cell N='A' V='1'/></Row></Section></Shape>",
            celdas(&[("PinX", "2"), ("PinY", "1"), ("FillForegnd", "#abcdef")]),
            celdas(&[
                ("PinX", "5"),
                ("PinY", "2"),
                ("Width", "2"),
                ("Height", "0"),
                ("EndArrow", "4")
            ])
        );
        let hojas = leer(&mut Cursor::new(visio(&pagina, &plantilla))).expect("se dibuja");
        assert_eq!(
            (hojas.len(), hojas[0].ancho, hojas[0].alto),
            (1, 720.0, 360.0)
        );
        let s = &hojas[0].svg;
        for que in [
            // La forma, de la plantilla; el sitio y el color, suyos; la raya, del estilo de su estilo.
            r##"<path d="M72 324L216 324L216 252L72 324Z" fill-rule="evenodd" fill="#abcdef" fill-opacity="1.000" stroke="#112233" stroke-width="1.44""##,
            r##"font-family="Arial" font-size="18" fill="#000000">Hola &lt;b&gt;</text>"##,
            ">9</text>",
            r##"fill="none" stroke="#112233""##,
        ] {
            assert!(s.contains(que), "falta {que} en {s}");
        }
        // El arco pasa por abajo, y la flecha está en su punta.
        assert!(s.contains("360 288C") || s.contains("M288 216C"), "{s}");
        assert!(s.contains(r##"Z" fill="#112233"/>"##));
    }

    #[test]
    fn los_arcos_pasan_por_sus_tres_puntos() {
        let mut t = Trazo::default();
        t.mover([0.0, 0.0]);
        arco_por(&mut t, [0.0, 0.0], [1.0, 1.0], [2.0, 0.0], 0.0, 1.0);
        let caja = t.caja.expect("algo");
        assert!(
            (caja[3] - 1.0).abs() < 0.01 && caja[1].abs() < 1e-9,
            "{caja:?}"
        );
        let mut t = Trazo::default();
        t.mover([0.0, 0.0]);
        comba(&mut t, [0.0, 0.0], [2.0, 0.0], 1.0);
        assert!((t.caja.expect("algo")[1] + 1.0).abs() < 0.01);
        assert_eq!(
            redondear("M0 0L10 0L10 10L0 10L0 0Z", 2.0),
            "M0 2Q0 0 2 0L8 0Q10 0 10 2L10 8Q10 10 8 10L2 10Q0 10 0 8Z"
        );
    }

    #[test]
    fn los_hechos_para_hacer_dano_se_paran() {
        // Una plantilla que se lleva a sí misma dentro, y una figura sin fin.
        let vueltas = "<Shape ID='5'><Shapes><Shape ID='6' Master='7'/></Shapes></Shape>";
        assert!(
            leer(&mut Cursor::new(visio(
                "<Shape ID='1' Master='7'/>",
                vueltas
            )))
            .is_err()
        );
        let hondo = "<Shape><Shapes>".repeat(500);
        assert!(leer(&mut Cursor::new(visio(&hondo, ""))).is_err());
        let raro = format!(
            "<Shape ID='1' Master='99' LineStyle='88'>{}<Section N='Geometry' IX='0'><Row T='NURBSTo' IX='1'><Cell N='X' V='1e999'/><Cell N='E' V='NURBS(((,,'/></Row><Row T='EllipticalArcTo' IX='2'/></Section><ForeignData><Rel r:id='r9'/></ForeignData><Text>a</Text></Shape>",
            celdas(&[
                ("PinX", "NaN"),
                ("Width", "inf"),
                ("Angle", "1e300"),
                ("LineColor", "\"/><script")
            ])
        );
        let hojas = leer(&mut Cursor::new(visio(&raro, ""))).expect("se aguanta");
        for no in ["NaN", "inf", "<script"] {
            assert!(!hojas[0].svg.contains(no), "{}", hojas[0].svg);
        }
        assert_eq!(
            leer(&mut Cursor::new(paquete(&[("a", "b")]))).err(),
            Some(Falla::NoEs)
        );
    }
}
