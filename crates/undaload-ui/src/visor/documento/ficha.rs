//! De lo que no se lee, lo que se sabe: qué es, qué trae y con qué se abre. De un tipo de letra, además, una
//! muestra, que dibuja el taller: la app no carga nunca una letra ajena.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::tok::TextStyle;
use rune::{Align, El, GrowthSpec, KeyEvent, SurfaceFit, Tx, col, el, row};
use rune_kit::{Button, ControlSize, TextInput};
use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, class, msg_send};
use undaload_engines::formatos::{self, Paso};
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{Dato, Ficha as Leida};
use undaload_engines::taller::{Documento, Fallo, Muestra, Renglon};

use super::barra::Busca;
use super::libro::{en_texto, llanas};
use super::piezas::boton;
use crate::descarga::Que;
use crate::formato;
use crate::icons;
use crate::que_es::Asunto;
use crate::state::{State, Tono};
use crate::visor::lamina::Cuadro;
use crate::visor::{Especie, Noticia, Partes, Pase, Visor, avisar, con, de_abierto};
use crate::vista::{
    Lienzo, bloque, con_agua_al_pie, hoja_sobre_el_agua, par_que_se_copia, principal, que_es,
};

const CLAVE: &str = "ficha";
const ANCHO: f32 = 760.0;
const ESTRECHA: f32 = 560.0;
const LINEA: f32 = 32.0;
const ALTO_MUESTRA: f32 = 420.0;
const ESCALA: f32 = 2.0;
const PAUSA: f64 = 0.25;
const PANGRAMA: &str = "El pingüino Wenceslao hizo kilómetros bajo exhaustiva lluvia y frío; añoraba a su querido cachorro.";
/// Los cuerpos en que se enseña.
const CUERPOS: [f32; 3] = [18.0, 28.0, 48.0];

pub(super) struct Ficha {
    ruta: PathBuf,
    datos: Leida,
    /// Por qué no se enseña, si no se ha podido leer.
    no: Option<String>,
    /// Le falta el final. Si viene de una descarga, cuál.
    cortada: Option<Option<String>>,
    /// macOS puede que sí sepa enseñarlo.
    rapida: bool,
    /// La app que lo abre.
    app: Option<String>,
    /// Lo que se sabe de lo que no se enseña, y el siguiente paso.
    asunto: Option<Asunto>,
    doc: Option<Documento>,
    muestra: Option<Result<Cuadro, String>>,
    previa: Option<Cuadro>,
    /// Lo que se ha pedido ver: con qué texto, en qué ancho y si es de noche.
    pedida: Option<(String, u32, bool)>,
    escrito: (String, f64),
    ancho: f32,
    /// Lo dice lo último que se pintó.
    de_noche: Cell<bool>,
    busca: Busca,
    vistas: Arc<Vec<u32>>,
}

impl std::fmt::Debug for Ficha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ficha({})", self.datos.tipo)
    }
}

/// Lo que se ha podido saber de lo que no se lee.
#[derive(Debug, Default)]
pub(crate) struct Sabido {
    pub ficha: Option<Leida>,
    /// La vista previa que dejó dentro el programa que lo hizo.
    pub previa: Option<Cuadro>,
}

struct Dibujada((String, u32, bool), Result<Cuadro, String>);
/// Lo que dice macOS de un archivo: qué es, si lo conoce, y cuánto ocupa.
struct Conocido {
    que: Option<String>,
    datos: Vec<Dato>,
}

/// Cómo llama macOS a un tipo de archivo, si es de los que conoce.
fn segun_macos(ruta: &Path) -> Option<String> {
    let pedir = |clave: &str| {
        let archivo = NSString::from_str(ruta.to_str()?);
        let clave = NSString::from_str(clave);
        let mut valor: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: son mensajes de NSURL. Esas dos claves dan un `NSString` o nada, y se retiene en el acto.
        unsafe {
            let url: *mut AnyObject =
                msg_send![class!(NSURL), fileURLWithPath: archivo.as_objc_ptr()];
            let hay: bool = msg_send![
                url,
                getResourceValue: &raw mut valor,
                forKey: clave.as_objc_ptr(),
                error: std::ptr::null_mut::<*mut AnyObject>()
            ];
            if !hay {
                return None;
            }
            NSString::retain_ptr(valor.cast_const().cast()).map(|t| t.to_string())
        }
    };
    let que = pedir("NSURLLocalizedTypeDescriptionKey").filter(|q| !q.is_empty());
    let tipo = pedir("NSURLTypeIdentifierKey").unwrap_or_default();
    let suyo = !tipo.is_empty()
        && !tipo.starts_with("dyn.")
        && !matches!(
            tipo.as_str(),
            "public.data" | "public.item" | "public.content"
        );
    // De lo que no conoce solo dice «documento».
    que.filter(|_| suyo)
}

fn conocer(ruta: &Path) -> Conocido {
    let que = segun_macos(ruta);
    let dato = |nombre: &str, valor: String| Dato {
        nombre: nombre.to_owned(),
        valor,
    };
    let mut datos = Vec::new();
    if let Some(e) = ruta.extension() {
        datos.push(dato(t!("Extensión"), format!(".{}", e.to_string_lossy())));
    }
    if let Ok(m) = ruta.symlink_metadata() {
        datos.push(dato(t!("Tamaño"), formato::tamano(m.len())));
    }
    Conocido { que, datos }
}

impl Ficha {
    /// La de algo que se conoce por su cabecera.
    pub fn nueva(s: &mut State, pase: &Pase, datos: Leida, doc: Option<Documento>) -> Self {
        s.visor.escribe = rune::TextEdit::default();
        Self {
            ruta: pase.ruta().to_owned(),
            vistas: Arc::new((0..datos.lista.len() as u32).collect()),
            datos,
            no: None,
            cortada: None,
            rapida: false,
            app: crate::entregar::nombre_de_app(pase.ruta()),
            asunto: None,
            doc,
            muestra: None,
            previa: None,
            pedida: None,
            escrito: Default::default(),
            ancho: 0.0,
            de_noche: Cell::new(false),
            busca: Busca::default(),
        }
    }

    /// La de lo que no se ha podido leer. Si no es que esté mal, sino que no se conoce, lo enseña macOS.
    pub fn de_lo_que_no(s: &mut State, pase: &Pase, fallo: &Fallo, sabido: Option<Sabido>) -> Self {
        let ruta = pase.ruta().to_owned();
        // No es que esté mal: aquí no se sabe o no se puede leer, y macOS quizá sí.
        let raro = matches!(
            fallo,
            Fallo::Desconocido | Fallo::SinSoporte | Fallo::SinTaller(_)
        );
        avisar(s, move || Box::new(conocer(&ruta)));
        let sabido = sabido.unwrap_or_default();
        let datos = sabido.ficha.unwrap_or_else(|| Leida {
            tipo: t!("Archivo").to_owned(),
            ..Leida::default()
        });
        let programa = pase.especie == Especie::Programa;
        let mut ficha = Self::nueva(s, pase, datos, None);
        ficha.previa = sabido.previa;
        // De lo que ejecuta código no se ofrece nada que lo ponga en marcha.
        ficha.rapida = raro && !programa;
        if programa {
            ficha.app = None;
        }
        let mut asunto = Asunto::de(pase.ruta(), None);
        asunto.descarga.clone_from(&pase.descarga);
        asunto.app.clone_from(&ficha.app);
        // De lo que sí se lee aquí y esta vez no, lo que hay que decir es por qué.
        ficha.asunto = Some(asunto).filter(|a| raro && !a.se_ve_aqui());
        // Qué es y qué lo abre ya lo cuenta su bloque.
        if ficha.asunto.is_some() {
            return ficha;
        }
        // De los que sí se leen aquí, su nombre es el de la tabla.
        if let Some(f) = formatos::de(pase.ruta()) {
            ficha.datos.tipo = f.que.to_owned();
        }
        ficha.no = Some(match fallo {
            Fallo::ConDrm => t!(
                "Tiene protección de copia (DRM): solo se abre con la app y la cuenta con las que se compró."
            )
            .to_owned(),
            Fallo::Desconocido => {
                t!("Por dentro no es lo que dice su nombre, o está dañado.").to_owned()
            }
            otro => format!("{}.", formato::mayuscula(&otro.to_string())),
        });
        ficha
    }

    /// La de un EPUB, un cómic, un DOCX o un 3MF al que le falta el final. No se abre como un comprimido sin que se pida:
    /// parecería que está bien.
    pub fn incompleta(s: &mut State, pase: &Pase) -> Self {
        let ruta = pase.ruta().to_owned();
        avisar(s, move || Box::new(conocer(&ruta)));
        let tipo = formatos::de(pase.ruta()).map_or(t!("Archivo").to_owned(), |f| f.que.to_owned());
        let datos = Leida {
            tipo,
            ..Leida::default()
        };
        let mut ficha = Self::nueva(s, pase, datos, None);
        ficha.app = None;
        ficha.no = Some(t!("Está incompleto: le falta el final.").to_owned());
        ficha.cortada = Some(pase.descarga.clone());
        ficha
    }

    /// Lo que se puede hacer con uno al que le falta el final.
    fn salidas_de_cortada(&self, l: &Lienzo, descarga: Option<&str>) -> El {
        let otra_vez = descarga.map(|id| {
            let id = id.to_owned();
            Button::new(t!("Volver a descargarlo"))
                .control_size(ControlSize::Large)
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State| {
                    // Va a cambiar de nombre: no se puede quedar abierto.
                    crate::visor::cerrar(s);
                    crate::torrents::bajar_la_entera(s, &id);
                })
                .build(&l.k)
                .key("ficha-otra-vez")
        });
        let (ruta, suya) = (self.ruta.clone(), descarga.map(str::to_owned));
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .children(otra_vez)
            .child(
                Button::new(t!("Ver lo que sí trae"))
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut State| {
                        crate::visor::abrir_como(s, suya.as_deref(), &ruta, Especie::Comprimido);
                    })
                    .build(&l.k)
                    .key("ficha-por-dentro"),
            )
            .child(
                Button::new(t!("Mostrar en el Finder"))
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, s, _, tx| v.fuera(s, Que::Finder, tx));
                    })
                    .build(&l.k)
                    .key("ficha-finder"),
            )
    }

    /// Con lo que diría macOS, para las escenas.
    pub fn conocida(mut self, que: &str, app: &str, datos: Vec<Dato>) -> Self {
        self.datos.tipo = que.to_owned();
        self.datos.datos = datos;
        self.app = Some(app.to_owned());
        if let Some(a) = &mut self.asunto {
            (a.app, a.segun_macos) = (Some(app.to_owned()), Some(que.to_owned()));
        }
        self
    }

    fn fuera(&self, s: &mut State, que: Que, tx: &mut Tx) {
        if que == Que::Abrir {
            if let Err(no) = crate::entregar::abrir_limpio(s, &self.ruta, tx) {
                s.avisar(Tono::Mal(Sujeto::archivo(&self.ruta)), no);
            }
        } else {
            crate::entregar::entregar_archivo(s, &self.ruta, que, tx);
        }
    }

    fn pedir_muestra(&mut self, s: &mut State, ahora: f64, tx: &mut Tx) {
        let Some(doc) = self
            .doc
            .as_ref()
            .filter(|_| self.datos.letra && self.ancho > 0.0)
        else {
            return;
        };
        let dicho = s.visor.escribe.text.trim();
        if self.escrito.0 != dicho {
            self.escrito = (dicho.to_owned(), ahora);
        }
        let quiere = (
            self.escrito.0.clone(),
            (self.ancho * ESCALA) as u32,
            self.de_noche.get(),
        );
        if self.pedida.as_ref() == Some(&quiere) {
            return;
        }
        let falta = PAUSA - (ahora - self.escrito.1);
        if self.pedida.is_some() && falta > 0.0 {
            tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.01));
            return;
        }
        let renglon = |texto: &str, cuerpo: f32| Renglon {
            texto: texto.to_owned(),
            cuerpo: cuerpo * ESCALA,
        };
        let mut lineas = Vec::new();
        if quiere.0.is_empty() {
            lineas.push(renglon(t!("Aa Bb Ññ Çç 0123"), 64.0));
            lineas.push(renglon(
                t!("ABCDEFGHIJKLMNÑOPQRSTUVWXYZ abcdefghijklmnñopqrstuvwxyz"),
                24.0,
            ));
            lineas.push(renglon(t!("áéíóúü ¿? ¡! «» — € % & @ 1234567890"), 24.0));
            lineas.extend(CUERPOS[..2].iter().map(|c| renglon(PANGRAMA, *c)));
        } else {
            lineas.extend(CUERPOS.iter().map(|c| renglon(&quiere.0, *c)));
        }
        let t = if quiere.2 { 0.93 } else { 0.09 };
        let espera = doc.muestra(Muestra {
            cual: 0,
            lineas,
            tinta: [t; 3],
            ancho: quiere.1,
            alto: (ALTO_MUESTRA * ESCALA) as u32,
        });
        self.pedida = Some(quiere.clone());
        avisar(s, move || {
            let hecha = espera
                .esperar()
                .map_err(|e| e.to_string())
                .and_then(|l| Cuadro::de(&l));
            Box::new(Dibujada(quiere, hecha))
        });
    }

    fn la_muestra(&self, s: &State, l: &Lienzo) -> El {
        let mut hoja = el()
            .key("muestra-de-letra")
            .w_full()
            .h(ALTO_MUESTRA)
            .role("img")
            .label(t!("Muestra de la letra"))
            .on_layout_tx(|s: &mut State, [_, _, ancho, _]: [f32; 4], tx: &mut Tx| {
                crate::visor::sin_despertar::<Self>(s, tx, |v, _, _, tx| {
                    if v.ancho != ancho {
                        v.ancho = ancho;
                        tx.request_poll();
                    }
                });
            });
        match &self.muestra {
            Some(Ok(c)) => hoja = hoja.native_surface(c.superficie(), SurfaceFit::Fit),
            Some(Err(no)) => {
                hoja = hoja.child(super::piezas::nada(l, &formato::mayuscula(no)));
            }
            None => {}
        }
        col()
            .w_full()
            .gap(14.0)
            .child(
                TextInput::new(&s.visor.escribe)
                    .label(t!("Texto de muestra"))
                    .placeholder(t!("Escribe algo para verlo con esta letra"))
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.visor.escribe)
                    .build(&l.k)
                    .key("texto-de-muestra"),
            )
            .child(hoja)
    }

    /// La vista previa que lleva dentro, dicho que no es el documento.
    fn la_previa(&self, l: &Lienzo) -> Option<El> {
        let c = self.previa.as_ref()?;
        let [w, h] = c.mide.map(|n| n as f32 / ESCALA);
        let ancho = w.min(ESTRECHA).min(l.ancho - 32.0);
        let alto = (h * ancho / w.max(1.0)).min(ALTO_MUESTRA);
        Some(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    el().key("previa-de-dentro")
                        .w((w * alto / h.max(1.0)).min(ancho))
                        .h(alto)
                        .radius(l.tk.r_chip)
                        .role("img")
                        .label(t!("Vista previa que lleva dentro"))
                        .native_surface(c.superficie(), SurfaceFit::Fit),
                )
                .child(
                    text(t!(
                        "La vista previa que dejó dentro el programa que lo hizo."
                    ))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap(),
                ),
        )
    }

    fn cabeza(&self, s: &State, l: &Lienzo) -> El {
        // El nombre del archivo ya está arriba, junto a la flecha: aquí manda cómo se titula o, si no lo dice, qué es.
        let (titulo, tipo) = match &self.datos.titulo {
            Some(titulo) => (titulo.clone(), Some(self.datos.tipo.clone())),
            None => (self.datos.tipo.clone(), None),
        };
        let mut arriba = col()
            .w_full()
            .gap(6.0)
            .children(tipo.map(|tipo| text(tipo).font(l.k.ty.ui_medium).color(l.tk.accent)))
            .child(
                text(titulo)
                    .role("heading")
                    .font(TextStyle::new(24.0, 700.0).lh(30.0))
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .selectable(true),
            );
        if let Some(no) = &self.no {
            arriba = arriba.child(
                text(no.clone())
                    .font(l.k.ty.body)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .max_w(560.0),
            );
        }
        // De lo que no se enseña se dice lo mismo, y con la misma cara, que en su cuadro.
        if let Some(a) = &self.asunto {
            arriba = col()
                .w_full()
                .gap(20.0)
                .child(que_es::cabeza(s, l, a, que_es::Sitio::Visor))
                .child(que_es::bloque(l, a));
        }
        let mut cuerpo = col().w_full().gap(24.0).child(arriba);
        if self.no.is_some() || self.asunto.is_some() {
            cuerpo = cuerpo.child(match &self.cortada {
                Some(descarga) => self.salidas_de_cortada(l, descarga.as_deref()),
                None => self.salidas(l),
            });
        }
        if self.datos.letra {
            cuerpo = cuerpo.child(self.la_muestra(s, l));
        }
        cuerpo = cuerpo.children(self.la_previa(l));
        if !self.datos.datos.is_empty() {
            let filas = self.datos.datos.iter().map(|d| {
                par_que_se_copia(l, &d.nombre, &d.valor)
                    .role("listitem")
                    .label(crate::idioma::dicho(format!("{}: {}", d.nombre, d.valor)))
            });
            cuerpo = cuerpo.child(bloque(l, t!("Datos"), filas));
        }
        if !self.datos.lista.is_empty() {
            let (n, todas) = (self.vistas.len(), self.datos.lista.len());
            cuerpo = cuerpo.child(
                text(if n == todas {
                    format!(
                        "{} · {}",
                        self.datos.de_la_lista,
                        formato::cantidad(n as u64)
                    )
                } else {
                    tf!(
                        "{} · {} de {}",
                        self.datos.de_la_lista,
                        formato::cantidad(n as u64),
                        formato::cantidad(todas as u64)
                    )
                })
                .role("heading")
                .font(l.k.ty.body_medium)
                .color(l.tk.tinta[0])
                .pb(6.0),
            );
        }
        cuerpo
    }

    /// Lo que se puede hacer con lo que no se enseña aquí.
    fn salidas(&self, l: &Lienzo) -> El {
        let suyo = |nombre: String, clave: &'static str, que: Que, es_el_que_toca: bool| {
            let mut b = Button::new(crate::idioma::dicho(nombre)).control_size(ControlSize::Large);
            if es_el_que_toca {
                b = b.skin(principal(&l.k, &l.tk));
            }
            b.on_press(move |s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _, tx| v.fuera(s, que, tx));
            })
            .build(&l.k)
            .key(clave)
        };
        let mut fila = row().w_full().gap(8.0).flex_wrap();
        // Sin nada en este Mac que lo abra, lo primero es conseguirlo.
        let falta = self
            .asunto
            .as_ref()
            .filter(|a| matches!(a.paso(), Paso::Instalar(_) | Paso::IrAPor(_)));
        if let Some(verbo) = falta.and_then(crate::que_es::verbo) {
            fila = fila.child(
                Button::new(crate::idioma::dicho(verbo))
                    .control_size(ControlSize::Large)
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        let suyo = de_abierto::<Self>(s).and_then(|v| v.asunto.clone());
                        if let Some(a) = suyo {
                            crate::visor::cerrar(s);
                            crate::que_es::seguir_con(s, &a, tx);
                        }
                    })
                    .build(&l.k)
                    .key("ficha-seguir"),
            );
        }
        if self.rapida {
            fila = fila.child(suyo(
                t!("Vista rápida").to_owned(),
                "ficha-mirar",
                Que::Mirar,
                falta.is_none(),
            ));
        }
        if let Some(app) = &self.app {
            let nombre = tf!("Abrir con {app}");
            fila = fila.child(suyo(nombre, "ficha-abrir", Que::Abrir, !self.rapida));
        }
        fila.child(suyo(
            t!("Mostrar en el Finder").to_owned(),
            "ficha-finder",
            Que::Finder,
            false,
        ))
    }

    fn linea(&self, l: &Lienzo, i: usize) -> El {
        let d = &self.datos.lista[self.vistas[i] as usize];
        row()
            .key(format!("cosa-{i}"))
            .w_full()
            .h(LINEA)
            .gap(16.0)
            .items_center()
            .role("listitem")
            .label(crate::idioma::dicho(format!("{}: {}", d.nombre, d.valor)))
            .child(
                text(d.nombre.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(d.valor.clone())
                    .font(l.k.ty.text_small)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[1])
                    .align(Align::End),
            )
    }
}

impl Visor for Ficha {
    fn agua(&self, s: &State) -> bool {
        con_agua_al_pie(s)
    }

    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        self.de_noche.set(l.tk.dark);
        // De lo que no se enseña hay poco que decir: a lo ancho, cada valor quedaría lejos de su nombre.
        let ancho = if self.asunto.is_some() {
            ESTRECHA
        } else {
            ANCHO
        };
        let mut hoja = col().w_full().max_w(ancho).child(self.cabeza(s, l));
        if !self.datos.lista.is_empty() {
            let lienzo = l.clone();
            hoja = hoja.child(
                col()
                    .w_full()
                    .role("list")
                    .label(crate::idioma::dicho(self.datos.de_la_lista.clone()))
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        self.vistas.len(),
                        LINEA,
                        |_: &State, i| format!("cosa-{i}").into(),
                        move |s: &State, i| match de_abierto::<Self>(s) {
                            Some(v) if i < v.vistas.len() => v.linea(&lienzo, i),
                            _ => el(),
                        },
                    )
                    .virtual_row_heights(|_: &State, _| LINEA),
            );
        }
        let sala = hoja_sobre_el_agua(s, l, CLAVE, hoja);
        let mut acciones = Vec::new();
        if self.datos.lista.len() > 12 {
            acciones.push(boton::<Self>(
                l,
                &icons::LUPA,
                t!("Buscar en la lista (⌘F)"),
                "buscar-ficha",
                self.busca.abierta,
                |v, _, _, tx| v.busca.abrir(tx),
            ));
        }
        if self.no.is_none() && self.asunto.is_none() {
            acciones.push(boton::<Self>(
                l,
                &icons::CARPETA,
                t!("Mostrar en el Finder"),
                "ficha-finder",
                false,
                |v, s, _, tx| v.fuera(s, Que::Finder, tx),
            ));
        }
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Buscar en la lista"),
            String::new(),
            None,
            |v| _ = v.busca.cerrar(),
        ));
        Partes {
            acciones,
            capas,
            fijos: true,
            ..Partes::de(sala)
        }
    }

    fn tecla(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.rapida && matches!(&ev.key, rune::Key::Text(t) if t == " ") {
            self.fuera(s, Que::Mirar, tx);
            return true;
        }
        super::rodar_con_teclas(CLAVE, ev, tx)
    }

    fn orden(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let suya = ev.is_command('f') && !self.datos.lista.is_empty();
        if suya {
            self.busca.abrir(tx);
        }
        suya
    }

    fn escapar(&mut self) -> bool {
        self.busca.cerrar()
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        self.pedir_muestra(s, ahora, tx);
        let toca = self.busca.toca(s, ahora, tx);
        if toca {
            let que = llanas(&self.busca.que);
            let mut hay = Vec::new();
            self.vistas = Arc::new(
                (0..self.datos.lista.len() as u32)
                    .filter(|i| {
                        hay.clear();
                        en_texto(&self.datos.lista[*i as usize].nombre, &que, &mut hay);
                        que.is_empty() || !hay.is_empty()
                    })
                    .collect(),
            );
        }
        toca
    }

    fn recibir(&mut self, _: &mut State, _: &mut Pase, noticia: Noticia) {
        let noticia = match noticia.downcast::<Dibujada>() {
            Ok(d) => {
                if self.pedida.as_ref() == Some(&d.0) {
                    self.muestra = Some(d.1);
                }
                return;
            }
            Err(n) => n,
        };
        if let Ok(c) = noticia.downcast::<Conocido>() {
            if let Some(que) = c.que {
                // Lo que se ha visto dentro dice más que el nombre que le da macOS.
                if self.datos.tipo == t!("Archivo") || self.datos.tipo == t!("Paquete") {
                    self.datos.tipo = formato::mayuscula(&que);
                }
                if let Some(a) = &mut self.asunto {
                    a.segun_macos = Some(formato::mayuscula(&que));
                }
            }
            // Lo de la tabla dice más que lo que dice macOS.
            if let Some(f) = self.asunto.as_ref().and_then(Asunto::formato) {
                self.datos.tipo = f.que.to_owned();
            }
            let dentro = std::mem::take(&mut self.datos.datos);
            self.datos.datos = fusionar_datos(c.datos, dentro);
        }
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

/// Junta los datos de macOS y los propios sin repetir claves (p. ej. `Extensión`).
fn fusionar_datos(mut base: Vec<Dato>, extra: Vec<Dato>) -> Vec<Dato> {
    for dato in extra {
        if !base.iter().any(|ya| ya.nombre == dato.nombre) {
            base.push(dato);
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fusionar_datos_no_duplica_claves() {
        let base = vec![
            Dato {
                nombre: "Extensión".into(),
                valor: ".bathy".into(),
            },
            Dato {
                nombre: "Tamaño".into(),
                valor: "18,4 MB".into(),
            },
        ];
        let extra = vec![
            Dato {
                nombre: "Extensión".into(),
                valor: ".bathy".into(),
            },
            Dato {
                nombre: "Capas".into(),
                valor: "3".into(),
            },
        ];
        let juntos = fusionar_datos(base, extra);
        assert_eq!(juntos.len(), 3);
        assert_eq!(juntos.iter().filter(|d| d.nombre == "Extensión").count(), 1);
    }
}
