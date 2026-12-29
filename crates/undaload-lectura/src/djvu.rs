//! Libros escaneados en DjVu: sus páginas, el texto reconocido que lleven y su índice. Se ven como un PDF.

use djvu_rs::DjVuDocument;
use djvu_rs::djvu_document::DjVuBookmark;
use djvu_rs::djvu_render::{RenderOptions, render_pixmap};
use djvu_rs::text::{TextZone, TextZoneKind};

use crate::Falla;

const MARCA: &[u8] = b"AT&TFORM";
const MAX_LETRAS: usize = 200_000;
const MAX_INDICE: usize = 20_000;

/// Un DjVu abierto.
pub struct Djvu(DjVuDocument);

impl std::fmt::Debug for Djvu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Djvu({})", self.0.page_count())
    }
}

/// Lo que pone en una página, y dónde está cada letra: `[x, y, ancho, alto]`, de cero a uno.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Escrito {
    /// Lo que pone.
    pub texto: String,
    /// El sitio de cada letra. Un espacio no tiene.
    pub letras: Vec<[f32; 4]>,
}

/// ¿Empieza como un DjVu?
#[must_use]
pub fn lo_es(cabeza: &[u8]) -> bool {
    cabeza.starts_with(MARCA)
}

impl Djvu {
    /// Lo abre.
    ///
    /// # Errors
    /// Si está dañado o no trae páginas.
    pub fn abrir(b: &[u8]) -> Result<Self, Falla> {
        let suyo = DjVuDocument::parse(b).map_err(|_| Falla::Danado)?;
        if suyo.page_count() == 0 {
            return Err(Falla::Vacio);
        }
        Ok(Self(suyo))
    }

    /// Cuántas páginas tiene.
    #[must_use]
    pub fn paginas(&self) -> u32 {
        u32::try_from(self.0.page_count()).unwrap_or(u32::MAX)
    }

    /// Lo que mide una página, en puntos de papel.
    ///
    /// # Errors
    /// Si no está.
    pub fn medida(&self, cual: u32) -> Result<(f32, f32), Falla> {
        let (ancho, alto) = self.puntos(cual)?;
        let p = self.0.page(cual as usize).map_err(|_| Falla::Danado)?;
        let por_pulgada = f32::from(p.dpi().clamp(25, 6_000));
        Ok((
            ancho as f32 * 72.0 / por_pulgada,
            alto as f32 * 72.0 / por_pulgada,
        ))
    }

    /// Los píxeles con los que se escaneó, ya de pie.
    ///
    /// # Errors
    /// Si no está.
    pub fn puntos(&self, cual: u32) -> Result<(u32, u32), Falla> {
        let p = self.0.page(cual as usize).map_err(|_| Falla::Danado)?;
        let (ancho, alto) = (u32::from(p.width()), u32::from(p.height()));
        if ancho == 0 || alto == 0 {
            return Err(Falla::Danado);
        }
        use djvu_rs::Rotation;
        Ok(match p.rotation() {
            Rotation::Cw90 | Rotation::Ccw90 => (alto, ancho),
            _ => (ancho, alto),
        })
    }

    /// Una página a `escala` de su tamaño: ancho, alto y rojo, verde, azul y opacidad de cada punto.
    ///
    /// # Errors
    /// Si está dañada.
    pub fn pintar(&self, cual: u32, escala: f64) -> Result<(usize, usize, Vec<u8>), Falla> {
        let p = self.0.page(cual as usize).map_err(|_| Falla::Danado)?;
        let lado = |n: u16| (f64::from(n) * escala).round().clamp(1.0, 65_535.0) as u32;
        let mut como = RenderOptions::new(lado(p.width()), lado(p.height()));
        como.permissive = true;
        let m = render_pixmap(p, &como).map_err(|_| Falla::Danado)?;
        // Lo que guarda para la próxima vez se acumularía página a página.
        self.0.enforce_cache_budget(64 << 20, &[cual as usize]);
        Ok((m.width as usize, m.height as usize, m.data))
    }

    /// El texto reconocido, si lo lleva.
    ///
    /// # Errors
    /// Si está dañado.
    pub fn escrito(&self, cual: u32) -> Result<Escrito, Falla> {
        let p = self.0.page(cual as usize).map_err(|_| Falla::Danado)?;
        let mut e = Escrito::default();
        let Ok(Some(capa)) = p.text_layer() else {
            return Ok(e);
        };
        let mide = (f32::from(p.width()), f32::from(p.height()));
        for z in &capa.zones {
            juntar(z, mide, &mut e, 0);
        }
        Ok(e)
    }

    /// El índice: lo que pone, lo hondo que está y a qué página va.
    #[must_use]
    pub fn indice(&self) -> Vec<(String, u8, Option<u32>)> {
        fn bajar(b: &[DjVuBookmark], hondo: u8, sale: &mut Vec<(String, u8, Option<u32>)>) {
            for m in b {
                if sale.len() >= MAX_INDICE || hondo > 32 {
                    return;
                }
                // «#12» es la página doce. A una dirección de Internet no se va.
                let pagina = m
                    .url
                    .strip_prefix('#')
                    .and_then(|n| n.parse::<u32>().ok()?.checked_sub(1));
                sale.push((crate::fichas::recortado(&m.title), hondo, pagina));
                bajar(&m.children, hondo + 1, sale);
            }
        }
        let mut sale = Vec::new();
        bajar(self.0.bookmarks(), 0, &mut sale);
        sale
    }
}

/// Baja hasta las palabras y reparte el sitio de cada una entre sus letras.
fn juntar(z: &TextZone, mide: (f32, f32), e: &mut Escrito, hondo: u8) {
    if e.letras.len() > MAX_LETRAS || hondo > 16 {
        return;
    }
    if !z.children.is_empty() && !matches!(z.kind, TextZoneKind::Word) {
        for h in &z.children {
            juntar(h, mide, e, hondo + 1);
        }
        let fin = match z.kind {
            TextZoneKind::Line
            | TextZoneKind::Para
            | TextZoneKind::Column
            | TextZoneKind::Region => '\n',
            _ => return,
        };
        if !e.texto.ends_with('\n') {
            e.texto.push(fin);
            e.letras.push([0.0; 4]);
        }
        return;
    }
    let palabra = z.text.trim();
    let cuantas = palabra.chars().count();
    if cuantas == 0 {
        return;
    }
    if !e.texto.is_empty() && !e.texto.ends_with(['\n', ' ']) {
        e.texto.push(' ');
        e.letras.push([0.0; 4]);
    }
    let (x, y) = (z.rect.x as f32 / mide.0, z.rect.y as f32 / mide.1);
    let (w, h) = (z.rect.width as f32 / mide.0, z.rect.height as f32 / mide.1);
    let cada = w / cuantas as f32;
    for (i, c) in palabra.chars().enumerate() {
        e.texto.push(c);
        e.letras
            .push([x + cada * i as f32, y, cada, h].map(|n| n.clamp(0.0, 1.0)));
    }
}
