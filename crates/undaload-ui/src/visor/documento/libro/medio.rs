//! Los vídeos y los sonidos que trae un libro. Se sacan a una carpeta de paso, que se va con el libro, y los pone el
//! reproductor de siempre: el vídeo se abre encima y al cerrarlo se vuelve a la página; el sonido se oye sin dejar de leer,
//! con sus mandos en ella.

use std::path::{Path, PathBuf};

use rune::{Color, El, SurfaceFit, Tx, col, el, icon, row};
use undaload_engines::contenido;
use undaload_engines::fallos::en_frase;
use undaload_engines::taller::lectura::{Bloque, Libro, Medio};

use super::super::musica::Suelta;
use super::super::pagina::Pieza;
use super::Lector;
use crate::errores::Sujeto;
use crate::idioma::text;
use crate::state::{State, Tono};
use crate::visor::{Noticia, Pase, avisar, con};
use crate::vista::Lienzo;
use crate::{formato, icons, reproduccion};

/// Alto del sitio de un sonido.
pub(in crate::visor::documento) const SONIDO: f32 = 64.0;
/// Lado de su botón.
const BOTON: f32 = 40.0;

/// Lo del libro que se ha puesto en marcha.
#[derive(Debug)]
pub(in crate::visor::documento) struct EnMarcha {
    recurso: u32,
    /// Con qué número lo conoce el reproductor. Nada mientras se saca.
    numero: Option<u64>,
    /// Dónde está sacado, para no sacarlo otra vez.
    sacado: Option<Sacado>,
    /// Lo que se está viendo de él en la página.
    va: Option<Va>,
}

/// Por dónde va un sonido, en segundos enteros: es lo que se enseña, y solo cuando cambia se vuelve a pintar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Va {
    pausa: bool,
    segundo: u64,
    dura: Option<u64>,
}

impl EnMarcha {
    /// Un sonido por la mitad, para las escenas.
    pub(super) fn de_muestra(recurso: u32) -> Self {
        Self {
            recurso,
            numero: None,
            sacado: None,
            va: Some(Va {
                pausa: false,
                segundo: 74,
                dura: Some(212),
            }),
        }
    }
}

#[derive(Debug)]
struct Sacado {
    ruta: PathBuf,
    subtitulos: Vec<PathBuf>,
    /// Al soltarla, se borra lo sacado.
    _suelta: Suelta,
}

struct Llega(u32, Result<Sacado, String>);

/// Saca del libro un medio, con sus subtítulos.
fn sacar(libro: &Path, nombre: &str, subtitulos: &[(String, String)]) -> Result<Sacado, String> {
    let suelta = Suelta::nueva()?;
    let de = |nombre: &str, en: &str| {
        contenido::sacar(libro, nombre, &suelta.carpeta().join(en)).map_err(en_frase)
    };
    let ruta = de(nombre, "medio")?;
    let mut suyos = Vec::new();
    for (i, (nombre, lengua)) in subtitulos.iter().enumerate() {
        // Sin unos subtítulos se ve igual.
        let Ok(sacado) = de(nombre, &format!("letras-{i}")) else {
            continue;
        };
        let lengua: String = lengua
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(12)
            .collect();
        let extension = sacado.extension().unwrap_or_default().to_string_lossy();
        // El reproductor sabe de qué lengua son por su nombre.
        let puesto = ruta.with_extension(format!("{lengua}.{extension}"));
        if !puesto.exists() && std::fs::rename(&sacado, &puesto).is_ok() {
            suyos.push(puesto);
        }
    }
    Ok(Sacado {
        ruta,
        subtitulos: suyos,
        _suelta: suelta,
    })
}

/// Cómo se llama en la pantalla y para VoiceOver.
fn como_se_llama(m: &Medio) -> &str {
    if !m.nombre.is_empty() {
        &m.nombre
    } else if m.video {
        t!("Vídeo")
    } else {
        t!("Sonido")
    }
}

fn de(libro: &Libro, capitulo: u32, bloque: usize) -> Option<&Medio> {
    match libro
        .capitulos
        .get(capitulo as usize)?
        .bloques
        .get(bloque)?
    {
        Bloque::Medio(m) => Some(m),
        _ => None,
    }
}

impl Lector {
    /// Lo pone en marcha. Un sonido que ya lo está, se para o sigue.
    fn poner_medio(&mut self, s: &mut State, capitulo: u32, bloque: usize) {
        let Some(m) = de(&self.libro, capitulo, bloque).cloned() else {
            return;
        };
        self.voz.parar();
        if let Some(e) = self.medio.as_ref().filter(|e| e.recurso == m.recurso) {
            if e.va.is_some() {
                reproduccion::alternar_pausa(s);
                return;
            }
            if e.sacado.is_none() {
                return;
            }
            self.tocar_medio(s, &m);
            return;
        }
        let nombre = |cual: u32| Some(self.libro.recursos.get(cual as usize)?.nombre.clone());
        let Some(suyo) = nombre(m.recurso) else {
            return;
        };
        let subtitulos: Vec<(String, String)> = m
            .subtitulos
            .iter()
            .filter_map(|(cual, lengua)| Some((nombre(*cual)?, lengua.clone())))
            .collect();
        self.medio = Some(EnMarcha {
            recurso: m.recurso,
            numero: None,
            sacado: None,
            va: None,
        });
        let (libro, recurso) = (self.ruta.clone(), m.recurso);
        avisar(s, move || {
            Box::new(Llega(recurso, sacar(&libro, &suyo, &subtitulos)))
        });
    }

    fn tocar_medio(&mut self, s: &mut State, m: &Medio) {
        let titulo = if m.nombre.is_empty() {
            self.como_se_llama()
        } else {
            m.nombre.clone()
        };
        let Some(e) = &mut self.medio else { return };
        let Some(x) = &e.sacado else { return };
        let numero = reproduccion::ver_del_libro(s, &x.ruta, &x.subtitulos, titulo, !m.video);
        e.numero = Some(numero);
    }

    /// Ha acabado de sacarse. Si `noticia` es otra cosa, la devuelve.
    pub(super) fn llega_medio(&mut self, s: &mut State, noticia: Noticia) -> Option<Noticia> {
        let Llega(recurso, sacado) = match noticia.downcast::<Llega>() {
            Ok(l) => *l,
            Err(n) => return Some(n),
        };
        // Se ha pedido otro mientras tanto.
        let e = self.medio.as_mut().filter(|e| e.recurso == recurso)?;
        match sacado {
            Ok(x) => {
                e.sacado = Some(x);
                let suyo = self.libro.capitulos.iter().flat_map(|c| &c.bloques);
                let suyo = suyo.into_iter().find_map(|b| match b {
                    Bloque::Medio(m) if m.recurso == recurso => Some((**m).clone()),
                    _ => None,
                });
                if let Some(m) = suyo {
                    self.tocar_medio(s, &m);
                }
            }
            Err(no) => {
                self.medio = None;
                s.avisar(Tono::Mal(Sujeto::del_visor(s)), formato::mayuscula(&no));
            }
        }
        None
    }

    /// Mira por dónde va el sonido. Dice si hay que volver a pintar.
    pub(super) fn latir_medio(&mut self, s: &State, tx: &mut Tx) -> bool {
        let Some(e) = &mut self.medio else {
            return false;
        };
        // El de una escena no está en el reproductor: se queda como está.
        let Some(numero) = e.numero else {
            return false;
        };
        let va = reproduccion::en_su_pagina(s, numero).map(|v| Va {
            pausa: v.pausa || v.acabado,
            segundo: v.segundo_de_verdad().max(0.0) as u64,
            dura: v.duracion.map(|d| d.round() as u64),
        });
        if va.is_some_and(|v| !v.pausa) {
            tx.wake_after(std::time::Duration::from_millis(250));
        }
        let cambia = e.va != va;
        e.va = va;
        cambia
    }

    /// Un medio en su sitio de la página.
    pub(super) fn pinta_medio(
        &self,
        l: &Lienzo,
        (tinta, suave): (Color, Color),
        p: &Pieza,
        (capitulo, bloque): (u32, usize),
        m: &Medio,
    ) -> El {
        let nombre = como_se_llama(m).to_owned();
        let e = self.medio.as_ref().filter(|e| e.recurso == m.recurso);
        let va = e.and_then(|e| e.va);
        let sacando = va.is_none() && e.is_some_and(|e| e.sacado.is_none());
        let en_marcha = va.is_some_and(|v| !v.pausa);
        let fondo = Color { a: 0.06, ..tinta };
        let boton = el()
            .size(BOTON, BOTON)
            .center()
            .radius(BOTON / 2.0)
            .fill(if m.video {
                Color {
                    a: 0.6,
                    ..Color::BLACK
                }
            } else {
                Color { a: 0.1, ..tinta }
            })
            .opacity(if sacando { 0.5 } else { 1.0 })
            .child(
                icon(
                    if en_marcha {
                        &icons::PAUSAR
                    } else {
                        &icons::SEGUIR
                    },
                    18.0,
                )
                .color(if m.video { Color::WHITE } else { tinta }),
            );
        let hacer = match (m.video, en_marcha) {
            (true, _) => tf!("Ver {nombre}"),
            (false, true) => tf!("Pausar {nombre}"),
            (false, false) => tf!("Escuchar {nombre}"),
        };
        let caja = el()
            .key(format!("medio-{capitulo}-{bloque}"))
            .absolute(p.x, 0.0)
            .w(p.ancho)
            .h(p.alto)
            .radius(12.0)
            .clip_rounded(12.0)
            .fill(fondo)
            .role("button")
            .label(crate::idioma::dicho(hacer))
            .focusable(true)
            .press_scale(0.99)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                con::<Self>(s, tx, |v, s, _: &mut Pase, _| {
                    v.poner_medio(s, capitulo, bloque);
                });
            });
        if m.video {
            let foto = m.foto.and_then(|f| self.lamina(f, p.ancho).ok().flatten());
            let foto = foto.map(|c| {
                el().absolute(0.0, 0.0)
                    .w(p.ancho)
                    .h(p.alto)
                    .native_surface(c.superficie(), SurfaceFit::Fit)
            });
            return caja.children(foto).child(
                el().absolute(0.0, 0.0)
                    .w(p.ancho)
                    .h(p.alto)
                    .center()
                    .child(boton),
            );
        }
        let reloj = va.map(|v| match v.dura {
            Some(d) => format!("{} / {}", formato::reloj(v.segundo), formato::reloj(d)),
            None => formato::reloj(v.segundo),
        });
        let parte = va.and_then(|v| {
            let d = v.dura.filter(|d| *d > 0)?;
            Some((v.segundo as f32 / d as f32).clamp(0.0, 1.0))
        });
        let ancho = p.ancho;
        caja.child(
            row()
                .w(p.ancho)
                .h(p.alto)
                .px(12.0)
                .gap(12.0)
                .items_center()
                .child(boton)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            rune::text(nombre)
                                .font(l.k.ty.ui_medium)
                                .color(tinta)
                                .truncate(),
                        )
                        .children(reloj.map(|r| {
                            text(r)
                                .font(l.k.ty.text_small)
                                .font_features([(*b"tnum", 1)])
                                .color(suave)
                        })),
                ),
        )
        // Lo que lleva, por el borde de abajo.
        .children(parte.map(|k| {
            el().absolute(0.0, p.alto - 3.0)
                .w(ancho * k)
                .h(3.0)
                .fill(Color { a: 0.5, ..tinta })
        }))
    }
}

#[cfg(test)]
mod pruebas {
    use rune::{Env, Runtime};

    use super::super::super::muestras::{self, Libro as Que};
    use super::*;
    use crate::visor::abierto_como;

    fn vueltas(rt: &mut Runtime<State>) {
        for _ in 0..4 {
            rt.update(|_, tx| tx.request_poll());
            rt.frame(1.0 / 60.0);
        }
    }

    /// El sonido se oye sin dejar de leer, se para en su sitio y se va con el libro; el vídeo se abre encima. Ninguno toca
    /// lo que la persona tuviera en la cola.
    #[test]
    fn lo_que_trae_el_libro_se_oye_y_se_ve_desde_su_pagina() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| muestras::libro(s, Que::Medio));
        vueltas(&mut rt);
        let dice = |rt: &Runtime<State>, que: &str| {
            let hay = rt.elements();
            hay.iter().any(|e| e.label.as_deref() == Some(que))
        };
        assert!(dice(&rt, "Pausar El capítulo, leído en voz alta"));
        assert!(dice(&rt, "Ver Los molinos de Consuegra"));

        let suelta = Suelta::nueva().expect("carpeta");
        let carpeta = suelta.carpeta().to_owned();
        let l = abierto_como::<Lector>(&mut rt.state).expect("libro");
        l.medio = Some(EnMarcha {
            recurso: 1,
            numero: None,
            sacado: Some(Sacado {
                ruta: carpeta.join("voz.mp3"),
                subtitulos: Vec::new(),
                _suelta: suelta,
            }),
            va: None,
        });
        let pulsar = |rt: &mut Runtime<State>| {
            rt.update(|s, tx| con::<Lector>(s, tx, |l, s, _, _| l.poner_medio(s, 8, 3)));
            vueltas(rt);
        };
        pulsar(&mut rt);
        let suena = rt.state.viendo.as_ref().expect("suena");
        assert!(suena.de_audio && suena.es_un_trozo && !suena.pausa);
        assert!(
            reproduccion::en_la_ventana(&rt.state).is_none(),
            "no tapa el libro"
        );
        pulsar(&mut rt);
        assert!(rt.state.viendo.as_ref().is_some_and(|v| v.pausa));
        assert!(dice(&rt, "Escuchar El capítulo, leído en voz alta"));

        crate::visor::cerrar(&mut rt.state);
        vueltas(&mut rt);
        assert!(rt.state.viendo.is_none(), "se va con el libro");
        assert!(!carpeta.exists());
    }

    #[test]
    fn el_video_se_abre_encima_y_debajo_sigue_el_libro() {
        let mut s = State::default();
        let numero =
            reproduccion::ver_del_libro(&mut s, Path::new("/x/a.mp4"), &[], "Faro".into(), false);
        let v = reproduccion::en_la_ventana(&s).expect("a la vista");
        assert_eq!((v.titulo.as_str(), v.en_su_pagina), ("Faro", false));
        assert!(reproduccion::en_su_pagina(&s, numero).is_none());
    }
}
