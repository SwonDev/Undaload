//! Va montando los bloques de un capítulo según llega el texto, venga de donde venga.

use crate::modelo::{Alinea, Bloque, Celda, Clase, Destino, Enlace, Medio, Parrafo, Tramo, estilo};
use crate::{MAX_BLOQUES, MAX_TEXTO};

/// Filas y columnas de una tabla dentro de un libro.
const MAX_FILAS: usize = 5000;
const MAX_COLUMNAS: usize = 64;
const MAX_ANCLAS: usize = 200_000;
/// Bytes de un párrafo. Quien lo pinta lo mide entero, y uno de megas son gigas: el que pasa sigue en otro, sin sangrar.
pub(crate) const MAX_PARRAFO: usize = 32_000;

/// Un sitio al que se puede ir por su nombre.
#[derive(Debug)]
pub(crate) struct Ancla {
    pub(crate) nombre: String,
    pub(crate) bloque: u32,
    pub(crate) byte: u32,
}

/// Una casilla que ocupa más de una fila.
#[derive(Clone, Copy, Debug)]
struct Baja {
    columna: usize,
    ancho: u16,
    cabecera: bool,
    /// En qué fila está, y hasta cuál llega.
    fila: usize,
    hasta: usize,
}

/// Lo que llevamos de un capítulo.
#[derive(Debug, Default)]
pub(crate) struct Obra {
    pub(crate) bloques: Vec<Bloque>,
    pub(crate) anclas: Vec<Ancla>,
    /// Se ha llegado a un tope y lo demás no entra.
    pub(crate) lleno: bool,
    p: Parrafo,
    letras: usize,
    tabla: Option<Vec<Vec<Celda>>>,
    /// Las casillas que siguen en las filas de abajo.
    bajan: Vec<Baja>,
    /// El último bloque fue un título: el siguiente párrafo no se sangra.
    tras_titulo: bool,
    /// En las tablas valen los enlaces y las imágenes: en una enciclopedia, media página va dentro de ellas.
    web: bool,
    /// Las imágenes de la tabla que se está montando: van delante de ella.
    de_la_tabla: Vec<Bloque>,
    /// El enlace que sigue abierto: dónde empieza en este párrafo y a dónde va. Uno puede coger varios.
    enlazando: Option<(u32, String)>,
}

impl Obra {
    /// Una página de una enciclopedia.
    pub(crate) fn web() -> Self {
        Self {
            web: true,
            ..Self::default()
        }
    }

    /// Cuánto se lleva escrito del párrafo o de la casilla: sirve para saber dónde empieza un enlace.
    pub(crate) fn aqui(&self) -> u32 {
        let de_la_casilla = self.tabla.as_ref().filter(|_| self.web);
        let casilla = de_la_casilla.and_then(|t| t.last()?.last());
        casilla.map_or(self.p.texto.len(), |c| c.texto.len()) as u32
    }

    pub(crate) fn en_tabla(&self) -> bool {
        self.tabla.is_some()
    }

    /// Cómo es el párrafo que empieza. Solo vale si aún no se ha escrito nada en él.
    pub(crate) fn como(&mut self, clase: Clase, alinea: Alinea) {
        if self.p.texto.is_empty() {
            self.p.clase = clase;
            self.p.alinea = alinea;
        }
    }

    /// Cambia solo cómo se arrima el párrafo que empieza.
    pub(crate) fn arrimar(&mut self, alinea: Alinea) {
        self.p.alinea = alinea;
    }

    /// La casilla que se acaba de abrir ocupa varias columnas.
    pub(crate) fn ensanchar(&mut self, columnas: u16) {
        if let Some(celda) = self.celda() {
            celda.ancho = columnas.clamp(1, MAX_COLUMNAS as u16);
        }
    }

    /// Añade al final lo que se fue montando aparte: las notas de un documento.
    pub(crate) fn pegar(&mut self, otra: Self) {
        if otra.bloques.is_empty() {
            return;
        }
        self.raya();
        let desde = self.bloques.len() as u32;
        self.anclas.extend(otra.anclas.into_iter().map(|a| Ancla {
            bloque: a.bloque + desde,
            ..a
        }));
        self.bloques.extend(otra.bloques);
        self.lleno |= otra.lleno;
    }

    pub(crate) fn salto_de_pagina(&mut self) {
        self.p.salto = true;
    }

    pub(crate) fn marca(&mut self, marca: String) {
        self.p.marca = Some(marca);
    }

    pub(crate) fn ancla(&mut self, nombre: String) {
        if nombre.is_empty() || nombre.len() > 512 || self.anclas.len() >= MAX_ANCLAS {
            return;
        }
        self.anclas.push(Ancla {
            nombre,
            bloque: self.bloques.len() as u32,
            byte: if self.en_tabla() { 0 } else { self.aqui() },
        });
    }

    /// Escribe texto. Con `tal` conserva los espacios y los saltos; si no, los junta como un navegador.
    pub(crate) fn escribir(&mut self, texto: &str, como: u8, tal: bool) {
        self.letras += texto.len();
        if self.letras > MAX_TEXTO {
            self.lleno = true;
        }
        if self.lleno {
            return;
        }
        if let Some(celda) = self.celda() {
            juntar(texto, &mut celda.texto);
            return;
        }
        let mut texto = texto;
        while self.p.texto.len() + texto.len() > MAX_PARRAFO {
            let cabe = MAX_PARRAFO.saturating_sub(self.p.texto.len());
            let corte = por_donde_partir(texto, cabe, self.p.texto.is_empty());
            self.escribir_seguido(&texto[..corte], como, tal);
            self.partir();
            texto = &texto[corte..];
        }
        self.escribir_seguido(texto, como, tal);
        // Si ya va largo y acaba una frase, mejor aquí que a la mitad de la que viene.
        if self.p.texto.len() > MAX_PARRAFO / 4 * 3 && self.p.texto.ends_with(". ") {
            self.partir();
        }
    }

    /// Acaba este párrafo y lo sigue en otro igual.
    fn partir(&mut self) {
        let (clase, alinea) = (self.p.clase, self.p.alinea);
        self.cortar();
        self.como(clase, alinea);
        self.tras_titulo = true;
    }

    fn escribir_seguido(&mut self, texto: &str, como: u8, tal: bool) {
        let de = self.aqui();
        if tal {
            for c in texto.chars() {
                match c {
                    '\r' => {}
                    '\t' => self.p.texto.push_str("    "),
                    c if c.is_control() && c != '\n' => {}
                    c => self.p.texto.push(c),
                }
            }
        } else {
            juntar(texto, &mut self.p.texto);
        }
        let a = self.aqui();
        if como == 0 || a == de {
            return;
        }
        match self.p.tramos.last_mut() {
            Some(t) if t.a == de && t.estilo == como => t.a = a,
            _ => self.p.tramos.push(Tramo {
                de,
                a,
                estilo: como,
            }),
        }
    }

    /// Un salto de línea dentro del párrafo.
    pub(crate) fn linea(&mut self) {
        if !self.en_tabla() && self.p.texto.len() >= MAX_PARRAFO {
            return self.partir();
        }
        let texto = match self.celda() {
            Some(celda) => &mut celda.texto,
            None => &mut self.p.texto,
        };
        while texto.ends_with(' ') {
            texto.pop();
        }
        texto.push('\n');
    }

    /// Empieza un enlace.
    pub(crate) fn abrir_enlace(&mut self, destino: &str) {
        if self.web {
            self.enlazando = Some((self.aqui(), destino.to_owned()));
        }
    }

    /// Enlaza lo escrito desde `de`. El destino va en crudo: lo resuelve el formato, que sabe qué es.
    pub(crate) fn enlace(&mut self, de: u32, destino: String, nota: bool) {
        const MAX_POR_PARRAFO: usize = 2000;
        let a = self.aqui();
        let de = self.enlazando.take().map_or(de, |(de, _)| de);
        if self.web
            && let Some(celda) = self.celda()
        {
            // Si se cerró en otra casilla, ahí no hay nada que enlazar.
            let entero = celda.texto.is_char_boundary(de as usize);
            if entero && de < a && celda.enlaces.len() < MAX_POR_PARRAFO {
                celda.enlaces.push(Enlace {
                    de,
                    a,
                    destino: Destino::Fuera(destino),
                    nota: false,
                });
            }
            return;
        }
        if self.en_tabla() || a <= de || self.p.enlaces.len() >= MAX_POR_PARRAFO {
            return;
        }
        let dicho = self.p.texto[de as usize..].trim();
        let corto = dicho.chars().count() <= 6;
        let subido = self
            .p
            .tramos
            .iter()
            .any(|t| t.de <= de && t.a >= a && t.estilo & estilo::SUBIDO != 0);
        let cita = dicho.starts_with(['[', '(', '*', '†']) || dicho.parse::<u16>().is_ok();
        // La que abre el párrafo es la de vuelta: está en la nota, no en el texto.
        let abre = self.p.texto[..de as usize].trim().is_empty();
        self.p.enlaces.push(Enlace {
            de,
            a,
            destino: Destino::Fuera(destino),
            nota: nota || (corto && !abre && (subido || cita)),
        });
    }

    /// Acaba el párrafo.
    pub(crate) fn cortar(&mut self) {
        if let Some(celda) = self.celda() {
            if !celda.texto.is_empty() && !celda.texto.ends_with('\n') {
                self.linea();
            }
            return;
        }
        if let Some((de, destino)) = self.enlazando.take() {
            // Lo de este párrafo queda enlazado, y lo del siguiente también lo estará.
            self.enlace(de, destino.clone(), false);
            self.enlazando = Some((0, destino));
        }
        let largo = if self.p.clase == Clase::Tal {
            self.p.texto.trim_end_matches('\n').len()
        } else {
            self.p.texto.trim_end().len()
        };
        let mut p = std::mem::take(&mut self.p);
        if largo == 0 {
            // El salto y la marca son del siguiente que traiga algo.
            self.p.salto = p.salto;
            self.p.marca = p.marca;
            return;
        }
        p.texto.truncate(largo);
        let largo = largo as u32;
        p.tramos.retain_mut(|t| {
            t.a = t.a.min(largo);
            t.de < t.a
        });
        p.enlaces.retain_mut(|e| {
            e.a = e.a.min(largo);
            e.de < e.a
        });
        p.sin_sangria =
            std::mem::replace(&mut self.tras_titulo, matches!(p.clase, Clase::Titulo(_)));
        self.poner(Bloque::Parrafo(p));
    }

    fn poner(&mut self, bloque: Bloque) {
        if self.bloques.len() >= MAX_BLOQUES {
            self.lleno = true;
        } else {
            self.bloques.push(bloque);
        }
    }

    pub(crate) fn imagen(&mut self, recurso: u32, descripcion: String) {
        if self.en_tabla() {
            if self.web {
                self.de_la_tabla.push(Bloque::Imagen {
                    recurso,
                    descripcion,
                });
            } else {
                self.escribir(&descripcion, 0, false);
            }
            return;
        }
        // En medio de un párrafo, la imagen va detrás: el párrafo no se parte.
        if self.p.texto.trim().is_empty() {
            self.p.texto.clear();
            self.p.tramos.clear();
            self.p.enlaces.clear();
        } else {
            self.cortar();
        }
        self.poner(Bloque::Imagen {
            recurso,
            descripcion,
        });
    }

    /// Un vídeo o un sonido. En una tabla no cabe: ahí queda su nombre.
    pub(crate) fn medio(&mut self, medio: Medio) {
        if self.en_tabla() {
            self.escribir(&medio.nombre, 0, false);
        } else {
            self.cortar();
            self.poner(Bloque::Medio(Box::new(medio)));
        }
    }

    pub(crate) fn raya(&mut self) {
        self.cortar();
        if !self.en_tabla() && !matches!(self.bloques.last(), Some(Bloque::Raya)) {
            self.poner(Bloque::Raya);
            self.tras_titulo = true;
        }
    }

    pub(crate) fn abrir_tabla(&mut self) {
        // Una tabla dentro de otra es texto de la casilla.
        if self.en_tabla() {
            self.cortar();
        } else {
            self.cortar();
            self.tabla = Some(Vec::new());
        }
    }

    pub(crate) fn fila(&mut self) {
        if let Some(filas) = &mut self.tabla {
            if filas.len() < MAX_FILAS {
                filas.push(Vec::new());
                self.bajan.retain(|b| b.hasta >= filas.len() - 1);
            } else {
                self.lleno = true;
            }
        }
    }

    pub(crate) fn abrir_celda(&mut self, cabecera: bool, ancho: u16) {
        self.abrir_celda_alta(cabecera, ancho, 1);
    }

    /// Una casilla que ocupa `alto` filas; cero, hasta la última. En las de abajo queda su hueco: sin él, lo que les
    /// sigue se correría a la columna de otro.
    pub(crate) fn abrir_celda_alta(&mut self, cabecera: bool, ancho: u16, alto: u16) {
        if self.tabla.as_ref().is_some_and(Vec::is_empty) {
            self.fila();
        }
        let Some(filas) = &mut self.tabla else {
            return;
        };
        let aqui = filas.len().saturating_sub(1);
        let Some(fila) = filas.last_mut() else {
            return;
        };
        let una = |cabecera, ancho| Celda {
            cabecera,
            ancho,
            ..Celda::default()
        };
        let mut columna: usize = fila.iter().map(|c| usize::from(c.ancho)).sum();
        while let Some(b) = self
            .bajan
            .iter()
            .find(|b| b.columna == columna && b.fila < aqui)
            && columna < MAX_COLUMNAS
        {
            fila.push(una(b.cabecera, b.ancho));
            columna += usize::from(b.ancho);
        }
        if columna >= MAX_COLUMNAS {
            return;
        }
        // Una fila más ancha que eso no se da por buena.
        let ancho = ancho.clamp(1, (MAX_COLUMNAS - columna) as u16);
        fila.push(una(cabecera, ancho));
        if alto != 1 {
            self.bajan.push(Baja {
                columna,
                ancho,
                cabecera,
                fila: aqui,
                hasta: match alto {
                    0 => MAX_FILAS,
                    n => aqui + usize::from(n) - 1,
                },
            });
        }
    }

    pub(crate) fn cerrar_tabla(&mut self) {
        let Some(mut filas) = self.tabla.take() else {
            return;
        };
        self.bajan.clear();
        for imagen in std::mem::take(&mut self.de_la_tabla) {
            self.poner(imagen);
        }
        for celda in filas.iter_mut().flatten() {
            let largo = celda.texto.trim_end().len();
            celda.texto.truncate(largo);
            celda.enlaces.retain_mut(|e| {
                e.a = e.a.min(largo as u32);
                e.de < e.a
            });
        }
        filas.retain(|f| f.iter().any(|c| !c.texto.is_empty()));
        // La última columna vacía es del que la hizo, que abrió una casilla de más.
        while filas.iter().any(|f| f.len() > 1)
            && filas
                .iter()
                .all(|f| f.last().is_none_or(|c| c.texto.is_empty()))
        {
            for fila in &mut filas {
                fila.pop();
            }
        }
        let columnas = filas.iter().map(Vec::len).max().unwrap_or(0);
        // Con una sola columna no es una tabla: es la manera antigua de poner un marco. Con la página entera en una
        // casilla, tampoco.
        let pagina = |c: &Celda| c.texto.len() > MAX_PARRAFO;
        if columnas == 1 || filas.iter().flatten().any(pagina) {
            // Ya se contó al llegar.
            self.letras = 0;
            for celda in filas.into_iter().flatten() {
                let mut desde = 0;
                for parte in celda.texto.split('\n') {
                    let hasta = desde + parte.len() as u32;
                    if !parte.trim().is_empty() {
                        self.escribir(parte, 0, false);
                        // Escrito igual que estaba, sus enlaces siguen en su sitio.
                        if self.p.texto == parte {
                            let suyos = celda
                                .enlaces
                                .iter()
                                .filter(|e| e.de >= desde && e.a <= hasta);
                            self.p.enlaces = suyos
                                .map(|e| Enlace {
                                    de: e.de - desde,
                                    a: e.a - desde,
                                    ..e.clone()
                                })
                                .collect();
                        }
                        self.cortar();
                    }
                    desde = hasta + 1;
                }
            }
        } else if columnas > 1 {
            self.poner(Bloque::Tabla(filas));
        }
    }

    fn celda(&mut self) -> Option<&mut Celda> {
        self.tabla.as_mut()?.last_mut()?.last_mut()
    }

    /// Lo que ha salido, con lo que quedara a medias.
    pub(crate) fn acabar(mut self) -> Self {
        self.cerrar_tabla();
        self.cortar();
        self
    }
}

/// Por dónde se parte un texto para que quepa: detrás de una frase, de una palabra o, si `como_sea`, donde toque. Cero si
/// tiene que empezar en el párrafo siguiente.
fn por_donde_partir(texto: &str, cabe: usize, como_sea: bool) -> usize {
    let cabe = texto.floor_char_boundary(cabe);
    let suyo = &texto[..cabe];
    // Una frase cerca del final: por acabar bien no se deja medio párrafo.
    let cola = suyo.floor_char_boundary(cabe / 2);
    let frase = |fin: &str| suyo[cola..].rfind(fin).map(|i| cola + i + fin.len());
    frase("\n")
        .or_else(|| frase(". "))
        .or_else(|| suyo.rfind(char::is_whitespace).map(|i| i + 1))
        .unwrap_or(if como_sea { cabe } else { 0 })
}

/// Añade texto juntando los espacios y los saltos en uno, como un navegador.
fn juntar(texto: &str, donde: &mut String) {
    for c in texto.chars() {
        if c.is_ascii_whitespace() {
            if !donde.is_empty() && !donde.ends_with([' ', '\n']) {
                donde.push(' ');
            }
        } else if !c.is_control() && !matches!(c, '\u{ad}' | '\u{feff}' | '\u{200b}') {
            // Los guiones blandos que trae los quita: los pone quien pagina, según el idioma.
            donde.push(c);
        }
    }
}
