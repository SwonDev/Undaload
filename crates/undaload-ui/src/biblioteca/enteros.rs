//! Comprobar que unos cuantos archivos están enteros, y qué hacer con los que no.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use undaload_engines::descomprimir::es_comprimido;
use undaload_engines::enteros::{self, Visto};

use super::acciones::{self, Convirtiendo, Cuadro};
use super::{Clase, Noticia};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Uno que está mal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roto {
    pub ruta: PathBuf,
    /// Como se nombra: lo de adultos, sin su título.
    pub cual: String,
    pub que_le_pasa: String,
    pub arreglo: Option<Arreglo>,
}

/// Lo que se le puede hacer aquí mismo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arreglo {
    /// Montarlo otra vez con lo que se pueda leer.
    Video,
    /// Sacar lo que se pueda.
    Comprimido,
}

impl Arreglo {
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Video => t!("Arreglarlo"),
            Self::Comprimido => t!("Sacar lo que se pueda"),
        }
    }
}

/// Lo que se ha visto de todos.
#[derive(Debug, Default)]
pub struct Informe {
    /// Cómo se nombran juntos.
    cual: String,
    bien: usize,
    sin_saber: usize,
    rotos: Vec<Roto>,
}

/// Si se deja a medias, para también lo que esté leyendo.
struct AlSoltar(Arc<AtomicBool>);

impl Drop for AlSoltar {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Los lee enteros, de uno en uno. Se ve por dónde va y se puede parar, como al convertir.
pub(super) fn mirar(s: &mut State, ids: &[i64]) {
    if !acciones::hay_sitio_para_convertir(s) {
        return;
    }
    let cual = acciones::de_cuales(s, ids);
    let suyos: Vec<Roto> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| Roto {
            ruta: f.e.ruta.clone(),
            cual: acciones::nombrado(f),
            que_le_pasa: String::new(),
            arreglo: if matches!(f.l.clase, Clase::Peliculas | Clase::Series | Clase::Videos) {
                Some(Arreglo::Video)
            } else {
                es_comprimido(&f.e.ruta).then_some(Arreglo::Comprimido)
            },
        })
        .collect();
    let titulo = tf!("Comprobar {cual}");
    let componentes = s.entorno.componentes().cloned();
    let buzon = s.entorno.buzon();
    let tarea = s.entorno.lanzar_cortable(async move {
        let parar = Arc::new(AtomicBool::new(false));
        let _al_soltar = AlSoltar(Arc::clone(&parar));
        let mut informe = Informe {
            cual,
            ..Informe::default()
        };
        let cuantos = suyos.len().max(1) as f32;
        for (i, uno) in suyos.into_iter().enumerate() {
            let avisa = buzon.clone();
            let avance = move |parte: f32| {
                let parte = (i as f32 + parte) / cuantos;
                avisa.enviar(Evento::Biblioteca(Noticia::Convertido(parte)));
            };
            match enteros::mirar(&uno.ruta, componentes.as_ref(), &parar, &avance).await {
                Visto::Bien => informe.bien += 1,
                Visto::NoSeSabe => informe.sin_saber += 1,
                Visto::Roto(que_le_pasa) => informe.rotos.push(Roto { que_le_pasa, ..uno }),
            }
            avance(1.0);
        }
        buzon.enviar(Evento::Biblioteca(Noticia::Enteros(informe)));
    });
    s.biblioteca.convirtiendo = Some(Convirtiendo {
        titulo,
        parte: None,
        tarea,
    });
}

pub(super) fn recibir(s: &mut State, informe: Informe) {
    // Si ya no consta, se paró cuando acababa.
    if s.biblioteca.convirtiendo.take().is_none() {
        return;
    }
    s.biblioteca.ultimo = Some(informe.rotos.is_empty());
    let sin_saber = match informe.sin_saber {
        0 => String::new(),
        1 => t!("De uno no se puede saber").to_owned(),
        n => tf!("De {} no se puede saber", formato::cantidad(n as u64)),
    };
    match (informe.rotos.len(), informe.bien) {
        (0, 0) => s.avisar_de(
            Tono::Ojo,
            t!("No se ha podido saber si está entero"),
            &informe.cual,
        ),
        (0, 1) if informe.sin_saber == 0 => s.avisar_de(
            Tono::Bien,
            t!("Leído de principio a fin: no tiene nada roto"),
            &informe.cual,
        ),
        (0, n) => s.avisar_de(
            Tono::Bien,
            tf!(
                "Nada roto en {} archivos leídos de principio a fin",
                formato::cantidad(n as u64)
            ),
            &sin_saber,
        ),
        // Con otro cuadro delante no se le quita a la persona lo que esté haciendo.
        _ if s.dialogo.is_some() => {
            let mal = informe.rotos.iter().map(|r| r.cual.as_str());
            let mal = mal.collect::<Vec<_>>().join(", ");
            s.avisar(
                Tono::Mal(Sujeto::llamado(&mal)),
                t!("No está entero: compruébalo otra vez para ver qué le pasa"),
            );
        }
        _ => s.abrir(Dialogo::Biblioteca(Cuadro::Rotos {
            rotos: informe.rotos,
            bien: informe.bien,
            sin_saber,
        })),
    }
}

/// Hace lo que se pueda por uno. La copia queda a su lado y el original no se toca.
pub fn arreglar(s: &mut State, i: usize) {
    let Some(Dialogo::Biblioteca(Cuadro::Rotos { rotos, .. })) = &s.dialogo else {
        return;
    };
    let Some((roto, arreglo)) = rotos.get(i).and_then(|r| Some((r.clone(), r.arreglo?))) else {
        return;
    };
    s.dialogo = None;
    match arreglo {
        Arreglo::Comprimido => acciones::descomprimir(s, roto.cual, roto.ruta, true),
        Arreglo::Video => {
            acciones::con_el_conversor(
                s,
                tf!("Arreglar {}", roto.cual),
                t!("Arreglado lo que se podía"),
                roto.ruta,
                |ruta, donde, componentes, avisar, avance| {
                    Box::pin(async move {
                        undaload_engines::remontar::arreglar(
                            &ruta,
                            &donde,
                            false,
                            componentes.as_ref(),
                            &avisar,
                            &avance,
                        )
                        .await
                        .map(|hecho| Some(hecho.into()))
                    })
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_marcha() -> State {
        let mut s = State::default();
        s.biblioteca.convirtiendo = Some(Convirtiendo {
            titulo: "Comprobar".into(),
            parte: None,
            tarea: s.entorno.lanzar_cortable(async {}),
        });
        s
    }

    fn roto() -> Roto {
        Roto {
            ruta: "/yo/a.zip".into(),
            cual: "«a»".into(),
            que_le_pasa: "le falta el final".into(),
            arreglo: Some(Arreglo::Comprimido),
        }
    }

    #[test]
    fn sin_nada_roto_se_dice_y_con_algo_se_ensena_que_le_pasa() {
        let mut s = en_marcha();
        recibir(
            &mut s,
            Informe {
                bien: 12,
                sin_saber: 3,
                ..Informe::default()
            },
        );
        let aviso = s.aviso.take().expect("se dice");
        assert!(aviso.texto.contains("12") && !aviso.tono.malo());

        let mut s = en_marcha();
        recibir(
            &mut s,
            Informe {
                rotos: vec![roto()],
                ..Informe::default()
            },
        );
        assert!(
            matches!(&s.dialogo, Some(Dialogo::Biblioteca(Cuadro::Rotos { rotos, .. })) if rotos.len() == 1)
        );
        // Parado antes de acabar, no dice nada.
        let mut s = State::default();
        recibir(&mut s, Informe::default());
        assert!(s.aviso.is_none());
    }

    /// De lo que no se ha podido saber no se dice que esté bien.
    #[test]
    fn lo_que_no_se_sabe_no_se_da_por_entero() {
        let mut s = en_marcha();
        recibir(
            &mut s,
            Informe {
                sin_saber: 1,
                ..Informe::default()
            },
        );
        assert_eq!(s.aviso.take().expect("se dice").tono, Tono::Ojo);
    }
}
