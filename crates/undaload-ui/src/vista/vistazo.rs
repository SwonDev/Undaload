//! Un resultado de un vistazo: su portada y las tres cifras con las que se decide.

use std::collections::HashSet;

use crate::idioma::text;
use rune::{
    Color, Drag, El, Image, Key, KeyEvent, Phase, Pixels, SurfaceFit, TextStyle, Tx, col, el, row,
};
use rune_kit::{Button, IconButton, IconButtonVariant};
use undaload_estampas::{Clase, Obra};
use undaload_sources::category::Recurso;
use undaload_sources::hit::SearchHit;
use undaload_sources::por_dentro::PorDentro;
use undaload_sources::{Category, SourceKind};

use super::{Lienzo, portadas};
use crate::escrito::{Leido, Textos};
use crate::estampas::Foto;
use crate::icons;
use crate::resolver::Llega;
use crate::state::{Fila, Resultado, State};
use crate::{caratulas, estampas, formato, obra};

/// Lo que se enseña de una obra sin bajarla. Se pide al abrir su ficha y se olvida al cerrarla.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contenido {
    /// Cómo empieza, o lo que cuenta de ella su autor.
    pub texto: Option<String>,
    /// Los archivos que trae.
    pub archivos: Vec<String>,
    pub imagenes: Vec<String>,
    /// Un audio y un vídeo que solo se traen al pedirlos.
    pub audio: Option<String>,
    pub video: Option<String>,
    /// Todo lo que da su fuente, ordenado.
    pub dentro: PorDentro,
    /// Lo que hay escrito, ya leído.
    pub leidos: Textos,
    /// Está en un idioma que no es el de la app.
    pub ajena: bool,
    /// Lo demás de su autor, y cuántas obras tiene en total.
    pub del_autor: (Vec<SearchHit>, usize),
    /// Ya ha contestado su fuente, haya dado algo o no.
    pub llegado: bool,
    /// Qué versión se mira.
    pub version: usize,
    /// Lo que se ha desplegado.
    pub abiertos: HashSet<String>,
}

impl Contenido {
    /// Con lo que da su fuente. Lee lo escrito: nunca en el hilo de la ventana.
    pub(crate) fn de(dentro: PorDentro, del_autor: (Vec<SearchHit>, usize)) -> Self {
        let de_las_versiones = dentro
            .versiones
            .iter()
            .map(|v| (super::por_dentro::novedades_de(v), Leido::de(&v.novedades)));
        let leidos: Textos = dentro
            .textos
            .iter()
            .map(|(que, escrito)| (que.clave().to_owned(), Leido::de(escrito)))
            .chain(de_las_versiones)
            .chain([(
                super::por_dentro::COMIENZO.to_owned(),
                Leido::llano(&dentro.comienzo),
            )])
            .filter(|(_, l)| !l.vacio())
            .collect();
        Self {
            ajena: crate::escrito::en_otro_idioma(leidos.values()),
            // La primera que no es de prueba.
            version: dentro
                .versiones
                .iter()
                .position(|v| !v.de_prueba)
                .unwrap_or(0),
            imagenes: dentro.imagenes.clone(),
            leidos,
            dentro,
            del_autor,
            llegado: true,
            ..Self::default()
        }
    }

    /// Lo que se puede traducir de lo que se ve.
    pub(crate) fn textos(&self) -> Textos {
        let version = self.dentro.versiones.get(self.version);
        let suya = version.map(super::por_dentro::novedades_de);
        self.leidos
            .iter()
            .filter(|(cual, _)| !cual.starts_with("novedades-") || Some(*cual) == suya.as_ref())
            .map(|(cual, l)| (cual.clone(), l.clone()))
            .collect()
    }

    /// Lo mismo, con lo que la persona ya había desplegado o elegido.
    pub(crate) fn como_estaba(mut self, antes: Option<&Self>) -> Self {
        if let Some(antes) = antes.filter(|a| a.llegado) {
            self.abiertos.clone_from(&antes.abiertos);
            self.version = antes.version;
        }
        self
    }
}

/// La de una fila, y donde el sitio es del texto.
const MINIATURA: [f32; 2] = [56.0, 40.0];
const PEQUENA: [f32; 2] = [44.0, 36.0];
/// Lo que mide de alto la de la ficha: una franja, que lo que importa va debajo.
const FRANJA: f32 = 104.0;

/// Por lo que se conoce a su portada: la de la fila y la de la ficha son la misma.
pub(crate) fn semilla(r: &Resultado) -> u64 {
    portadas::semilla(&r.hit.title)
}

/// La dirección de su imagen, si su fuente da alguna.
pub(super) fn suya(r: &Resultado) -> Option<&str> {
    match &r.juego {
        Some(j) => j.caratula.as_deref(),
        None => r.hit.procedencia.miniatura.as_deref(),
    }
}

/// Su imagen pasada a puntos, si la trae; si no, lo que dice su título.
pub(super) fn portada(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    [ancho, alto]: [f32; 2],
    radio: f32,
) -> El {
    portada_con(s, l, r, [ancho, alto], radio, true)
}

/// Igual que [`portada`], pero sin repetir el título dentro de la portada cuando ya va debajo.
pub(super) fn portada_sin_nombre(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    [ancho, alto]: [f32; 2],
    radio: f32,
) -> El {
    portada_con(s, l, r, [ancho, alto], radio, false)
}

fn portada_con(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    [ancho, alto]: [f32; 2],
    radio: f32,
    con_nombre: bool,
) -> El {
    let _ = con_nombre;
    let categoria = match r.hit.category {
        _ if r.juego.is_some() => Category::Games,
        // Lo que se publica en una plataforma de vídeo, aunque nadie diga más.
        Category::Otros if r.hit.video.is_some() => Category::Movies,
        otra => otra,
    };
    let tapada = crate::por_su_ficha::tapada(s, r);
    let categoria = if tapada { Category::Adult } else { categoria };
    let titulo = &r.hit.title;
    let leido = obra::leer(titulo, None);
    let mut obra = Obra {
        genero: r.juego.as_ref().and_then(|j| j.genero.as_deref()),
        ..estampas::obra(categoria, &leido.titulo)
    };
    if Recurso::de(r.hit.category_code.as_deref()) == Some(Recurso::Partitura) {
        obra.clase = Clase::Musica;
    }
    // Aquí su título se lee al lado.
    let obra = estampas::con_su_ambiente(obra, titulo);
    let imagen = suya(r).filter(|_| !tapada);
    let foto = imagen.map_or(Foto::No, |url| caratulas::foto_de_fuera(s, url));
    let tema = portadas::Tema {
        foto,
        ..portadas::Tema::de(obra, titulo)
    };
    portadas::portada(s, l, tema, [ancho, alto], radio)
}

/// La de una fila de la lista, de ese alto. En las compactas encoge: pegadas unas a otras serían una tira.
pub(super) fn miniatura(s: &State, l: &Lienzo, r: &Resultado, fila: f32) -> El {
    portada(s, l, r, medidas(l, fila), l.tk.r_chip)
}

/// Lo que mide la de una fila de ese alto.
pub(super) fn medidas(l: &Lienzo, fila: f32) -> [f32; 2] {
    let [ancho, alto] = if l.compacto { PEQUENA } else { MINIATURA };
    let cabe = ((fila - 10.0) / alto).min(1.0);
    [ancho, alto].map(|m| (m * cabe).round())
}

/// La de la ficha, a todo lo ancho. Una imagen de verdad se enseña entera.
pub(super) fn de_ficha(s: &State, l: &Lienzo, r: &Resultado) -> El {
    // Las de un programa vienen en su LÉEME, que se lee después: van con él, al final.
    let hay = !r.hit.procedencia.muestras.is_empty() || suya(r).is_some();
    if !hay && !crate::consultor::InfraRed::puede_traer_imagenes(r) {
        return portada(s, l, r, [0.0, FRANJA], l.tk.r_ctl).w_full();
    }
    // El sitio se guarda desde el principio: lo que tarde en llegar no empuja lo de debajo.
    las_imagenes(s, l, r)
}

/// Las capturas de un programa, que vienen en su LÉEME: su hueco está guardado desde que se abre la ficha. Sin ninguna, se
/// queda su dibujo.
pub(super) fn galeria_de_un_programa(
    s: &State,
    l: &Lienzo,
    r: &Resultado,
    entera: bool,
) -> Option<El> {
    let p = r.proyecto.as_ref()?;
    if r.es_rehecho() || !matches!(p.forja, SourceKind::GitHub | SourceKind::GitLab) {
        return None;
    }
    let alto = if entera {
        (l.alto * 0.46).clamp(200.0, 420.0).round()
    } else {
        FRANJA + 40.0
    };
    Some(las_imagenes_a(s, l, r, alto))
}

/// Las imágenes de una obra y, mientras llegan o si no las hay, su dibujo.
fn las_imagenes(s: &State, l: &Lienzo, r: &Resultado) -> El {
    las_imagenes_a(s, l, r, (l.panel * 0.56).clamp(180.0, 240.0))
}

fn las_imagenes_a(s: &State, l: &Lienzo, r: &Resultado, alto: f32) -> El {
    let dibujo = portada(s, l, r, [0.0, alto], l.tk.r_ctl).w_full();
    let imagenes = imagenes(s, r);
    if imagenes.is_empty() {
        return dibujo;
    }
    let indice = s.vistazo.get(&r.clave()).copied().unwrap_or_default() % imagenes.len();
    let url = &imagenes[indice];
    // La siguiente, preparada; la que se ve, la última que se apunta, que es la primera que se trae.
    if imagenes.len() > 1 {
        let otra = &imagenes[(indice + 1) % imagenes.len()];
        let _ = s.caratulas.ejemplo(r.hit.source, otra, true, false);
    }
    let _ = s.caratulas.ejemplo(r.hit.source, url, true, false);
    let (suya, titulo) = (url.clone(), obra::de_resultado(r));
    Galeria {
        clave: "un-vistazo",
        dibujo,
        imagen: caratulas::ejemplo_grande(s, url),
        perdida: caratulas::ejemplo_perdido(s, url),
        llena: false,
        orillas: s.caratulas.orillas(url, true),
        alto,
        indice,
        total: imagenes.len(),
        mover: mover_vistazo,
        ampliar: Box::new(move |s| abrir_en_grande(s, &suya, &titulo)),
    }
    .pintar(l)
}

/// Las imágenes de una ficha, de una en una: con sus flechas, con los dedos y con el teclado. Al pulsar la que se ve se
/// abre en el visor.
pub(crate) struct Galeria<'a> {
    pub clave: &'static str,
    /// El de puntos, que se ve hasta que llega la imagen y se queda si no llega.
    pub dibujo: El,
    pub imagen: Option<&'a Image>,
    /// Se pidió y no ha llegado: se dice, que el dibujo solo parecería que aún viene.
    pub perdida: bool,
    /// Casi tiene la forma del hueco: se llena, que las tiras que sobrarían parecen un marco.
    pub llena: bool,
    /// Los colores de la imagen, para los lados que no llena.
    pub orillas: Option<Pixels>,
    pub alto: f32,
    pub indice: usize,
    pub total: usize,
    pub mover: fn(&mut State, bool) -> bool,
    pub ampliar: Box<dyn Fn(&mut State)>,
}

impl Galeria<'_> {
    pub(crate) fn pintar(self, l: &Lienzo) -> El {
        let Self {
            clave,
            dibujo,
            imagen,
            perdida,
            llena,
            orillas,
            alto,
            indice,
            total,
            mover,
            ampliar,
        } = self;
        // Con su fondo, que por los lados no asome el dibujo.
        let orillas = orillas.filter(|_| imagen.is_some() && !llena);
        let con_orillas = orillas.is_some();
        let lados = orillas.map(|o| portadas::lados(l, &o, alto, l.tk.r_ctl));
        let cual = tf!("Imagen {} de {total}", indice + 1);
        let imagen = imagen.map(|imagen| {
            el().key(format!("{clave}-imagen-{indice}"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(l.tk.r_ctl)
                .role("button")
                .label(crate::idioma::dicho(tf!("{cual}. Ver en grande")))
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut State| ampliar(s))
                // Entera, sin recortar: aquí se viene a mirarla.
                .fill(if con_orillas {
                    Color::TRANSPARENT
                } else {
                    l.tk.bg[1]
                })
                .pixels_fit(
                    imagen.pixels(),
                    if llena {
                        SurfaceFit::Fill
                    } else {
                        SurfaceFit::Fit
                    },
                )
        });
        let flecha = |adelante: bool| {
            let (icono, nombre, lado) = if adelante {
                (&icons::DESPLEGAR, t!("Imagen siguiente"), "siguiente")
            } else {
                (&icons::ANTERIOR, t!("Imagen anterior"), "anterior")
            };
            IconButton::new(icono)
                .variant(IconButtonVariant::GhostMuted)
                .label(crate::idioma::dicho(nombre))
                .on_press(move |s: &mut State| {
                    mover(s, adelante);
                })
                .build(&l.k)
                .key(format!("{clave}-{lado}"))
        };
        let puesto = (total > 1).then(|| tf!("{} de {total}", indice + 1));
        let aviso = perdida.then(|| {
            if total > 1 {
                t!("Esta imagen no ha llegado")
            } else {
                t!("La imagen no ha llegado")
            }
            .to_owned()
        });
        let dicho: Vec<String> = [puesto, aviso].into_iter().flatten().collect();
        let pie = (!dicho.is_empty()).then(|| {
            // Opaco: debajo puede haber una imagen de cualquier color.
            row()
                .key(format!("{clave}-pie"))
                .absolute(8.0, (alto - 40.0).max(0.0))
                .h(32.0)
                .px(4.0)
                .gap(2.0)
                .items_center()
                .radius(l.tk.r_ctl)
                // De otro tono que las bandas de la imagen, y con su borde: del mismo parecía un mordisco en la foto.
                .fill(l.tk.bg[2])
                .border(1.0, l.tk.line[2])
                .children((total > 1).then(|| flecha(false)))
                .children((total > 1).then(|| flecha(true)))
                .child({
                    let dicho = text(dicho.join(" · "))
                        .font(l.k.ty.text_small_medium)
                        .color(l.tk.tinta[0])
                        .px(6.0);
                    // Cuál es ya lo dice la imagen; que no ha llegado, solo esto.
                    if perdida {
                        dicho.role("status")
                    } else {
                        dicho.a11y_hidden()
                    }
                })
        });
        el().key(clave)
            .w_full()
            .h(alto)
            .role("group")
            .label(t!("Imágenes de muestra"))
            .on_key_preview(
                move |s: &mut State, ev: &KeyEvent, _: &mut Tx| match ev.key {
                    Key::Left => mover(s, false),
                    Key::Right => mover(s, true),
                    _ => false,
                },
            )
            .claims_drag_axis(true)
            .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
                if d.phase == Phase::Up && d.dx.abs() > 36.0 {
                    mover(s, d.dx < 0.0);
                }
            })
            .child(dibujo)
            .children(lados)
            .children(imagen)
            .children(pie)
    }
}

/// Abre en el visor una imagen que ya se ve en su ficha, sin volver a pedirla ni guardarla.
pub(crate) fn abrir_en_grande(s: &mut State, url: &str, titulo: &str) {
    let Some((ancho, alto, rgba)) = caratulas::pixeles_de_ejemplo(s, url) else {
        return;
    };
    let _ = crate::visor::abrir_imagen_de_muestra(s, titulo, ancho, alto, rgba);
}

fn mover_vistazo(s: &mut State, siguiente: bool) -> bool {
    let Some(r) = s.ficha() else {
        return false;
    };
    let imagenes = imagenes(s, r);
    if imagenes.len() < 2 {
        return false;
    }
    let clave = r.clave();
    let actual = s.vistazo.entry(clave).or_default();
    *actual = if siguiente {
        (*actual + 1) % imagenes.len()
    } else {
        (*actual + imagenes.len() - 1) % imagenes.len()
    };
    true
}

fn imagenes(s: &State, r: &Resultado) -> Vec<String> {
    if crate::por_su_ficha::tapada(s, r) {
        return Vec::new();
    }
    let mut imagenes = r.hit.procedencia.muestras.clone();
    if let Some(contenido) = s.detalle_vistazo.get(&r.clave()) {
        imagenes.extend(contenido.imagenes.iter().cloned());
    }
    if imagenes.is_empty()
        && let Some(url) = suya(r)
    {
        imagenes.push(url.to_owned());
    }
    imagenes.retain(|url| undaload_sources::caratulas::admitida(url));
    imagenes.dedup();
    imagenes.truncate(12);
    imagenes
}

/// Pide lo que se enseña de la ficha abierta, y solo de esa.
pub(crate) fn pedir(s: &mut State) {
    let abierta = s.ficha().map(Resultado::clave);
    s.detalle_vistazo
        .retain(|clave, _| abierta.as_ref() == Some(clave));
    s.vistazo.retain(|clave, _| abierta.as_ref() == Some(clave));
    // Cerrada la ficha, nadie espera lo que le faltaba.
    let de_otra = |(clave, _): &mut (String, _)| abierta.as_ref() != Some(clave);
    if let Some((_, tarea)) = s.vistazo_en_marcha.take_if(de_otra) {
        tarea.abort();
    }
    if abierta.is_none() || s.entorno.mudo {
        return;
    }
    let Some(resultado) = s.abierto.clone() else {
        return;
    };
    // Lo que su fuente no cuente se busca en las fichas públicas.
    let obras = crate::resolver::de(s, &resultado);
    // Las mismas reglas que las carátulas: sin ellas no se pregunta nada de lo que se mira.
    if !caratulas::se_pregunta(s)
        || s.sin_red
        || !crate::consultor::InfraRed::hay_vistazo(&resultado) && obras.is_empty()
        // De una película se pregunta fuera de su fuente: solo si la persona deja preguntar qué es cada obra.
        || crate::consultor::InfraRed::es_de_cine(&resultado)
            && !crate::biblioteca::averiguar::se_puede(s)
        // La de un modelo ya trae lo suyo. Si no se ha podido traer, vale lo de siempre.
        || crate::explorar::la_del_resultado(s, &resultado).is_some_and(|a| !a.fallo())
    {
        return;
    }
    let clave = resultado.clave();
    if s.detalle_vistazo.contains_key(&clave) {
        return;
    }
    s.detalle_vistazo
        .insert(clave.clone(), Contenido::default());
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let privada = s.preferencias.privada;
    let en_la_web = crate::resolver::en_la_web(s, &obras);
    let suya = clave.clone();
    let tarea = s.entorno.lanzar_cortable(async move {
        let contenido = infra.cargar_vistazo(&resultado).await;
        // Lo que tarda más llega después: lo de ahora no lo espera.
        let falta = contenido.clone();
        buzon.enviar(crate::runtime::Evento::Vistazo(
            clave.clone(),
            privada,
            contenido,
        ));
        let mut hay = falta.clone().unwrap_or_default();
        let entero = match &falta {
            Some(hay) => infra.completar_vistazo(&resultado, hay, privada).await,
            None => None,
        };
        let enviar = |suyo: &Contenido| {
            let suyo = Some(suyo.clone());
            buzon.enviar(crate::runtime::Evento::Vistazo(
                clave.clone(),
                privada,
                suyo,
            ));
        };
        if let Some(entero) = entero {
            enviar(&entero);
            hay = entero;
        }
        let avisar = |llega: Llega<'_>| match llega {
            Llega::Mas(contenido) => enviar(contenido),
            Llega::EsDeAdultos => {
                buzon.enviar(crate::runtime::Evento::EsDeAdultos(clave.clone()));
            }
        };
        crate::resolver::completar(&infra, &obras, en_la_web.as_ref(), hay, avisar).await;
    });
    s.vistazo_en_marcha = Some((suya, tarea));
}

/// Lo pedido por una red no se enseña al pasar a la otra.
pub(crate) fn limpiar(s: &mut State) {
    s.detalle_vistazo.clear();
    s.vistazo.clear();
}

/// Cómo empieza y qué archivos trae. Va al final: al llegar no mueve nada de lo que ya se lee.
pub(super) fn por_dentro(s: &State, l: &Lienzo, r: &Resultado) -> Vec<El> {
    let Some(suyo) = s.detalle_vistazo.get(&r.clave()) else {
        return Vec::new();
    };
    let texto = suyo.texto.as_ref().filter(|t| !t.trim().is_empty());
    let texto = texto.map(|t| {
        text(t.clone())
            .key("un-vistazo-texto")
            .font(l.k.ty.ui)
            .color(l.tk.tinta[0])
            .w_full()
            .py(l.aire(10.0))
            // Un LÉEME trae direcciones más largas que la ficha.
            .wrap_anywhere()
            .selectable(true)
    });
    let archivos = suyo.archivos.iter().enumerate().map(|(i, nombre)| {
        text(nombre.clone())
            .key(format!("un-vistazo-archivo-{i}"))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .w_full()
            .py(4.0)
            .truncate_middle()
            .help_when_truncated(nombre.clone())
    });
    // Las de un programa ya van arriba.
    let arriba = crate::consultor::InfraRed::puede_traer_imagenes(r)
        || r.proyecto
            .as_ref()
            .is_some_and(|p| p.forja != SourceKind::HuggingFace);
    let imagenes = (!suyo.imagenes.is_empty() && !arriba)
        .then(|| el().w_full().py(l.aire(10.0)).child(las_imagenes(s, l, r)));
    imagenes.into_iter().chain(texto).chain(archivos).collect()
}

/// Oírla o verla un momento, si su fuente da por dónde. No suena nada hasta que se pide.
pub(super) fn escuchar_o_ver(s: &State, l: &Lienzo, r: &Resultado) -> Option<El> {
    let suyo = s.detalle_vistazo.get(&r.clave());
    let dada = &r.hit.procedencia;
    let audio = suyo
        .and_then(|c| c.audio.as_ref())
        .or(dada.muestra_audio.as_ref());
    let video = suyo
        .and_then(|c| c.video.as_ref())
        .or(dada.muestra_video.as_ref());
    let boton = |url: &String, de_audio: bool| {
        // Con la búsqueda privada puesta, por Tor solo se trae un trozo.
        let entero = !de_audio
            && !s.preferencias.privada
            && undaload_engines::video::es_un_archivo(url)
            && crate::consultor::medio_admitido(r.hit.source, r.hit.source_url.as_deref(), url);
        let adulta = crate::reproduccion::Publicacion::es_adulta(s, r, url);
        let (nombre, clave) = if de_audio {
            (t!("Escuchar un trozo"), "escuchar-un-trozo")
        } else if entero {
            (t!("Ver sin descargar"), "ver-sin-descargar")
        } else {
            (t!("Ver un trozo"), "ver-un-trozo")
        };
        let (url, titulo) = (url.clone(), obra::de_resultado(r));
        let (kind, pagina) = (r.hit.source, r.hit.source_url.clone());
        Button::new(crate::idioma::dicho(nombre))
            .icon(&icons::SEGUIR)
            .disabled(s.sin_red)
            .on_press(move |s: &mut State| {
                if entero {
                    let suya = crate::reproduccion::Publicacion::de_un_archivo(
                        url.clone(),
                        titulo.clone(),
                        adulta,
                    );
                    crate::reproduccion::ver_de_una_ficha(s, suya, kind, pagina.clone());
                    return;
                }
                crate::reproduccion::ver_un_trozo(
                    s,
                    kind,
                    pagina.clone(),
                    url.clone(),
                    titulo.clone(),
                    de_audio,
                );
            })
            .build(&l.k)
            .grow(1.0)
            .key(clave)
    };
    let botones: Vec<El> = [(audio, true), (video, false)]
        .into_iter()
        .filter_map(|(url, de_audio)| Some(boton(url?, de_audio)))
        .collect();
    (!botones.is_empty()).then(|| row().w_full().flex_wrap().gap(8.0).children(botones))
}

/// La de la ficha de una descarga: más baja, que debajo va lo que se puede hacer.
pub(super) fn de_descarga(s: &State, l: &Lienzo, f: &Fila) -> El {
    let titulo = f.titulo();
    let tema = portadas::Tema {
        foto: super::biblioteca::foto_de_descarga(s, f),
        ..tema_de_descarga(s, f, &titulo)
    };
    portadas::portada(s, l, tema, [0.0, 84.0], l.tk.r_ctl).w_full()
}

/// La de una descarga en su fila: se llena según baja.
pub(super) fn de_fila_de_descarga(s: &State, l: &Lienzo, f: &Fila, medidas: [f32; 2]) -> El {
    let titulo = f.titulo();
    let tema = portadas::Tema {
        lleno: if f.terminada() {
            1.0
        } else {
            f.progreso as f32 / 100.0
        },
        foto: super::biblioteca::foto_de_descarga(s, f),
        ..tema_de_descarga(s, f, &titulo)
    };
    portadas::portada(s, l, tema, medidas, l.tk.r_chip)
}

/// De la que es para adultos, solo el ambiente que diga su título, aunque por su nombre parezca otra cosa.
pub(crate) fn tema_de_descarga<'a>(s: &State, f: &'a Fila, titulo: &'a str) -> portadas::Tema<'a> {
    let clase = if crate::continuar::es_adulta_la_fila(s, f) {
        Category::Adult
    } else {
        obra::leer(&f.nombre, f.ruta.as_deref()).clase
    };
    let obra = estampas::con_su_ambiente(estampas::obra(clase, titulo), &f.nombre);
    portadas::Tema::de(obra, &f.id)
}

/// Una de las cifras de arriba.
pub(super) struct Cifra {
    valor: String,
    /// Lo que mide.
    de: String,
    /// La fila de la tabla que sobra si esta se enseña.
    pub fila: &'static str,
    /// De dónde sale, si nadie lo ha comprobado.
    segun: Option<&'static str>,
    /// Ocupa lo que mide, y las demás se reparten el resto.
    a_su_medida: bool,
}

impl Cifra {
    /// Para una palabra o un número largo, que en un tercio de la ficha no cabría.
    pub(super) fn a_su_medida(self) -> Self {
        Self {
            a_su_medida: true,
            ..self
        }
    }

    pub(super) fn nueva(valor: String, de: &str) -> Self {
        Self {
            valor,
            de: de.to_owned(),
            fila: "",
            segun: None,
            a_su_medida: false,
        }
    }
}

/// Con lo que se decide, de más a menos; como mucho tres, y solo lo que se sabe. Con la letra grande, en la
/// ficha de al lado caben dos.
pub(super) fn cifras(s: &State, l: &Lienzo, r: &Resultado, solo: bool) -> Vec<Cifra> {
    /// Las letras de una licencia que caben enteras en un tercio de la ficha.
    const LICENCIA: usize = 8;
    let cifra = |valor: String, de: &str, fila| Cifra {
        valor,
        de: de.to_owned(),
        fila,
        segun: None,
        a_su_medida: false,
    };
    let mut cifras = Vec::new();
    if r.es_rehecho() {
        // Lo primero es traer la copia; la versión y la licencia del programa van con sus datos.
        return cifras;
    }
    cifras.extend(
        r.hit
            .size
            .map(|bytes| cifra(formato::tamano(bytes), t!("Tamaño"), t!("Tamaño"))),
    );
    if let Some(p) = &r.proyecto {
        match p.forja {
            SourceKind::Homebrew | SourceKind::HomebrewCasks => {}
            SourceKind::HuggingFace => {
                cifras.push(cifra(
                    formato::cantidad(p.estrellas),
                    t!("Me gusta"),
                    t!("Me gusta"),
                ));
            }
            _ => cifras.push(cifra(
                formato::cantidad(p.estrellas),
                t!("Estrellas"),
                t!("Estrellas"),
            )),
        }
        if let Some(Some(Ok(Some(version)))) = s.versiones.get(&r.clave())
            // La de un modelo es la huella de un cambio: no dice nada a nadie.
            && version.etiqueta.contains('.')
            && version.etiqueta.chars().count() <= 9
        {
            cifras.push(cifra(version.etiqueta.clone(), t!("Versión"), ""));
        }
        cifras.extend(
            p.licencia
                .clone()
                .filter(|x| x.chars().count() <= LICENCIA)
                .map(|x| cifra(x, t!("Licencia"), t!("Licencia"))),
        );
    }
    // De un material, si se puede usar pesa tanto como lo que ocupa. Qué permite lo cuenta la tabla.
    if r.proyecto.is_none() && matches!(r.hit.category, Category::Recursos | Category::Android) {
        cifras.extend(
            crate::procedencia::de(r)
                .licencia
                .filter(|x| x.chars().count() <= LICENCIA)
                .map(|x| cifra(x, t!("Licencia"), "")),
        );
    }
    if let Some(segundos) = r.hit.video.as_ref().and_then(|v| v.segundos) {
        cifras.push(cifra(
            formato::reloj(u64::from(segundos)),
            t!("Duración"),
            t!("Duración"),
        ));
    }
    cifras.extend(r.hit.seeders.map(|n| match n {
        0 => cifra(t!("Nadie").to_owned(), t!("Comparte"), t!("Lo comparten")),
        n if r.segun_la_web() => {
            cifra(formato::cantidad(n), t!("Según la web"), t!("Lo comparten"))
        }
        n => cifra(formato::cantidad(n), t!("Comparten"), t!("Lo comparten")),
    }));
    if (r.ficha.calidad.is_some() || r.hit.video.is_some())
        && let Some(calidad) = obra::como_viene(r).into_iter().next()
    {
        // Nadie lo ha abierto: es lo que dice quien lo publica, y se lee sin tener que señalarlo.
        let de = if r.hit.video.is_some() {
            t!("En la página")
        } else {
            t!("En el título")
        };
        let corta = calidad.rsplit(" · ").next().unwrap_or(&calidad);
        cifras.push(Cifra {
            segun: obra::segun_quien(std::iter::once(r)),
            a_su_medida: false,
            ..cifra(corta.to_owned(), de, "")
        });
    }
    let caben = if solo || l.k.text_scale() < 1.12 {
        3
    } else {
        2
    };
    cifras.truncate(caben);
    cifras
}

/// Los datos de la tabla sin lo que ya dicen las cifras de arriba.
pub(super) fn sin_repetir(
    datos: Vec<(&'static str, String)>,
    cifras: &[Cifra],
) -> Vec<(&'static str, String)> {
    let queda = |(etiqueta, valor): (&'static str, String)| {
        if cifras.iter().any(|c| c.fila == etiqueta) {
            return None;
        }
        if etiqueta == t!("Versión") {
            let version = cifras.iter().find(|c| c.de == etiqueta);
            return match version.and_then(|c| valor.strip_prefix(&c.valor)) {
                Some("") => None,
                Some(cuando) => Some((
                    t!("Publicada"),
                    cuando.trim_start_matches(t!(", del ")).to_owned(),
                )),
                None => Some((etiqueta, valor)),
            };
        }
        if ![t!("Licencia"), t!("Según su título"), t!("Según la página")].contains(&etiqueta) {
            return Some((etiqueta, valor));
        }
        let resto: Vec<&str> = valor
            .split(" · ")
            .filter(|parte| cifras.iter().all(|c| c.valor != *parte))
            .collect();
        (!resto.is_empty()).then(|| (etiqueta, formato::mayuscula(&resto.join(" · "))))
    };
    datos.into_iter().filter_map(queda).collect()
}

/// Lo que ocupan más o menos unas letras de ese tamaño: las chinas, el doble de ancho.
fn mas_o_menos(dicho: &str, letra: f32) -> f32 {
    let anchas = dicho.chars().filter(|c| *c >= '\u{2e80}').count() as f32;
    let resto = dicho.chars().count() as f32 - anchas;
    letra * (anchas + resto * 0.56)
}

/// Las cifras, en una tira. A partes iguales si son números cortos; si alguna va a su medida, cada una ocupa lo suyo y se
/// reparten lo que sobra. Una sola se queda en la tabla: suelta parecería un título. Con `ancho`, si no caben en él se
/// escriben más pequeñas, más juntas y con lo que miden en dos renglones antes que cortarlas.
pub(super) fn tira(l: &Lienzo, cifras: &[Cifra], ancho: Option<f32>) -> Option<El> {
    if cifras.len() < 2 {
        return None;
    }
    let a_medida = cifras.iter().any(|c| c.a_su_medida);
    let pequena = l.k.text_size(12.0);
    let mide = |c: &Cifra, apretada: bool| {
        if !apretada {
            return mas_o_menos(&c.valor, l.k.text_size(17.0)).max(mas_o_menos(&c.de, pequena));
        }
        let palabra = |p: &str| mas_o_menos(p, pequena);
        let la_mayor = c.de.split(' ').map(palabra).fold(0.0, f32::max);
        let en_dos = if c.de.contains(' ') {
            la_mayor.max(palabra(&c.de) * 0.6)
        } else {
            la_mayor
        };
        mas_o_menos(&c.valor, l.k.text_size(14.0)).max(en_dos)
    };
    let ocupan = cifras.iter().map(|c| mide(c, false)).sum::<f32>()
        + (cifras.len() - 1) as f32 * (2.0 * 14.0 + 1.0);
    let apretadas = a_medida && ancho.is_some_and(|hay| ocupan > hay);
    let (letra, entre) = if apretadas { (14.0, 8.0) } else { (17.0, 14.0) };
    let una = |c: &Cifra| {
        let dicho = format!("{}: {}", c.de, c.valor);
        let suya = col().role("group");
        let suya = match c.segun {
            Some(segun) => suya
                .label(crate::idioma::dicho(format!("{dicho}. {segun}")))
                .help(crate::idioma::dicho(segun)),
            None => suya.label(crate::idioma::dicho(dicho)),
        };
        let suya = if a_medida {
            // Un texto que se puede cortar no pide sitio por sí mismo. Va detrás de `grow`, que lo pone a cero.
            suya.grow(1.0).flex_basis(mide(c, apretadas))
        } else {
            suya.grow(1.0).flex_basis(0.0).min_w(0.0)
        };
        let de = text(c.de.clone())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2]);
        suya.gap(1.0)
            .child(
                text(c.valor.clone())
                    .font(l.k.text(TextStyle::new(letra, 600.0)))
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
            .child(if apretadas {
                de.wrap().max_lines(2)
            } else {
                de.truncate()
            })
    };
    let mut tira = row().key("cifras").w_full().gap(entre);
    for (i, c) in cifras.iter().enumerate() {
        if i > 0 {
            tira = tira.child(el().w(1.0).h(l.k.text_size(34.0)).fill(l.tk.line[1]));
        }
        tira = tira.child(una(c));
    }
    Some(tira.items_center())
}
