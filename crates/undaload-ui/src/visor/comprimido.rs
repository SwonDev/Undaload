//! Lo que trae un comprimido, sin descomprimirlo. Se busca, se ordena, se abre algo de dentro con su visor y se
//! saca solo lo elegido a donde se diga. Entero se descomprime desde su descarga.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::errores::Sujeto;
use crate::idioma::text;
use crate::vista::piezas::DIANA;
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, Checkbox, ControlSize, TextInput};
use undaload_engines::contenido::{self, Entrada};
use undaload_engines::de_rato::Aparte;
use undaload_engines::store::Marca;

use super::documento::barra::Busca;
use super::documento::piezas::boton;
use super::documento::{en_texto, llanas};
use super::{
    Con, Cosa, Especie, Noticia, Partes, Pase, Visor, avisar, como_se_abre, con, de_abierto,
};
use crate::formato;
use crate::icons;
use crate::state::{State, Tono};
use crate::vista::trama::{Agua, tramado};
use crate::vista::{CABECERA, Lienzo, espera_de_visor, fallo_de_visor, principal, sobre_el_agua};

/// Alto de una línea.
const LINEA: f32 = 40.0;
/// Alto del nombre de una carpeta, encima de lo suyo.
const TITULO: f32 = 38.0;

#[derive(Debug)]
struct Comprimido {
    archivo: PathBuf,
    /// Lo de dentro, o por qué no se puede leer; nada mientras se mira.
    dentro: Option<Result<Rc<Vec<Entrada>>, String>>,
    /// Lo que se está sacando para mirarlo.
    sacando: Option<usize>,
    /// Las que se ven, por orden.
    vistas: Vec<usize>,
    /// Lo más grande, primero.
    por_tamano: bool,
    busca: Busca,
    /// Lo que se quiere sacar.
    marcadas: BTreeSet<usize>,
    /// Se está sacando lo elegido; con esto se para.
    saliendo: Option<Arc<AtomicBool>>,
    /// La línea en la que está el teclado.
    elegida: usize,
    /// Se está probando la contraseña escrita, o por qué no ha servido.
    clave: Clave,
    /// Donde caen las copias de usar y tirar; se borra con el visor.
    trabajo: Trabajo,
}

/// Una carpeta que se crea al usarla y se va con quien la usa. No va en la temporal: el visor puede quedarse abierto días.
#[derive(Debug, Default)]
struct Trabajo(Option<Aparte>);

impl Trabajo {
    fn carpeta(&mut self) -> undaload_engines::Result<PathBuf> {
        if self.0.is_none() {
            self.0 = Some(Aparte::nueva()?);
        }
        let suya = self.0.as_ref().ok_or("sin carpeta")?;
        Ok(suya.ruta().to_owned())
    }
}

#[derive(Debug, Default)]
enum Clave {
    #[default]
    Sin,
    Probando,
    No(String),
}

struct Probada(Result<(), String>);
struct Listado(Result<Vec<Entrada>, String>);
struct Sacado(Result<PathBuf, String>);
struct Fuera(Result<PathBuf, String>);

impl Drop for Comprimido {
    fn drop(&mut self) {
        if let Some(para) = &self.saliendo {
            para.store(true, Ordering::Relaxed);
        }
    }
}

pub(super) fn nuevo(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    let archivo = pase.ruta().to_owned();
    listar(s, archivo.clone());
    Box::new(Comprimido::vacio(archivo))
}

fn listar(s: &mut State, archivo: PathBuf) {
    s.visor.clave = rune::TextEdit::new("").secure();
    avisar(s, move || {
        Box::new(Listado(
            contenido::mirar(&archivo)
                .map(ordenadas)
                .map_err(undaload_engines::fallos::en_frase),
        ))
    });
}

/// Con lo que trae puesto, sin mirar el disco.
pub(super) fn de_muestra(trae: Option<Result<Vec<(String, u64)>, String>>) -> Box<dyn Visor> {
    let entrada = |(nombre, tamano)| Entrada {
        nombre,
        tamano,
        carpeta: false,
    };
    let dentro = trae.map(|t| t.map(|hay| ordenadas(hay.into_iter().map(entrada).collect())));
    let mut c = Comprimido::vacio(PathBuf::new());
    if let Some(dentro) = dentro {
        c.poner(dentro);
    }
    c.marcadas = [1, 2].into_iter().filter(|i| *i < c.vistas.len()).collect();
    Box::new(c)
}

/// Solo los archivos: por carpetas, con los números en su orden, y al final los que van sueltos.
fn ordenadas(mut hay: Vec<Entrada>) -> Vec<Entrada> {
    hay.retain(|e| {
        let nombre = e.nombre.rsplit('/').next().unwrap_or_default();
        !e.carpeta && !nombre.starts_with('.') && !e.nombre.starts_with("__MACOSX/")
    });
    hay.sort_by_cached_key(|e| {
        let nombre = crate::reproduccion::natural(&formato::llano(&e.nombre));
        (!e.nombre.contains('/'), nombre)
    });
    hay
}

impl Comprimido {
    fn vacio(archivo: PathBuf) -> Self {
        Self {
            archivo,
            dentro: None,
            sacando: None,
            vistas: Vec::new(),
            por_tamano: false,
            busca: Busca::default(),
            marcadas: BTreeSet::new(),
            saliendo: None,
            elegida: 0,
            clave: Clave::default(),
            trabajo: Trabajo::default(),
        }
    }

    fn poner(&mut self, dentro: Result<Vec<Entrada>, String>) {
        self.dentro = Some(dentro.map(Rc::new));
        self.mirar_cuales();
    }

    /// Qué líneas se ven, por lo que se busca y en el orden que toca.
    fn mirar_cuales(&mut self) {
        let que = llanas(&self.busca.que);
        let mut hay = Vec::new();
        let mut vistas: Vec<usize> = (0..self.lista().len())
            .filter(|i| {
                hay.clear();
                en_texto(&self.lista()[*i].nombre, &que, &mut hay);
                que.is_empty() || !hay.is_empty()
            })
            .collect();
        if self.por_tamano {
            vistas.sort_by_key(|i| std::cmp::Reverse(self.lista()[*i].tamano));
        }
        self.vistas = vistas;
        self.elegida = self.elegida.min(self.vistas.len().saturating_sub(1));
    }

    fn marcar(&mut self, cual: usize) {
        if !self.marcadas.remove(&cual) {
            self.marcadas.insert(cual);
        }
    }

    /// Todas las que se ven, o ninguna si ya lo están.
    fn marcar_todas(&mut self) {
        if self.vistas.iter().all(|i| self.marcadas.contains(i)) {
            self.marcadas.clear();
        } else {
            self.marcadas.extend(&self.vistas);
        }
    }

    /// Pregunta dónde y saca lo elegido, sin pisar nada de lo que haya.
    fn sacar(&mut self, tx: &mut Tx) {
        if self.saliendo.is_some() || self.marcadas.is_empty() {
            return;
        }
        crate::runtime::elegir_carpeta(tx, |s, destino| {
            super::llegar::<Self>(s, |v, s, _| v.sacar_a(s, destino));
        });
    }

    fn sacar_a(&mut self, s: &mut State, destino: PathBuf) {
        let para = Arc::new(AtomicBool::new(false));
        self.saliendo = Some(Arc::clone(&para));
        let archivo = self.archivo.clone();
        let suyas: Vec<Entrada> = self
            .marcadas
            .iter()
            .filter_map(|i| self.lista().get(*i).cloned())
            .collect();
        avisar(s, move || {
            let fin = contenido::sacar_elegidos(&archivo, &suyas, &destino, || {
                !para.load(Ordering::Relaxed)
            });
            Box::new(Fuera(fin.map_err(undaload_engines::fallos::en_frase)))
        });
    }

    /// Prueba la contraseña escrita. Si es, se vuelve a mirar qué trae.
    fn probar(&mut self, s: &mut State) {
        if matches!(self.clave, Clave::Probando) {
            return;
        }
        let suya = match undaload_engines::claves::Clave::nueva(&s.visor.clave.text) {
            Ok(suya) => suya,
            Err(no) => {
                self.clave = Clave::No(no.to_owned());
                return;
            }
        };
        self.clave = Clave::Probando;
        let archivo = self.archivo.clone();
        avisar(s, move || {
            let fin = contenido::probar_clave(&archivo, &suya);
            Box::new(Probada(fin.map_err(undaload_engines::fallos::en_frase)))
        });
    }

    /// Lo que se enseña de uno con contraseña: dónde escribirla.
    fn pedir_clave(&self, s: &State, l: &Lienzo) -> El {
        let probando = matches!(self.clave, Clave::Probando);
        let campo = TextInput::new(&s.visor.clave)
            .plain()
            .label(t!("Contraseña del comprimido"))
            .placeholder(t!("Contraseña"))
            .width(None)
            .on_edit(|s: &mut State| &mut s.visor.clave)
            .on_submit(|s: &mut State, tx: &mut Tx| con::<Self>(s, tx, |v, s, _, _| v.probar(s)))
            .build(&l.k)
            .key("clave-visor");
        let dicho = match &self.clave {
            Clave::Sin => t!("Lleva contraseña: con ella se ve lo que trae"),
            Clave::Probando => t!("Probándola"),
            Clave::No(no) => no,
        };
        let dentro = col()
            .key("clave-del-visor")
            .w_full()
            .h_full()
            .px(24.0)
            .gap(14.0)
            .center()
            .child(tramado(
                s,
                l,
                &icons::grande::OTROS,
                l.k.text_size(64.0),
                l.tk.tinta[0],
                (0.5, Agua::Marea),
                "comprimido-con-clave",
            ))
            .child(
                text(dicho.to_owned())
                    .font(l.k.ty.body_medium)
                    .color(l.tk.tinta[0])
                    .align(rune::Align::Center)
                    .live_region(rune::LiveRegion::Polite)
                    .wrap()
                    .max_w(440.0),
            )
            .child(
                row()
                    .w_full()
                    .max_w(380.0)
                    .gap(8.0)
                    .items_center()
                    .child(crate::vista::hueco(l, campo).grow(1.0).min_w(0.0))
                    .child(
                        Button::new(t!("Abrir"))
                            .control_size(ControlSize::Large)
                            .skin(principal(&l.k, &l.tk))
                            .disabled(probando || s.visor.clave.text.is_empty())
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                con::<Self>(s, tx, |v, s, _, _| v.probar(s));
                            })
                            .build(&l.k)
                            .key("abrir-con-clave"),
                    ),
            );
        sobre_el_agua(s, l, dentro)
    }

    /// Lo elegido y qué hacer con ello.
    fn al_pie(&self, l: &Lienzo) -> Option<El> {
        let n = self.marcadas.len();
        if n == 0 {
            return None;
        }
        let ocupan: u64 = self
            .marcadas
            .iter()
            .filter_map(|i| self.lista().get(*i))
            .map(|e| e.tamano)
            .sum();
        let dicho = if self.saliendo.is_some() {
            t!("Sacándolos").to_owned()
        } else {
            format!(
                "{} · {}",
                if n == 1 {
                    t!("1 elegido").to_owned()
                } else {
                    tf!("{} elegidos", formato::cantidad(n as u64))
                },
                formato::tamano(ocupan)
            )
        };
        let fila = row().w_full().gap(10.0).items_center().child(
            text(dicho)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .live_region(rune::LiveRegion::Polite)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
        Some(if self.saliendo.is_some() {
            fila.child(
                Button::new(t!("Parar"))
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, _| {
                            if let Some(para) = &v.saliendo {
                                para.store(true, Ordering::Relaxed);
                            }
                        });
                    })
                    .build(&l.k)
                    .key("parar-de-sacar"),
            )
        } else {
            fila.child(
                Button::new(t!("Ninguno"))
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, _| v.marcadas.clear());
                    })
                    .build(&l.k)
                    .key("elegir-ninguno"),
            )
            .child(
                Button::new(t!("Sacar en…"))
                    .control_size(ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, tx| v.sacar(tx));
                    })
                    .build(&l.k)
                    .key("sacar-elegidos"),
            )
        })
    }

    /// La carpeta que empieza en esa línea, si van por carpetas: se dice una vez, y no en cada archivo.
    fn empieza(&self, i: usize) -> Option<&str> {
        if self.por_tamano {
            return None;
        }
        let de = |i: usize| {
            let e = self.lista().get(*self.vistas.get(i)?)?;
            Some(e.nombre.rsplit_once('/').map_or("", |(carpeta, _)| carpeta))
        };
        let (suya, antes) = (de(i)?, i.checked_sub(1).and_then(de));
        match suya {
            // Los sueltos no parecen de la última carpeta.
            "" => antes
                .is_some_and(|c| !c.is_empty())
                .then_some(t!("Fuera de las carpetas")),
            _ => (antes != Some(suya)).then_some(suya),
        }
    }

    fn alto(&self, i: usize) -> f32 {
        LINEA + self.empieza(i).map_or(0.0, |_| TITULO)
    }

    fn linea(&self, s: &State, l: &Lienzo, i: usize) -> El {
        let cual = self.vistas[i];
        let e = &self.lista()[cual];
        let titulo = self.empieza(i).map(|carpeta| {
            row().w_full().h(TITULO).pb(6.0).items_end().child(
                rune::text(formato::de_fuera(carpeta).into_owned())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[1])
                    .role("heading")
                    .truncate(),
            )
        });
        let (elegida, sacando) = (self.elegida == i, self.sacando == Some(cual));
        let (carpeta, nombre) = e
            .nombre
            .rsplit_once('/')
            .map_or(("", e.nombre.as_str()), |(c, n)| (c, n));
        let especie = Especie::de(Path::new(nombre));
        // Lo ha escrito cualquiera: con una marca que da la vuelta a las letras, un programa se lee como un PDF.
        let (nombre, carpeta) = (formato::de_fuera(nombre), formato::de_fuera(carpeta));
        let (nombre, carpeta) = (nombre.as_ref(), carpeta.as_ref());
        let mut textos = col().grow(1.0).min_w(0.0).child(
            rune::text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate(),
        );
        if self.por_tamano && !carpeta.is_empty() {
            textos = textos.child(
                rune::text(carpeta.to_owned())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .truncate(),
            );
        }
        let bloqueado = no_se_mira(s, e).is_some();
        let mide = if sacando {
            t!("Sacándolo").to_owned()
        } else {
            formato::tamano(e.tamano)
        };
        let dicho = [nombre, carpeta, &mide]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut fila = row()
            .key(format!("mirar-{cual}"))
            .grow(1.0)
            .min_w(0.0)
            .h(LINEA)
            .px(10.0)
            .gap(10.0)
            .items_center()
            .radius(l.tk.r_ctl)
            .role("button")
            // Lo mismo que se lee en la fila, en el mismo orden.
            .label(crate::idioma::dicho(if bloqueado {
                tf!("{dicho}, no se puede mirar desde aquí")
            } else {
                tf!("Mirar {dicho}")
            }))
            .focusable(true)
            .on_focus_change(move |s: &mut State, llega, tx: &mut Tx| {
                if llega {
                    con::<Comprimido>(s, tx, |v, _, _, _| v.elegida = i);
                }
            })
            .hover_fill(l.tk.fill[1])
            .press_scale(0.99)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                con::<Comprimido>(s, tx, |v, s, _, _| {
                    v.elegida = i;
                    v.mirar(s, cual);
                });
            })
            .child(icon(icono(especie), 16.0).color(l.tk.tinta[1]))
            .child(textos)
            .child(
                text(mide)
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1]),
            );
        if elegida {
            fila = fila.fill(l.tk.fill[2]);
        }
        let suya = row()
            .w_full()
            .h(LINEA)
            .gap(8.0)
            .items_center()
            .child(
                Checkbox::new(self.marcadas.contains(&cual))
                    .label(crate::idioma::dicho(tf!("Elegir {nombre}")))
                    .hide_label()
                    .on_toggle(move |s: &mut State| {
                        super::llegar::<Self>(s, |v, _, _| v.marcar(cual));
                    })
                    .build(&l.k)
                    .min_h(DIANA)
                    .key(format!("elegir-{cual}")),
            )
            .child(fila);
        col()
            .key(clave_de_linea(cual))
            .w_full()
            .children(titulo)
            .child(suya)
    }

    fn lista(&self) -> &[Entrada] {
        match &self.dentro {
            Some(Ok(hay)) => hay,
            _ => &[],
        }
    }

    /// Saca una copia de ese archivo y la enseña.
    fn mirar(&mut self, s: &mut State, cual: usize) {
        let Some(e) = self.lista().get(cual) else {
            return;
        };
        if let Some(no) = no_se_mira(s, e) {
            s.avisar(Tono::Mal(Sujeto::llamado(&e.nombre)), no);
            return;
        }
        // Lo que se está sacando avisa a este visor, que tiene que seguir delante.
        if self.saliendo.is_some() {
            s.avisar(
                Tono::Mal(Sujeto::del_visor(s)),
                t!("Espera a que acabe de sacar lo elegido, o páralo"),
            );
            return;
        }
        if self.sacando.is_some() {
            return;
        }
        let (archivo, nombre) = (self.archivo.clone(), e.nombre.clone());
        // Cada uno en su carpeta: dos pueden llamarse igual.
        let trabajo = match self.trabajo.carpeta() {
            Ok(suya) => suya.join(cual.to_string()),
            Err(e) => {
                let motivo = undaload_engines::fallos::en_frase(e);
                s.avisar(Tono::Mal(Sujeto::llamado(&nombre)), motivo);
                return;
            }
        };
        self.sacando = Some(cual);
        avisar(s, move || {
            let _ = std::fs::remove_dir_all(&trabajo);
            Box::new(Sacado(
                contenido::sacar(&archivo, &nombre, &trabajo)
                    .map_err(undaload_engines::fallos::en_frase),
            ))
        });
    }
}

/// Por qué no se mira algo de dentro sin descomprimirlo.
fn no_se_mira(s: &State, e: &Entrada) -> Option<&'static str> {
    let como = como_se_abre(s, Cosa::Suya(Path::new(&e.nombre)));
    match como.con {
        // Un programa no se saca de su paquete para mirarlo.
        _ if como.especie == Especie::Programa => {
            Some(t!("Esto no se puede mirar desde aquí: descomprímelo antes"))
        }
        Con::Finder => Some(t!("Esto no se puede mirar desde aquí: descomprímelo antes")),
        Con::Reproductor(_) | Con::Visor | Con::VistaRapida | Con::App => None,
    }
}

impl Visor for Comprimido {
    fn agua(&self, _: &State) -> bool {
        match &self.dentro {
            Some(Ok(hay)) => hay.is_empty(),
            Some(Err(_)) => true,
            None => false,
        }
    }

    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        let hay = match &self.dentro {
            None => {
                let que = t!("Mirando lo que trae");
                return Partes::de(espera_de_visor(s, l, &icons::grande::OTROS, que));
            }
            Some(Err(motivo)) if motivo.to_lowercase().contains("contraseña") => {
                return Partes {
                    fijos: true,
                    ..Partes::de(self.pedir_clave(s, l))
                };
            }
            Some(Err(motivo)) => {
                return Partes {
                    fijos: true,
                    ..Partes::de(fallo_de_visor(s, l, &icons::grande::OTROS, motivo))
                };
            }
            Some(Ok(hay)) if hay.is_empty() => {
                return Partes {
                    fijos: true,
                    ..Partes::de(fallo_de_visor(
                        s,
                        l,
                        &icons::grande::OTROS,
                        t!("Está vacío"),
                    ))
                };
            }
            Some(Ok(hay)) => Rc::clone(hay),
        };
        let total: u64 = hay.iter().map(|e| e.tamano).sum();
        let detalle = tf!(
            "{} · {} sin comprimir",
            match hay.len() {
                1 => t!("1 archivo").to_owned(),
                n => tf!("{} archivos", formato::cantidad(n as u64)),
            },
            formato::tamano(total)
        );
        let filas = l.clone();
        let lista = col()
            .key("dentro")
            .w_full()
            .max_w(820.0)
            .role("list")
            .label(t!("Lo que trae"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                self.vistas.len(),
                LINEA,
                |s: &State, i| {
                    let cual = de_abierto::<Self>(s).and_then(|v| v.vistas.get(i).copied());
                    clave_de_linea(cual.unwrap_or(0)).into()
                },
                move |s: &State, i| match de_abierto::<Self>(s) {
                    Some(v) if i < v.vistas.len() => v.linea(s, &filas, i),
                    _ => el(),
                },
            )
            .virtual_row_heights(|s: &State, i| de_abierto::<Self>(s).map_or(LINEA, |v| v.alto(i)));
        let escenario = col()
            .key("dentro-visor")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .px(if l.compacto { 12.0 } else { 24.0 })
            .pt(CABECERA + 12.0)
            .pb(24.0)
            .scroll(ScrollSpec::default())
            // La última que asoma se apaga, en vez de cortarse contra la cápsula.
            .scroll_edge_fade(28.0)
            .child(lista);
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Buscar por nombre"),
            match self.vistas.len() {
                _ if self.busca.que.trim().is_empty() => String::new(),
                0 => t!("No está").to_owned(),
                n => tf!(
                    "{} de {}",
                    formato::cantidad(n as u64),
                    formato::cantidad(hay.len() as u64)
                ),
            },
            None,
            |v| _ = v.busca.cerrar(),
        ));
        Partes {
            detalle: Some(detalle),
            acciones: vec![
                boton::<Self>(
                    l,
                    &icons::LUPA,
                    t!("Buscar (⌘F)"),
                    "buscar-dentro",
                    self.busca.abierta,
                    |v, _, _, tx| {
                        v.busca.abrir(tx);
                    },
                ),
                boton::<Self>(
                    l,
                    &icons::ORDENAR,
                    if self.por_tamano {
                        t!("Ordenar por carpetas")
                    } else {
                        t!("Ordenar por tamaño")
                    },
                    "ordenar-dentro",
                    self.por_tamano,
                    |v, _, _, _| {
                        v.por_tamano = !v.por_tamano;
                        v.mirar_cuales();
                    },
                ),
                boton::<Self>(
                    l,
                    &icons::HECHO,
                    t!("Elegir todo (⌘A)"),
                    "elegir-dentro",
                    false,
                    |v, _, _, _| {
                        v.marcar_todas();
                    },
                ),
            ],
            capsula: self.al_pie(&l.en_vidrio()),
            capas,
            fijos: true,
            // La cápsula no tapa ninguna línea.
            ..Partes::de(
                col()
                    .w_full()
                    .h_full()
                    .pb(if self.marcadas.is_empty() { 0.0 } else { 80.0 })
                    .child(escenario),
            )
        }
    }

    fn tecla(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let ultima = self.vistas.len().saturating_sub(1);
        match &ev.key {
            Key::Down => self.elegida = (self.elegida + 1).min(ultima),
            Key::Up => self.elegida = self.elegida.saturating_sub(1),
            Key::Home => self.elegida = 0,
            Key::End => self.elegida = ultima,
            Key::Enter | Key::Text(_)
                if ev.key == Key::Enter || ev.key == Key::Text(" ".into()) =>
            {
                if let Some(cual) = self.vistas.get(self.elegida).copied() {
                    self.mirar(s, cual);
                }
                return true;
            }
            Key::Text(t) if t.eq_ignore_ascii_case("e") => {
                if let Some(cual) = self.vistas.get(self.elegida).copied() {
                    self.marcar(cual);
                }
                return true;
            }
            _ => return false,
        }
        if let Some(cual) = self.vistas.get(self.elegida) {
            tx.scroll_into_view_in("dentro-visor", clave_de_linea(*cual));
            tx.focus(format!("mirar-{cual}"), true);
        }
        true
    }

    fn orden(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('f') {
            self.busca.abrir(tx);
        } else if ev.is_command('a') && !tx.text_focused() {
            self.marcar_todas();
        } else {
            return false;
        }
        true
    }

    fn escapar(&mut self) -> bool {
        self.busca.cerrar()
            || (self.saliendo.is_none() && !std::mem::take(&mut self.marcadas).is_empty())
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let toca = self.busca.toca(s, ahora, tx);
        if toca {
            self.mirar_cuales();
        }
        toca
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let noticia = match noticia.downcast::<Listado>() {
            Ok(listado) => {
                self.poner(listado.0);
                return;
            }
            Err(noticia) => noticia,
        };
        let noticia = match noticia.downcast::<Fuera>() {
            Ok(fin) => {
                self.saliendo = None;
                match fin.0 {
                    Ok(ruta) => {
                        self.marcadas.clear();
                        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
                        s.avisar_de(Tono::Bien, t!("Sacado"), &nombre);
                    }
                    Err(no) => s.avisar(
                        Tono::Mal(Sujeto::archivo(pase.ruta())),
                        formato::mayuscula(&no),
                    ),
                }
                return;
            }
            Err(noticia) => noticia,
        };
        let noticia = match noticia.downcast::<Probada>() {
            Ok(fin) => {
                self.clave = match fin.0 {
                    Ok(()) => {
                        self.dentro = None;
                        listar(s, self.archivo.clone());
                        Clave::Sin
                    }
                    Err(no) => Clave::No(formato::mayuscula(&no)),
                };
                return;
            }
            Err(noticia) => noticia,
        };
        let Ok(sacado) = noticia.downcast::<Sacado>() else {
            return;
        };
        let cual = self.sacando.take();
        match sacado.0 {
            // La copia es nueva cada vez: se recuerda por el comprimido y por su nombre dentro.
            Ok(ruta) => {
                let nombre = cual
                    .and_then(|i| self.lista().get(i))
                    .map_or("", |e| &e.nombre);
                s.visor.por_entrar = Some((ruta, format!("{}/{nombre}", pase.clave)));
            }
            Err(motivo) => s.avisar(Tono::Mal(Sujeto::archivo(pase.ruta())), motivo),
        }
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

fn clave_de_linea(i: usize) -> String {
    format!("dentro-{i}")
}

fn icono(especie: Especie) -> &'static rune::Icon {
    match especie {
        // De un programa se avisa: no se mira sin descomprimirlo.
        Especie::Programa => &icons::ALERTA,
        otra => otra.icono(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada fila repetía debajo su carpeta.
    #[test]
    fn la_carpeta_se_dice_una_vez() {
        let de = |nombre: &str| Entrada {
            nombre: nombre.to_owned(),
            tamano: 9,
            carpeta: false,
        };
        let nombres = [
            "z.txt",
            "Fotos/10.jpg",
            "Fotos/2.jpg",
            "Audio/a.mp3",
            "b.txt",
        ];
        let mut c = Comprimido::vacio(PathBuf::new());
        c.poner(Ok(ordenadas(nombres.map(de).to_vec())));
        let titulos = |c: &Comprimido| -> Vec<Option<String>> {
            (0..c.vistas.len())
                .map(|i| c.empieza(i).map(str::to_owned))
                .collect()
        };
        let en_orden: Vec<&str> = c.lista().iter().map(|e| e.nombre.as_str()).collect();
        assert_eq!(
            en_orden,
            [
                "Audio/a.mp3",
                "Fotos/2.jpg",
                "Fotos/10.jpg",
                "b.txt",
                "z.txt"
            ]
        );
        let sueltos = Some(t!("Fuera de las carpetas").to_owned());
        let (audio, fotos) = (Some("Audio".to_owned()), Some("Fotos".to_owned()));
        assert_eq!(titulos(&c), [audio, fotos, None, sueltos, None]);
        assert!(c.alto(1) > c.alto(2));
        // Por tamaño van revueltos: ahí lo dice cada una.
        c.por_tamano = true;
        c.mirar_cuales();
        assert_eq!(titulos(&c), vec![None; 5]);
    }
}
