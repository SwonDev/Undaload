//! Una enciclopedia en el lector: cada artículo es un libro de un capítulo, y al seguir un enlace se cambia de libro sin
//! salir de la ventana. Señales y subrayados van con su artículo; por dónde se iba, con la enciclopedia.

use std::sync::Arc;

use rune::Tx;
use undaload_engines::taller;
use undaload_engines::taller::lectura::Sitio;
use undaload_engines::taller::lectura::zim::{Abierta, Articulo, Enciclopedia, Titulo};

use super::super::apuntes::Apuntes;
use super::{Lector, Panel, escribir_sitio, leer_sitio};
use crate::errores::Sujeto;
use crate::state::{State, Tono};
use crate::visor::documento::pagina::{Compuesto, componer};
use crate::visor::{Pase, avisar};

/// Artículos que se enseñan mientras se escribe.
const A_LA_VISTA: u32 = 24;

textos! { const NO_ESTA: &str = t!("Ese artículo no está en esta enciclopedia"); }

/// Lo que se sabe de la enciclopedia abierta.
#[derive(Debug)]
pub(in crate::visor::documento) struct Tomo {
    pub ficha: Enciclopedia,
    /// Con qué se pide el artículo que se lee.
    pub ruta: String,
    /// El último que se ha pedido: si se pulsan dos enlaces, vale el segundo.
    turno: u64,
    pub yendo: bool,
    /// Los que se llaman como lo que se busca.
    pub titulos: Arc<Vec<Titulo>>,
}

/// De dónde se vino: de qué artículo, si es de una enciclopedia, y de qué sitio.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::visor::documento) struct Vuelta {
    pub(super) articulo: Option<String>,
    pub(super) sitio: Sitio,
}

/// Un artículo que llega, ya compuesto si se sabía cómo.
pub(super) struct Llegado {
    turno: u64,
    /// Se vuelve a él, y aquí se había quedado. Si no, se apunta de dónde se viene.
    a: Option<Sitio>,
    fin: Result<(Articulo, Apuntes, Option<Compuesto>), taller::Fallo>,
    vigente: u64,
}

pub(super) struct Titulados {
    que: String,
    hay: Vec<Titulo>,
}

/// Con qué se guardan los apuntes de un artículo.
pub(in crate::visor::documento) fn clave_de_articulo(clave: &str, ruta: &str) -> String {
    format!("{clave}#{ruta}")
}

/// Por dónde se iba: el sitio y, detrás de un espacio, en qué artículo.
pub(super) fn escribir_donde(sitio: Sitio, ruta: &str) -> String {
    format!("{} {ruta}", escribir_sitio(sitio))
}

/// En qué artículo se quedó.
pub(in crate::visor::documento) fn articulo_de(donde: &str) -> Option<&str> {
    donde.split_once(' ').map(|(_, ruta)| ruta)
}

impl Lector {
    /// Abre una enciclopedia por el artículo que trae.
    pub(in crate::visor::documento) fn de_enciclopedia(
        s: &State,
        pase: &Pase,
        abierta: Abierta,
        doc: Option<taller::Documento>,
        nombre: String,
        apuntes: Apuntes,
    ) -> Self {
        let Abierta { de, mut articulo } = abierta;
        articulo.libro.idioma.clone_from(&de.idioma);
        let mut l = Self::nuevo(s, pase, articulo.libro, doc, nombre, apuntes);
        let suyo = pase.marca.as_ref().and_then(|m| {
            let mismo = articulo_de(&m.donde) == Some(articulo.ruta.as_str());
            leer_sitio(&m.donde).filter(|_| mismo)
        });
        l.sitio = l.dentro(suyo.unwrap_or_default());
        l.tomo = Some(Tomo {
            ficha: de,
            ruta: articulo.ruta,
            turno: 0,
            yendo: false,
            titulos: Arc::default(),
        });
        l
    }

    pub(super) fn aqui(&self) -> Vuelta {
        Vuelta {
            articulo: self.tomo.as_ref().map(|t| t.ruta.clone()),
            sitio: self.sitio,
        }
    }

    /// Va a otro artículo. Con `a`, se vuelve a él y a ese sitio.
    pub(super) fn ir_a_articulo(
        &mut self,
        s: &mut State,
        ruta: &str,
        ancla: Option<&str>,
        a: Option<Sitio>,
    ) {
        let Some(tomo) = &mut self.tomo else { return };
        let Some(doc) = self.doc.clone() else {
            return s.avisar(Tono::Mal(Sujeto::del_visor(s)), *NO_ESTA);
        };
        tomo.turno += 1;
        tomo.yendo = true;
        let (turno, idioma) = (tomo.turno, tomo.ficha.idioma.clone());
        let (ruta, ancla) = (ruta.to_owned(), ancla.map(str::to_owned));
        let (forma, vigente) = (
            self.forma,
            self.vigente.load(std::sync::atomic::Ordering::Relaxed),
        );
        let (clave, motores) = (self.clave.clone(), s.entorno.motores());
        avisar(s, move || {
            let fin = doc
                .articulo(&ruta, ancla.as_deref())
                .esperar()
                .map(|mut a| {
                    a.libro.idioma = idioma;
                    let suyos = motores
                        .store()
                        .apuntes(&clave_de_articulo(&clave, &a.ruta))
                        .ok()
                        .flatten()
                        .and_then(|d| serde_json::from_str(&d).ok())
                        .unwrap_or_default();
                    // Con las páginas ya hechas no se ve un hueco entre un artículo y otro.
                    let compuesto = forma.and_then(|f| {
                        componer(&a.libro.capitulos[0], &a.libro.recursos, &f, &|| true)
                    });
                    (a, suyos, compuesto)
                });
            Box::new(Llegado {
                turno,
                a,
                fin,
                vigente,
            })
        });
    }

    pub(super) fn llega_articulo(&mut self, s: &mut State, pase: &mut Pase, llegado: Llegado) {
        let aqui = self.aqui();
        let Some(tomo) = &mut self.tomo else { return };
        if tomo.turno != llegado.turno {
            return;
        }
        tomo.yendo = false;
        let (articulo, apuntes, compuesto) = match llegado.fin {
            Ok(todo) => todo,
            Err(taller::Fallo::NoEsta | taller::Fallo::Vacio) => {
                s.avisar(Tono::Mal(Sujeto::del_visor(s)), *NO_ESTA);
                return;
            }
            Err(e) => {
                s.avisar(
                    Tono::Mal(Sujeto::del_visor(s)),
                    tf!("Ese artículo no se puede leer: {e}"),
                );
                return;
            }
        };
        if llegado.a.is_none() {
            self.apuntar_vuelta(aqui);
        }
        let sitio = llegado.a.unwrap_or(articulo.sitio);
        let misma_forma =
            self.vigente.load(std::sync::atomic::Ordering::Relaxed) == llegado.vigente;
        self.poner_articulo(articulo, apuntes, sitio);
        if let Some(mut c) = compuesto.filter(|_| misma_forma) {
            c.vez = self.vigente.load(std::sync::atomic::Ordering::Relaxed);
            self.compuestos.insert(0, Arc::new(c));
            self.pedidos.insert(0);
        }
        pase.titulo = self.libro.titulo.clone().unwrap_or_default();
        self.pedir(s);
        self.guardar_sitio(s);
    }

    /// Cambia lo que se lee por otro artículo. Lo del anterior que esté en camino ya no vale.
    pub(super) fn poner_articulo(&mut self, articulo: Articulo, apuntes: Apuntes, sitio: Sitio) {
        self.vigente
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.numero += 1;
        self.voz.parar();
        self.hojeo.parar();
        self.letras = articulo.libro.letras();
        self.libro = Arc::new(articulo.libro);
        self.apuntes = apuntes;
        self.compuestos.clear();
        self.pedidos.clear();
        self.trozo = None;
        self.laminas.clear();
        (self.cuenta, self.contando) = (None, false);
        (self.seleccion, self.nota, self.escribiendo) = (None, None, None);
        (self.hallazgos, self.hallado) = (Arc::default(), 0);
        self.sitio = self.dentro(sitio);
        self.desde = Some(self.ahora);
        self.por_llevar = true;
        self.por_oir = self.se_oye;
        self.panel = None;
        // Con el mismo texto escrito, al volver a abrir el buscador se busca en este.
        self.buscado.clear();
        if let Some(tomo) = &mut self.tomo {
            tomo.ruta = articulo.ruta;
            tomo.titulos = Arc::default();
        }
    }

    pub(super) fn ir_a_la_portada(&mut self, s: &mut State) {
        if let Some(portada) = self.tomo.as_ref().map(|t| t.ficha.portada.clone()) {
            self.panel = None;
            self.ir_a_articulo(s, &portada, None, None);
        }
    }

    /// Busca artículos que se llamen así.
    pub(super) fn buscar_titulos(&mut self, s: &mut State) {
        let Some(tomo) = &mut self.tomo else { return };
        let que = self.buscado.clone();
        if que.trim().is_empty() {
            tomo.titulos = Arc::default();
            return;
        }
        let Some(doc) = self.doc.clone() else { return };
        avisar(s, move || {
            let hay = doc.titulos(&que, A_LA_VISTA).esperar().unwrap_or_default();
            Box::new(Titulados { que, hay })
        });
    }

    pub(super) fn llegan_titulos(&mut self, hay: Titulados) {
        if let Some(tomo) = self.tomo.as_mut().filter(|_| hay.que == self.buscado) {
            tomo.titulos = Arc::new(hay.hay);
        }
    }

    pub(super) fn abrir_titulo(&mut self, s: &mut State, cual: usize) {
        let suyo = self.tomo.as_ref().and_then(|t| t.titulos.get(cual));
        if let Some(ruta) = suyo.map(|t| t.ruta.clone()) {
            self.ir_a_articulo(s, &ruta, None, None);
        }
    }

    /// Lo que hace Intro al buscar: abre el primer artículo que se llame así, o va a lo siguiente de este.
    pub(super) fn buscar_ya(&mut self, s: &mut State, _: &mut Tx) {
        if self.tomo.as_ref().is_some_and(|t| !t.titulos.is_empty()) {
            self.abrir_titulo(s, 0);
        } else {
            self.otro_hallazgo(s, 1);
        }
    }

    /// Una escena: con lo escrito en el buscador y lo que se encuentra.
    pub(in crate::visor::documento) fn buscando_titulos(
        &mut self,
        s: &mut State,
        que: &str,
        hay: Vec<Titulo>,
    ) {
        self.panel = Some(Panel::Buscar);
        s.visor.busca = rune::TextEdit::new(que);
        self.buscado = que.to_owned();
        self.hallazgos = Arc::new(super::buscar::en_libro(&self.libro, que));
        if let Some(tomo) = &mut self.tomo {
            tomo.titulos = Arc::new(hay);
        }
    }
}
