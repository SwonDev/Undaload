//! Imprimir sin que la app abra el archivo. El taller pinta cada página y aquí se escribe con esas láminas un PDF
//! nuevo, que es el que llega a macOS: del que vino de fuera no queda nada más que los puntos.

use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use rune::{PrintMargins, PrintOptions, PrintOutcome, print_pdf};
use undaload_engines::taller::{Documento, Guardar, Pintar, Rellenos, Urgencia};

/// Puntos por pulgada: con muchas páginas, menos, que si no el trabajo no acaba nunca de llegar a la impresora.
const FINO: f32 = 220.0;
const LIGERO: f32 = 150.0;
const MUCHAS: u32 = 60;
/// Más es imprimir un libro entero sin querer.
const MAX: u32 = 1500;
/// Lo que ocupa como mucho lo que se manda.
const PESO: usize = 1 << 30;

/// Escribe un PDF de imágenes, página a página.
struct Escritor {
    b: Vec<u8>,
    /// Dónde empieza cada objeto. Los dos primeros son el catálogo y la lista de páginas.
    donde: Vec<usize>,
    paginas: Vec<usize>,
}

impl Escritor {
    fn nuevo() -> Self {
        Self {
            b: b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec(),
            donde: vec![0; 2],
            paginas: Vec::new(),
        }
    }

    fn objeto(&mut self, cabeza: &str, dentro: Option<&[u8]>) -> usize {
        self.donde.push(self.b.len());
        let n = self.donde.len();
        self.b.extend(format!("{n} 0 obj\n{cabeza}").bytes());
        if let Some(dentro) = dentro {
            self.b.extend(b"\nstream\n");
            self.b.extend(dentro);
            self.b.extend(b"\nendstream");
        }
        self.b.extend(b"\nendobj\n");
        n
    }

    /// Una página de `mide` puntos con una imagen que la llena. `rgba` son sus puntos.
    fn pagina(
        &mut self,
        mide: [f32; 2],
        ancho: u32,
        alto: u32,
        rgba: &[u8],
    ) -> std::io::Result<()> {
        self.pagina_con(mide, [0.0, 0.0, mide[0], mide[1]], ancho, alto, rgba)
    }

    /// Lo mismo, con la imagen en `[x, y, ancho, alto]`, con el cero abajo.
    fn pagina_con(
        &mut self,
        mide: [f32; 2],
        [ix, iy, iw, ih]: [f32; 4],
        ancho: u32,
        alto: u32,
        rgba: &[u8],
    ) -> std::io::Result<()> {
        // Casi todo lo que se imprime es blanco y negro: un tercio de lo que ocuparía en color.
        let (puntos_rgba, _) = rgba.as_chunks::<4>();
        let gris = puntos_rgba
            .iter()
            .all(|p| p[0].abs_diff(p[1]) < 6 && p[1].abs_diff(p[2]) < 6);
        let puntos: Vec<u8> = if gris {
            puntos_rgba.iter().map(|p| p[1]).collect()
        } else {
            puntos_rgba
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect()
        };
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        z.write_all(&puntos)?;
        let z = z.finish()?;
        let color = if gris { "DeviceGray" } else { "DeviceRGB" };
        let imagen = self.objeto(
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {ancho} /Height {alto} /ColorSpace /{color} \
                 /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>",
                z.len()
            ),
            Some(&z),
        );
        let [w, h] = mide;
        let dibujo = format!("q {iw:.2} 0 0 {ih:.2} {ix:.2} {iy:.2} cm /I Do Q");
        let contenido = self.objeto(
            &format!("<< /Length {} >>", dibujo.len()),
            Some(dibujo.as_bytes()),
        );
        let pagina = self.objeto(
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Contents {contenido} 0 R \
                 /Resources << /XObject << /I {imagen} 0 R >> >> >>"
            ),
            None,
        );
        self.paginas.push(pagina);
        Ok(())
    }

    fn acabar(mut self) -> Vec<u8> {
        let hijas: Vec<String> = self.paginas.iter().map(|p| format!("{p} 0 R")).collect();
        self.donde[0] = self.b.len();
        self.b
            .extend(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        self.donde[1] = self.b.len();
        self.b.extend(
            format!(
                "2 0 obj\n<< /Type /Pages /Count {} /Kids [{}] >>\nendobj\n",
                hijas.len(),
                hijas.join(" ")
            )
            .bytes(),
        );
        let tabla = self.b.len();
        let n = self.donde.len() + 1;
        self.b
            .extend(format!("xref\n0 {n}\n0000000000 65535 f \n").bytes());
        for d in &self.donde {
            self.b.extend(format!("{d:010} 00000 n \n").bytes());
        }
        self.b.extend(
            format!("trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{tabla}\n%%EOF\n").bytes(),
        );
        self.b
    }
}

/// Pinta todas las páginas. Tarda: va en un hilo de fondo.
pub(super) fn preparar(doc: &Documento, paginas: u32, con: &Rellenos) -> Result<Vec<u8>, String> {
    if paginas > MAX {
        return Err(tf!("tiene más de {MAX} páginas"));
    }
    let fino = if paginas > MUCHAS { LIGERO } else { FINO };
    let mut e = Escritor::nuevo();
    for p in 0..paginas {
        let medida = doc
            .medidas(vec![p], Urgencia::Pronto)
            .esperar()
            .map_err(|e| e.to_string())?
            .first()
            .copied()
            .flatten()
            .ok_or(t!("una página está dañada"))?;
        let mide = [medida.ancho, medida.alto];
        // Un plano no cabe a esa finura en una sola lámina.
        let k = (fino / 72.0).min(8000.0 / mide[0].max(mide[1]).max(1.0));
        let [ancho, alto] = mide.map(|n| ((n * k).round() as u32).max(1));
        let que = Pintar::entera(p, ancho, alto);
        let lamina = if con.is_empty() {
            doc.pintar(que, Urgencia::Pronto)
        } else {
            doc.pintar_relleno(que, con.clone(), false, Urgencia::Pronto)
        };
        let lamina = lamina.esperar().map_err(|e| e.to_string())?;
        let puntos = lamina.rgba().ok_or(t!("no hay memoria para tanto"))?;
        e.pagina(mide, ancho, alto, &puntos)
            .map_err(|e| undaload_engines::fallos::causa(&e))?;
        if e.b.len() > PESO {
            return Err(t!("es demasiado grande para mandarlo de una vez").to_owned());
        }
    }
    Ok(e.acabar())
}

/// Una foto en una hoja, tan grande como quepa y con la hoja como mejor le venga. Es la misma copia que se guardaría.
/// Tarda: va en un hilo de fondo.
pub(in crate::visor) fn una_foto(
    doc: &Documento,
    que: &Guardar,
    [ancho, alto]: [f32; 2],
) -> Result<Vec<u8>, String> {
    /// Un A4: macOS lo ajusta al papel que haya puesto.
    const HOJA: [f32; 2] = [595.0, 842.0];
    const MARGEN: f32 = 18.0;
    /// Con más no se nota, y tarda.
    const LADO: f32 = 4000.0;
    let (w, h) = (que.zona[2] as f32 * ancho, que.zona[3] as f32 * alto);
    let k = (LADO / w.max(h).max(1.0)).min(1.0);
    let lado = |n: f32| ((n * k).round() as u32).max(1);
    let pinta = Pintar {
        pagina: que.pagina,
        cuadro: que.cuadro,
        zona: que.zona,
        retoque: que.retoque,
        ..Pintar::entera(que.pagina, lado(w), lado(h))
    };
    let lamina = doc.pintar(pinta, Urgencia::Ya).esperar();
    let lamina = lamina.map_err(|e| e.to_string())?;
    let puntos = lamina.rgba().ok_or(t!("no hay memoria para tanto"))?;
    let (puntos, ancho, alto) = en_postura(&puntos, lado(w), lado(h), que.giro, que.espejo);
    let (w, h) = (ancho as f32, alto as f32);
    let [pw, ph] = if w > h { [HOJA[1], HOJA[0]] } else { HOJA };
    let k = ((pw - 2.0 * MARGEN) / w).min((ph - 2.0 * MARGEN) / h);
    let donde = [(pw - w * k) / 2.0, (ph - h * k) / 2.0, w * k, h * k];
    let mut e = Escritor::nuevo();
    e.pagina_con([pw, ph], donde, ancho, alto, &puntos)
        .map_err(|e| undaload_engines::fallos::causa(&e))?;
    Ok(e.acabar())
}

/// Los puntos dados la vuelta, si toca, y después girados cuartos de vuelta en el sentido del reloj. Lo transparente,
/// sobre blanco: es el papel.
fn en_postura(rgba: &[u8], ancho: u32, alto: u32, giro: u8, espejo: bool) -> (Vec<u8>, u32, u32) {
    let (w, h) = (ancho as usize, alto as usize);
    let tumbada = giro % 2 == 1;
    let (sw, sh) = if tumbada { (h, w) } else { (w, h) };
    let mut sale = Vec::with_capacity(sw * sh * 4);
    for y in 0..sh {
        for x in 0..sw {
            // De dónde viene cada uno, antes de girar.
            let (ox, oy) = match giro % 4 {
                0 => (x, y),
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let ox = if espejo { w - 1 - ox } else { ox };
            let i = (oy * w + ox) * 4;
            let p = &rgba[i..i + 4];
            let falta = 255 - p[3];
            sale.extend([
                p[0].saturating_add(falta),
                p[1].saturating_add(falta),
                p[2].saturating_add(falta),
                255,
            ]);
        }
    }
    (sale, sw as u32, sh as u32)
}

/// Abre el cuadro de imprimir de macOS. Solo desde el hilo de la interfaz.
pub(in crate::visor) fn mandar(pdf: Vec<u8>, titulo: &str) -> Result<(), String> {
    let como = PrintOptions::new()
        .job_name(titulo)
        .margins(PrintMargins::uniform(0.0));
    match print_pdf(pdf, como) {
        Ok(PrintOutcome::Submitted | PrintOutcome::Cancelled) => Ok(()),
        Ok(_) => Err(t!("este Mac no puede imprimir ahora").to_owned()),
        Err(e) => Err(undaload_engines::fallos::causa(&e)),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_foto_se_imprime_como_se_ve() {
        // 0 1 2 / 3 4 5, cada uno en su rojo; el 5 es transparente del todo.
        let puntos: Vec<u8> = (0..6_u8)
            .flat_map(|i| if i == 5 { [0; 4] } else { [i * 10, 0, 0, 255] })
            .collect();
        let rojos = |giro, espejo| {
            let (sale, w, h) = en_postura(&puntos, 3, 2, giro, espejo);
            let suyos: Vec<u8> = sale.as_chunks::<4>().0.iter().map(|p| p[0] / 10).collect();
            (suyos, w, h)
        };
        let blanco = 25;
        assert_eq!(rojos(0, false), (vec![0, 1, 2, 3, 4, blanco], 3, 2));
        assert_eq!(rojos(1, false), (vec![3, 0, 4, 1, blanco, 2], 2, 3));
        assert_eq!(rojos(2, false), (vec![blanco, 4, 3, 2, 1, 0], 3, 2));
        assert_eq!(rojos(3, false), (vec![2, blanco, 1, 4, 0, 3], 2, 3));
        assert_eq!(rojos(0, true), (vec![2, 1, 0, blanco, 4, 3], 3, 2));
    }

    #[test]
    fn lo_que_se_manda_es_un_pdf_entero() {
        let mut e = Escritor::nuevo();
        e.pagina([200.0, 100.0], 2, 1, &[0, 0, 0, 255, 255, 255, 255, 255])
            .expect("gris");
        e.pagina([200.0, 100.0], 1, 1, &[255, 0, 0, 255])
            .expect("color");
        let b = e.acabar();
        let texto = String::from_utf8_lossy(&b);
        assert!(texto.contains("/DeviceGray") && texto.contains("/DeviceRGB"));
        assert!(texto.contains("/Count 2 /Kids [5 0 R 8 0 R]"), "{texto}");
        // Cada entrada de la tabla señala a su objeto.
        let tabla = texto.rfind("xref\n0").expect("tabla");
        let desde: usize = b[..]
            .windows(9)
            .position(|v| v == b"startxref")
            .expect("fin");
        let dicho: usize = String::from_utf8_lossy(&b[desde + 10..])
            .lines()
            .next()
            .and_then(|l| l.parse().ok())
            .expect("número");
        assert!(b[dicho..].starts_with(b"xref"));
        for (i, linea) in texto[tabla..].lines().skip(3).take(8).enumerate() {
            let donde: usize = linea[..10].parse().expect("sitio");
            assert!(
                b[donde..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "{linea}"
            );
        }
    }
}
