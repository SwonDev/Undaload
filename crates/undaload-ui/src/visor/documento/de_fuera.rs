//! Preguntarle al asistente por un libro, un PDF o unos subtítulos sin abrirlos: lo mismo que hace el panel de
//! preguntar del visor, y con sus mismas reglas. Lo abre el taller, encerrado.
//!
//! De un libro empezado solo se saca lo leído, salvo que la persona pida el libro entero.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_brain::agente::cerebro::Cerebro;
use undaload_brain::agente::lector;
use undaload_brain::client::ChatError;
use undaload_engines::recuerdos::partir::formatear_segundo;
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{
    Bloque, Capitulo, Hoja, Lectura, Libro, Parrafo, Sitio, Subtitulos,
};
use undaload_engines::taller::{
    self, Clase, Documento, Fallo, Lanzador, Limites, Taller, Urgencia,
};
use undaload_navega::documento::{MAX_DE_WEB, nombre_de};

use super::apuntes::capitulo_de;
use super::libro::leer_sitio;
use super::papel;
use super::preguntar::{CABEN, Cubre, Pasaje, con_que, reunir};

/// Letras de cada párrafo, en lo que no los trae hechos.
const DE_UN_PARRAFO: usize = 600;
/// Páginas escaneadas que se leen de una vez, y lo que se les deja entre todas: cada una lleva un segundo o dos.
const ESCANEADAS: usize = 40;
const PARA_ESCANEADAS: Duration = Duration::from_secs(120);

/// Qué se quiere sacar.
pub struct Pedido {
    pub ruta: PathBuf,
    pub que: String,
    /// Por dónde va la persona, si lo ha empezado. Nada, si se quiere entero.
    pub marca: Option<Marca>,
    /// Las letras que caben, si es para que lo lea el propio asistente.
    pub para_seguir: Option<usize>,
    /// Con qué se arranca el taller, si no es con la propia app.
    pub lanzador: Option<Lanzador>,
}

/// Un documento tal como lo ha servido una web.
pub struct DeUnaWeb {
    pub cuerpo: Vec<u8>,
    pub direccion: String,
    /// Sus cabeceras `Content-Type` y `Content-Disposition`, si las trae.
    pub tipo: Option<String>,
    pub disposicion: Option<String>,
}

/// Cómo se dice dónde está algo.
#[derive(Debug)]
enum Senas {
    Paginas,
    /// Cómo se llama cada hoja, y qué filas junta cada párrafo.
    Hojas(Vec<(String, Vec<usize>)>),
    Capitulos {
        libro: Arc<Libro>,
        letras: Vec<usize>,
    },
    /// El segundo en que empieza cada párrafo.
    Minutos(Vec<u32>),
}

impl Senas {
    fn de(&self, a: Sitio) -> String {
        match self {
            Self::Paginas => tf!("página {}", a.capitulo + 1),
            Self::Hojas(todas) => {
                let suya = todas.get(a.capitulo as usize);
                let fila = suya.and_then(|(_, filas)| filas.get(a.bloque as usize));
                let fila = fila.copied().unwrap_or(1);
                match suya
                    .map(|(n, _)| titulo_limpio(n))
                    .filter(|n| !n.is_empty())
                {
                    Some(nombre) => tf!("hoja «{nombre}», fila {fila}"),
                    None => tf!("fila {fila}"),
                }
            }
            Self::Capitulos { libro, letras } => {
                let suyo = capitulo_de(&libro.indice, a)
                    .map(|i| titulo_limpio(&libro.indice[i].titulo))
                    .filter(|t| !t.is_empty());
                if let Some(suyo) = suyo {
                    return format!("«{suyo}»");
                }
                let antes = libro
                    .capitulos
                    .get(a.capitulo as usize)
                    .into_iter()
                    .flat_map(|c| c.bloques.iter().take(a.bloque as usize));
                let van = letras.get(a.capitulo as usize).copied().unwrap_or(0)
                    + antes.map(Bloque::letras).sum::<usize>();
                let total = letras.last().copied().unwrap_or(0).max(1);
                tf!("al {} %", van * 100 / total)
            }
            Self::Minutos(de) => formatear_segundo(de.get(a.bloque as usize).copied().unwrap_or(0)),
        }
    }
}

/// Un título lo ha escrito quien hizo el libro: sin letras escondidas y corto. Nada, si trae un enlace.
fn titulo_limpio(titulo: &str) -> String {
    const LARGO: usize = 80;
    if titulo.contains("://") || titulo.to_lowercase().contains("www.") {
        return String::new();
    }
    let visto = lector::sin_lo_escondido(titulo);
    let junto = visto.split_whitespace().collect::<Vec<_>>().join(" ");
    junto.chars().take(LARGO).collect()
}

/// Lo que se le da al modelo de un documento.
#[derive(Debug)]
pub struct Sacado {
    pasajes: Vec<String>,
    /// Dónde está cada pasaje.
    sitios: Vec<String>,
    cubre: Cubre,
    /// Es de todo el documento, y no solo de lo leído.
    entero: bool,
    /// Las páginas escaneadas que no ha dado tiempo a leer.
    sin_leer: usize,
}

/// Abre el documento y saca lo que tiene que ver con lo que se pregunta.
///
/// # Errors
/// Lo que se le dice a la persona si no se puede leer o no trae texto.
pub async fn sacar(
    pedido: Pedido,
    parecidos: Option<impl Future<Output = Vec<String>> + Send>,
) -> Result<Sacado, String> {
    let Pedido {
        ruta,
        que,
        marca,
        para_seguir,
        lanzador,
    } = pedido;
    let abierto = en_un_hilo(move || abrir(lanzador, &ruta)).await?;
    escoger_de(abierto, que, marca, para_seguir, parecidos).await
}

/// Lo mismo con lo que ha servido una web. Lo lee el taller, encerrado, y ni se guarda ni llega a tener nombre en el disco.
///
/// # Errors
/// Como [`sacar`].
pub async fn de_una_web(
    de: DeUnaWeb,
    que: String,
    para_seguir: Option<usize>,
    lanzador: Option<Lanzador>,
) -> Result<Sacado, String> {
    let abierto = en_un_hilo(move || {
        let nombre = nombre_de(de.tipo.as_deref(), de.disposicion.as_deref(), &de.direccion);
        if de.cuerpo.len() > MAX_DE_WEB {
            return Err(Fallo::Demasiado);
        }
        let archivo = sin_nombre(&de.cuerpo).map_err(|e| Fallo::SinTaller(e.to_string()))?;
        drop(de);
        let taller = un_taller(lanzador)?;
        abierto(&taller.abrir_como(archivo, &nombre), &nombre)
    })
    .await?;
    escoger_de(
        abierto,
        que,
        None,
        para_seguir,
        None::<std::future::Ready<Vec<String>>>,
    )
    .await
}

/// Un archivo que ya no está en ninguna carpeta: existe mientras esté abierto, y nadie más lo puede abrir.
fn sin_nombre(b: &[u8]) -> std::io::Result<std::fs::File> {
    use std::io::{Seek as _, Write as _};
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static VAN: AtomicU64 = AtomicU64::new(0);
    let n = VAN.fetch_add(1, Ordering::Relaxed);
    let ruta = std::env::temp_dir().join(format!("undaload-de-web-{}-{n}", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&ruta)?;
    // Antes de escribir nada en él.
    std::fs::remove_file(&ruta)?;
    f.write_all(b)?;
    f.rewind()?;
    Ok(f)
}

/// Abre algo en un hilo de fondo, y dice lo que pasa con palabras de la app.
async fn en_un_hilo(
    abre: impl FnOnce() -> Result<Abierto, Fallo> + Send + 'static,
) -> Result<Abierto, String> {
    let no = || t!("No se ha podido leer.").to_owned();
    tokio::task::spawn_blocking(abre)
        .await
        .map_err(|e| {
            undaload_sistema::diario::anotar("asistente", e);
            no()
        })?
        .map_err(|f| match f {
            Fallo::ConClave => t!("Tiene contraseña. Ábrelo tú, y pregunta desde ahí.").to_owned(),
            Fallo::ConDrm => {
                t!("Está protegido por quien lo vende, y no se puede leer.").to_owned()
            }
            Fallo::Vacio => t!("Aquí no hay texto con el que contestar.").to_owned(),
            f => {
                undaload_sistema::diario::anotar("asistente", f);
                no()
            }
        })
}

/// De lo abierto, lo que tiene que ver con lo que se pregunta.
async fn escoger_de(
    abierto: Abierto,
    que: String,
    marca: Option<Marca>,
    para_seguir: Option<usize>,
    parecidos: Option<impl Future<Output = Vec<String>> + Send>,
) -> Result<Sacado, String> {
    let Abierto {
        libro,
        senas,
        sin_leer,
    } = abierto;
    // Solo un libro se lee poco a poco: un PDF o unos subtítulos se miran enteros, como en el visor.
    let hasta = marca
        .filter(|m| matches!(senas, Senas::Capitulos { .. }) && m.avance() < 1.0)
        .and_then(|m| leer_sitio(&m.donde))
        .filter(|a| *a > libro.comienzo);
    let suyo = Arc::clone(&libro);
    let (pasajes, cubre) = reunir(
        para_seguir.unwrap_or(CABEN),
        Box::new(move || suyo),
        hasta,
        que,
        parecidos,
    )
    .await
    .ok_or_else(|| {
        let nada = || t!("Aquí no hay texto con el que contestar.").to_owned();
        lo_que_falta(sin_leer).unwrap_or_else(nada)
    })?;
    Ok(Sacado {
        sitios: pasajes.iter().map(|p| senas.de(p.sitio)).collect(),
        pasajes: pasajes.iter().map(Pasaje::para_el).collect(),
        cubre,
        entero: hasta.is_none(),
        sin_leer,
    })
}

fn lo_que_falta(sin_leer: usize) -> Option<String> {
    match sin_leer {
        0 => None,
        1 => Some(t!("Queda una página escaneada sin leer.").to_owned()),
        n => Some(tf!("Quedan {n} páginas escaneadas sin leer.")),
    }
}

impl Sacado {
    /// Lo que hay que saber de lo que falta, si falta algo.
    #[must_use]
    pub fn falta(&self) -> Option<String> {
        lo_que_falta(self.sin_leer)
    }

    /// Lo que contesta a `pregunta`, con de dónde sale cada cosa y con qué se ha contestado.
    ///
    /// # Errors
    /// Si el motor no puede contestar.
    pub async fn contestar<C: Cerebro>(
        &self,
        cerebro: &C,
        pregunta: &str,
    ) -> Result<String, ChatError> {
        let c = lector::del_libro(cerebro, &self.pasajes, self.entero, pregunta).await?;
        let sitios: Vec<&str> = c
            .citas
            .iter()
            .filter_map(|i| self.sitios.get(*i).map(String::as_str))
            .collect();
        let mut dicho = con_sus_sitios(&c.dicho, &sitios);
        dicho.push_str("\n\n");
        dicho.push_str(con_que(self.cubre, self.entero));
        if let Some(falta) = self.falta() {
            dicho.push(' ');
            dicho.push_str(&falta);
        }
        if !self.entero {
            dicho.push(' ');
            dicho.push_str(t!(
                "Si quieres que mire también lo que te falta por leer, dímelo."
            ));
        }
        Ok(dicho)
    }

    /// Lo sacado, para que lo lea el propio asistente: los pasajes, cada uno con su sitio, hasta `caben` letras.
    pub fn seguido(&self, caben: usize) -> String {
        let mut quedan = caben;
        let mut sale = String::new();
        for (sitio, p) in self.sitios.iter().zip(&self.pasajes) {
            let uno = format!("[{sitio}] {p}\n");
            let mide = uno.chars().count();
            if mide > quedan {
                break;
            }
            quedan -= mide;
            sale.push_str(&uno);
        }
        if sale.is_empty() {
            sale = self.pasajes.concat().chars().take(caben).collect();
        }
        sale
    }
}

/// Cambia «[1][2]» por el sitio de cada una, dicho una vez: «(página 3, página 8)».
fn con_sus_sitios(dicho: &str, sitios: &[&str]) -> String {
    let mut sale = String::new();
    let mut juntos: Vec<&str> = Vec::new();
    let cerrar = |sale: &mut String, juntos: &mut Vec<&str>| {
        if !juntos.is_empty() {
            if !sale.is_empty() && !sale.ends_with(char::is_whitespace) {
                sale.push(' ');
            }
            sale.push_str(&format!("({})", juntos.join(", ")));
            juntos.clear();
        }
    };
    let mut resto = dicho;
    while !resto.is_empty() {
        let cita = resto
            .strip_prefix('[')
            .and_then(|d| d.split_once(']'))
            .and_then(|(n, detras)| {
                let i = n.parse::<usize>().ok()?.checked_sub(1)?;
                Some((*sitios.get(i)?, detras))
            });
        if let Some((sitio, detras)) = cita {
            if !juntos.contains(&sitio) {
                juntos.push(sitio);
            }
            resto = detras;
            continue;
        }
        cerrar(&mut sale, &mut juntos);
        let corte = resto
            .char_indices()
            .skip(1)
            .find(|(_, c)| *c == '[')
            .map_or(resto.len(), |(i, _)| i);
        sale.push_str(&resto[..corte]);
        resto = &resto[corte..];
    }
    cerrar(&mut sale, &mut juntos);
    sale
}

/// Un documento ya abierto.
struct Abierto {
    libro: Arc<Libro>,
    senas: Senas,
    sin_leer: usize,
}

fn un_taller(puesto: Option<Lanzador>) -> Result<Taller, Fallo> {
    let lanzador = super::lanzador(puesto).map_err(|e| Fallo::SinTaller(e.to_string()))?;
    Ok(Taller::nuevo(lanzador, Limites::default()))
}

/// Lo lee entero. Se llama en un hilo de fondo.
fn abrir(puesto: Option<Lanzador>, ruta: &Path) -> Result<Abierto, Fallo> {
    let taller = un_taller(puesto)?;
    let doc = taller::abrir(&taller, ruta)
        .map_err(|e| Fallo::SinTaller(undaload_engines::fallos::en_frase(e)))?;
    abierto(
        &doc,
        &ruta.file_name().unwrap_or_default().to_string_lossy(),
    )
}

fn abierto(doc: &Documento, nombre: &str) -> Result<Abierto, Fallo> {
    let con = |(libro, senas)| Abierto {
        libro,
        senas,
        sin_leer: 0,
    };
    match doc.indice().esperar() {
        Ok(i) if i.clase == Clase::Pdf => return Ok(por_paginas(doc, i.paginas)),
        // Un EPUB o un Word son un comprimido para quien no sabe leerlos.
        Ok(_) | Err(Fallo::Desconocido) => {}
        Err(e) => return Err(e),
    }
    match doc.lectura(nombre).esperar()? {
        Lectura::Libro(l) => Ok(con(de_capitulos(con_sus_tablas(*l)))),
        Lectura::Texto(t) => Ok(con(de_capitulos(en_parrafos(&t.contenido)))),
        Lectura::Subtitulos(s) => {
            let (libro, minutos) = de_subtitulos(&s);
            Ok(con((Arc::new(libro), Senas::Minutos(minutos))))
        }
        Lectura::Hojas(h) => {
            let (libro, hojas) = de_hojas(&h);
            Ok(con((Arc::new(libro), Senas::Hojas(hojas))))
        }
        _ => Err(Fallo::Desconocido),
    }
}

/// Un PDF, página a página. De las que son una foto se leen las letras, hasta donde da el tiempo.
fn por_paginas(doc: &Documento, paginas: u32) -> Abierto {
    let hasta = Instant::now() + PARA_ESCANEADAS;
    let (leidas, sin_leer) = (Cell::new(0), Cell::new(0));
    let libro = papel::en_libro(paginas, |p| {
        let mut hoja = doc.pagina_pdf(p, Urgencia::Ya).esperar().ok()?;
        if hoja.texto.trim().is_empty() {
            if leidas.get() >= ESCANEADAS || Instant::now() >= hasta {
                sin_leer.set(sin_leer.get() + 1);
                return None;
            }
            leidas.set(leidas.get() + 1);
            // Una en blanco también cuenta como leída: de ella no sale nada.
            match crate::reproduccion::captura::renglones(doc, p) {
                Ok(renglones) => hoja = taller::como_pagina(&renglones),
                // No es que no ponga nada: no se sabe, y se dice.
                Err(e) => {
                    undaload_sistema::diario::anotar("asistente", e);
                    sin_leer.set(sin_leer.get() + 1);
                    return None;
                }
            }
        }
        Some(Arc::new(taller::parrafos::trozos(&hoja)))
    });
    Abierto {
        libro: Arc::new(libro),
        senas: Senas::Paginas,
        sin_leer: sin_leer.get(),
    }
}

/// Las tablas de un documento, como texto en su mismo sitio: cada fila en un renglón.
fn con_sus_tablas(mut libro: Libro) -> Libro {
    const DE_UNA_TABLA: usize = 20_000;
    for b in libro.capitulos.iter_mut().flat_map(|c| &mut c.bloques) {
        let Bloque::Tabla(filas) = b else { continue };
        let mut texto = String::new();
        for fila in filas.iter() {
            if texto.len() > DE_UNA_TABLA {
                break;
            }
            let casillas: Vec<&str> = fila.iter().map(|c| c.texto.trim()).collect();
            texto.push_str(&casillas.join(" | "));
            texto.push('\n');
        }
        *b = Bloque::Parrafo(Parrafo {
            texto,
            ..Parrafo::default()
        });
    }
    libro
}

/// Una hoja de cálculo: cada fila dice cómo se llama cada columna, para que se entienda suelta. Van juntas las que caben en
/// un párrafo, y se sabe en cuál empieza.
fn de_hojas(hojas: &[Hoja]) -> (Libro, Vec<(String, Vec<usize>)>) {
    let mut libro = Libro::default();
    let mut senas = Vec::new();
    for h in hojas {
        let (mut parrafos, mut empiezan): (Vec<String>, Vec<usize>) = (Vec::new(), Vec::new());
        let nombres = &h.tabla.cabecera;
        // La primera fila de datos es la segunda, si la de arriba son los nombres.
        let primera = if nombres.is_empty() { 1 } else { 2 };
        for (i, fila) in h.tabla.filas.iter().enumerate() {
            let casillas: Vec<String> = fila
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.trim().is_empty())
                .map(
                    |(j, c)| match nombres.get(j).filter(|n| !n.trim().is_empty()) {
                        Some(n) => format!("{}: {}", n.trim(), c.trim()),
                        None => c.trim().to_owned(),
                    },
                )
                .collect();
            if casillas.is_empty() {
                continue;
            }
            let dicha = casillas.join(" · ");
            match parrafos.last_mut() {
                Some(p) if p.len() + dicha.len() <= DE_UN_PARRAFO => {
                    p.push('\n');
                    p.push_str(&dicha);
                }
                _ => {
                    parrafos.push(dicha);
                    empiezan.push(i + primera);
                }
            }
        }
        libro.capitulos.extend(de_uno(parrafos).capitulos);
        senas.push((h.nombre.clone(), empiezan));
    }
    (libro, senas)
}

fn de_capitulos(libro: Libro) -> (Arc<Libro>, Senas) {
    let libro = Arc::new(libro);
    let senas = Senas::Capitulos {
        letras: libro.letras(),
        libro: Arc::clone(&libro),
    };
    (libro, senas)
}

fn de_uno(parrafos: Vec<String>) -> Libro {
    let bloques = parrafos
        .into_iter()
        .map(|texto| {
            Bloque::Parrafo(Parrafo {
                texto,
                ..Parrafo::default()
            })
        })
        .collect();
    Libro {
        capitulos: vec![Capitulo { bloques }],
        ..Libro::default()
    }
}

/// Un texto sin más, por párrafos: acaban en una línea vacía o cuando ya son largos.
fn en_parrafos(texto: &str) -> Libro {
    let mut hay: Vec<String> = Vec::new();
    let mut nuevo = true;
    for l in texto.lines() {
        if l.trim().is_empty() {
            nuevo = true;
            continue;
        }
        match hay.last_mut() {
            Some(p) if !nuevo && p.len() + l.len() <= DE_UN_PARRAFO => {
                p.push('\n');
                p.push_str(l);
            }
            _ => hay.push(l.to_owned()),
        }
        nuevo = false;
    }
    de_uno(hay)
}

/// Las frases, de unas cuantas en unas cuantas, y en qué segundo empieza cada grupo.
fn de_subtitulos(s: &Subtitulos) -> (Libro, Vec<u32>) {
    let mut hay: Vec<String> = Vec::new();
    let mut minutos = Vec::new();
    for f in &s.frases {
        match hay.last_mut() {
            Some(p) if p.len() + f.texto.len() <= DE_UN_PARRAFO / 2 => {
                p.push('\n');
                p.push_str(&f.texto);
            }
            _ => {
                hay.push(f.texto.clone());
                minutos.push(u32::try_from(f.de / 1000).unwrap_or(u32::MAX));
            }
        }
    }
    (de_uno(hay), minutos)
}

#[cfg(test)]
mod pruebas {
    use undaload_brain::agente::cerebro::{Con, Contesta, Dicho};
    use undaload_engines::taller::lectura::{Frase, Punto};

    use super::*;

    fn en(capitulo: u32, bloque: u32) -> Sitio {
        Sitio {
            capitulo,
            bloque,
            byte: 0,
        }
    }

    #[test]
    fn cada_cosa_lleva_su_sitio_una_vez() {
        let sitios = ["página 3", "página 8", "página 3"];
        for (dicho, sale) in [
            ("Era Ana. [1][2]", "Era Ana. (página 3, página 8)"),
            (
                "Era Ana [1]. Se fue [2].",
                "Era Ana (página 3). Se fue (página 8).",
            ),
            ("Era Ana. [1][3]", "Era Ana. (página 3)"),
            // Lo que no es una cita se queda: también un corchete suyo o un número que no hay.
            ("Pone [sic] y [9].", "Pone [sic] y [9]."),
            ("Ahí no lo dice.", "Ahí no lo dice."),
        ] {
            assert_eq!(con_sus_sitios(dicho, &sitios), sale);
        }
    }

    #[test]
    fn el_sitio_se_dice_por_capitulo_o_por_lo_que_se_lleva() {
        let mut libro = de_uno(vec!["a".repeat(50), "b".repeat(50)]);
        let (_, senas) = de_capitulos(libro.clone());
        assert_eq!(senas.de(en(0, 1)), "al 50 %");
        libro.indice = vec![Punto {
            titulo: "La  subida".into(),
            nivel: 0,
            sitio: Sitio::default(),
        }];
        let (_, senas) = de_capitulos(libro.clone());
        assert_eq!(senas.de(en(0, 1)), "«La subida»");
        libro.indice[0].titulo = "Más en https://faro.example".into();
        let (_, senas) = de_capitulos(libro);
        assert_eq!(senas.de(en(0, 1)), "al 50 %");
        assert_eq!(Senas::Paginas.de(en(4, 0)), "página 5");
    }

    /// Contesta siempre lo mismo, y se queda con las órdenes que se le dan.
    struct Lee(&'static str, std::sync::Mutex<String>);

    impl Cerebro for Lee {
        async fn contestar(
            &self,
            ordenes: &str,
            _: &[Dicho],
            _: Con,
            _: &(dyn Fn(&str) + Send + Sync),
        ) -> Result<Contesta, ChatError> {
            ordenes.clone_into(&mut self.1.lock().expect("cerrojo"));
            Ok(Contesta {
                texto: self.0.to_owned(),
                ..Contesta::default()
            })
        }
    }

    #[tokio::test]
    async fn dice_de_donde_sale_y_si_solo_ha_mirado_lo_leido() {
        for entero in [false, true] {
            let sacado = Sacado {
                pasajes: vec!["Llegó Ana.".into(), "Traía un cofre.".into()],
                sitios: vec!["página 1".into(), "página 4".into()],
                cubre: Cubre::Todo,
                entero,
                sin_leer: 0,
            };
            let lee = Lee("Un cofre. [p2]", std::sync::Mutex::default());
            let dicho = sacado.contestar(&lee, "¿Qué traía?").await.expect("va");
            assert!(dicho.starts_with("Un cofre. (página 4)\n\n"), "{dicho}");
            assert_eq!(dicho.contains("te falta por leer"), !entero);
            // A quien lo está leyendo no se le cuenta lo que viene.
            let ordenes = lee.1.lock().expect("cerrojo").clone();
            assert_eq!(ordenes.contains("está leyendo"), !entero);
            assert_eq!(sacado.seguido(25), "[página 1] Llegó Ana.\n");
        }
    }

    #[test]
    fn de_unos_subtitulos_se_dice_el_minuto() {
        let frase = |de: u64, texto: String| Frase {
            de,
            a: de + 1,
            texto,
        };
        let (libro, minutos) = de_subtitulos(&Subtitulos {
            formato: "SRT".into(),
            frases: vec![
                frase(1_000, "Hola.".into()),
                frase(2_000, "¿Quién es?".into()),
                frase(3_725_000, "Adiós. ".repeat(60)),
            ],
        });
        assert_eq!(minutos, [1, 3_725]);
        assert_eq!(libro.capitulos[0].bloques.len(), 2);
        assert_eq!(Senas::Minutos(minutos).de(en(0, 1)), "1:02:05");
    }

    /// De una escaneada que no se ha podido leer se decía que no tenía texto.
    #[tokio::test]
    async fn lo_escaneado_que_no_se_ha_leido_no_pasa_por_vacio() {
        for (sin_leer, dice) in [
            (0, "Aquí no hay texto con el que contestar."),
            (1, "Queda una página escaneada sin leer."),
            (3, "Quedan 3 páginas escaneadas sin leer."),
        ] {
            let abierto = Abierto {
                libro: Arc::new(Libro::default()),
                senas: Senas::Paginas,
                sin_leer,
            };
            let nadie = None::<std::future::Ready<Vec<String>>>;
            let fin = escoger_de(abierto, "¿Qué pone?".to_owned(), None, None, nadie).await;
            assert_eq!(fin.err().as_deref(), Some(dice));
        }
    }

    #[test]
    fn lo_que_llega_de_una_web_no_deja_nada_en_el_disco() {
        use std::io::Read as _;
        use std::os::unix::fs::MetadataExt as _;
        let mut f = sin_nombre(b"secreto").expect("se puede");
        let m = f.metadata().expect("sigue abierto");
        assert_eq!((m.nlink(), m.mode() & 0o777), (0, 0o600));
        let mut leido = String::new();
        f.read_to_string(&mut leido).expect("se lee");
        assert_eq!(leido, "secreto");
    }

    #[test]
    fn de_una_hoja_se_dice_la_fila_y_cada_dato_lleva_su_columna() {
        use undaload_engines::taller::lectura::Tabla;
        let fila = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
        let hoja = |nombre: &str, cabecera: Vec<String>, filas| Hoja {
            nombre: nombre.into(),
            tabla: Tabla {
                cabecera,
                filas,
                columnas: 2,
                ..Tabla::default()
            },
        };
        let larga = "x".repeat(DE_UN_PARRAFO);
        let filas = vec![
            fila("enero", "3"),
            fila("", ""),
            fila("febrero", ""),
            fila(&larga, "9"),
        ];
        let (libro, senas) = de_hojas(&[
            hoja("Ventas", fila("Mes", "Total"), filas),
            hoja("", Vec::new(), vec![fila("a", "b")]),
        ]);
        let textos = |i: usize| -> Vec<&str> {
            libro.capitulos[i]
                .bloques
                .iter()
                .filter_map(Bloque::texto)
                .collect()
        };
        assert_eq!(textos(0)[0], "Mes: enero · Total: 3\nMes: febrero");
        assert!(textos(0)[1].ends_with(" · Total: 9"));
        assert_eq!(textos(1), ["a · b"]);
        let senas = Senas::Hojas(senas);
        assert_eq!(senas.de(en(0, 0)), "hoja «Ventas», fila 2");
        assert_eq!(senas.de(en(0, 1)), "hoja «Ventas», fila 5");
        assert_eq!(senas.de(en(1, 0)), "fila 1");
    }

    #[test]
    fn las_tablas_de_un_documento_tambien_se_leen() {
        use undaload_engines::taller::lectura::Celda;
        let una = |t: &str| Celda {
            texto: t.into(),
            ancho: 1,
            ..Celda::default()
        };
        let mut libro = de_uno(vec!["Antes.".into()]);
        let tabla = vec![
            vec![una("Puerto"), una("Hora")],
            vec![una("Vigo"), una("9:30")],
        ];
        libro.capitulos[0].bloques.push(Bloque::Tabla(tabla));
        let libro = con_sus_tablas(libro);
        assert_eq!(
            libro.capitulos[0].bloques[1].texto(),
            Some("Puerto | Hora\nVigo | 9:30\n")
        );
    }

    #[test]
    fn un_texto_sin_mas_se_parte_en_parrafos() {
        let linea = "x".repeat(400);
        let l = en_parrafos(&format!("Uno.\nSigue.\n\n\nDos.\n\n{linea}\n{linea}"));
        let hay: Vec<&str> = l.capitulos[0]
            .bloques
            .iter()
            .filter_map(Bloque::texto)
            .collect();
        assert_eq!(hay, ["Uno.\nSigue.", "Dos.", &linea, &linea]);
    }
}
