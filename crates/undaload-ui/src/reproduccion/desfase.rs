//! El desfase entre el sonido y la imagen. Unos auriculares Bluetooth o una tele llegan tarde, y
//! siempre lo mismo: se ajusta una vez y se recuerda para esa salida.

use std::time::Instant;

use rune::{AudioDeviceEvent, AudioDeviceWatcher, list_audio_output_devices};
use undaload_reproductor::Orden;

use super::salidas::Leidas;
use crate::runtime::{Evento, preferir};
use crate::state::State;

/// Lo que mueve el sonido cada pulsación, en segundos.
pub const PASO_DESFASE: f64 = 0.05;
/// Lo mismo con Mayúsculas, para afinar.
pub(super) const PASO_FINO: f64 = 0.01;
/// Más no es un desfase: es otro archivo.
const MAX_DESFASE: f64 = 5.0;

/// Por dónde suena el Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Salida {
    /// Identificador que macOS le da siempre.
    pub id: String,
    /// Como la llama la persona.
    pub nombre: String,
}

/// Sigue por dónde suena mientras se ve algo. Al soltarlo, macOS deja de avisar.
#[derive(Debug, Default)]
pub struct Salidas {
    vigia: Option<AudioDeviceWatcher>,
    /// Ya se ha pedido: si macOS no lo deja, no se insiste.
    pedida: bool,
    /// Por la que suena ahora, si se sabe: la elegida o la del Mac.
    pub actual: Option<Salida>,
    /// Por la que sonaba hasta hace nada: al irse unos auriculares, macOS avisa primero de que suena por otra, y después
    /// de que ya no están.
    pub(super) reciente: Option<(String, Instant)>,
    /// Todas las que hay.
    pub todas: Vec<Salida>,
    /// La que usa macOS.
    pub(super) del_mac: Option<Salida>,
    /// Lo último que se le ha dicho al reproductor.
    pub(super) dicha: Option<Orden>,
}

/// Las que hay y la que macOS usa ahora. Puede esperar al servicio de sonido: fuera del hilo de la interfaz.
fn leer() -> Leidas {
    let mut leidas = Leidas::default();
    for d in list_audio_output_devices() {
        let salida = Salida {
            id: d.id,
            nombre: d.name,
        };
        if d.is_default {
            leidas.del_mac = Some(salida.clone());
        }
        leidas.todas.push(salida);
    }
    leidas
}

/// Empieza a seguir la salida, atiende sus cambios o la suelta si ya no se ve nada.
pub(super) fn vigilar_salida(s: &mut State) {
    if s.viendo.is_none() {
        s.salidas = Salidas::default();
        return;
    }
    // Las pruebas no tocan el sonido del Mac.
    if s.entorno.mudo {
        return;
    }
    let cambia = match &s.salidas.vigia {
        Some(vigia) => vigia.take_events().iter().any(|e| {
            matches!(
                e,
                AudioDeviceEvent::DefaultOutputChanged(_) | AudioDeviceEvent::OutputDevicesChanged
            )
        }),
        None => !s.salidas.pedida,
    };
    if !cambia {
        return;
    }
    if !std::mem::replace(&mut s.salidas.pedida, true)
        && let Some(despertar) = s.entorno.despertador()
    {
        s.salidas.vigia = AudioDeviceWatcher::open(despertar).ok();
    }
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        if let Ok(salida) = tokio::task::spawn_blocking(leer).await {
            buzon.enviar(Evento::Salida(salida));
        }
    });
}

/// Ahora suena por otro sitio: vale el desfase que se le puso a ese.
pub fn recibir_salida(s: &mut State, salida: Option<Salida>) {
    if s.viendo.is_none() || s.salidas.actual == salida {
        return;
    }
    let antes = desfase(s);
    let antes_por = std::mem::replace(&mut s.salidas.actual, salida);
    s.salidas.reciente = antes_por.map(|x| (x.id, Instant::now()));
    let ahora = desfase(s);
    if ahora != antes {
        super::otras::a_todas(s, &Orden::Desfase(ahora));
        if let Some(v) = &mut s.viendo {
            v.ordenar(Orden::Desfase(ahora));
        }
    }
}

/// Con qué se apunta la salida de ahora. Las que no se conocen comparten una.
fn clave(s: &State) -> &str {
    s.salidas.actual.as_ref().map_or("", |a| &a.id)
}

/// Segundos que se retrasa el sonido en la salida de ahora.
pub fn desfase(s: &State) -> f64 {
    let guardado = s.preferencias.desfases.get(clave(s)).copied();
    guardado
        .unwrap_or_default()
        .clamp(-MAX_DESFASE, MAX_DESFASE)
}

/// «−0,15 s»: lo que se retrasa el sonido, o se adelanta.
pub fn desfase_escrito(segundos: f64) -> String {
    let signo = match segundos {
        s if s > 0.0 => "+",
        s if s < 0.0 => "−",
        _ => return "0 s".to_owned(),
    };
    let cifras = undaload_idioma::con_su_coma(&format!("{:.2}", segundos.abs()));
    format!("{signo}{cifras} s")
}

/// Retrasa el sonido, o lo adelanta si `segundos` es negativo. Se recuerda con la salida.
pub fn mover_desfase(s: &mut State, segundos: f64) {
    // En la tele suena ella, y sin imagen no hay con qué cuadrarlo.
    if s.viendo
        .as_ref()
        .is_none_or(|v| v.en_la_tele() || !v.enviable())
    {
        return;
    }
    let destino = (desfase(s) + segundos).clamp(-MAX_DESFASE, MAX_DESFASE);
    // A centésimas justas, y sin un cero negativo.
    let destino = (destino * 100.0).round() / 100.0 + 0.0;
    let clave = clave(s).to_owned();
    preferir(s, |p| {
        if destino == 0.0 {
            p.desfases.remove(&clave);
        } else {
            p.desfases.insert(clave, destino);
        }
    });
    if let Some(v) = &mut s.viendo {
        v.ordenar(Orden::Desfase(destino));
        v.decir(tf!("Sonido: {}", desfase_escrito(destino)));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_reproductor::{Suceso, Tipo};

    use super::*;
    use crate::reproduccion::{Viendo, recibir_suceso};

    fn viendo() -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(600.0, 3_600.0, 0.5);
        v.pistas = vec![crate::escenas::pista(1, Tipo::Imagen, "", "", true)];
        s.viendo = Some(v);
        s
    }

    fn salida(id: &str) -> Option<Salida> {
        Some(Salida {
            id: id.into(),
            nombre: format!("Salida {id}"),
        })
    }

    #[test]
    fn cada_salida_recuerda_el_suyo_y_se_aplica_al_cambiar() {
        let mut s = viendo();
        recibir_salida(&mut s, salida("altavoces"));
        let ordenes = s.viendo.as_mut().expect("abierto").escuchar_ordenes();
        recibir_salida(&mut s, salida("auriculares"));
        assert_eq!(ordenes.borrow().as_slice(), [], "ninguna tiene desfase");
        for _ in 0..3 {
            mover_desfase(&mut s, -PASO_DESFASE);
        }
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Desfase(-0.15)));
        recibir_salida(&mut s, salida("altavoces"));
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Desfase(0.0)));
        recibir_salida(&mut s, salida("auriculares"));
        assert_eq!(ordenes.borrow().last(), Some(&Orden::Desfase(-0.15)));
        // Devuelto a cero no queda nada apuntado.
        for _ in 0..15 {
            mover_desfase(&mut s, PASO_FINO);
        }
        assert!(s.preferencias.desfases.is_empty());
    }

    #[test]
    fn un_video_nuevo_empieza_con_el_de_su_salida() {
        let mut s = viendo();
        recibir_salida(&mut s, salida("tele"));
        s.preferencias.desfases.insert("tele".into(), 0.2);
        let ordenes = s.viendo.as_mut().expect("abierto").escuchar_ordenes();
        recibir_suceso(&mut s, 7, Suceso::Listo);
        assert!(ordenes.borrow().contains(&Orden::Desfase(0.2)));
    }

    /// Con una sola pista de sonido también se llega al ajuste, y no cierra su lista.
    #[test]
    fn se_ajusta_con_el_video_delante() {
        use rune::Env;
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.update(|s, _| {
            s.foco = None;
            s.viendo = viendo().viendo;
            let v = s.viendo.as_mut().expect("abierto");
            v.pistas
                .push(crate::escenas::pista(1, Tipo::Audio, "", "", true));
        });
        rt.update(|s, _| {
            let v = s.viendo.as_mut().expect("abierto");
            v.lista = Some(crate::reproduccion::Lista::Audio);
        });
        for _ in 0..30 {
            rt.frame(0.03);
        }
        for clave in ["Desfase-menos", "Desfase-menos", "Desfase-mas"] {
            rt.click(clave);
            rt.frame(0.03);
        }
        assert_eq!(desfase(&rt.state), -0.05);
        let v = rt.state.viendo.as_ref().expect("abierto");
        assert_eq!(v.lista, Some(crate::reproduccion::Lista::Audio));
        assert_eq!(v.letrero(), Some("Sonido: −0,05 s"));
    }

    #[test]
    fn se_escribe_con_su_signo() {
        assert_eq!(desfase_escrito(-0.15), "−0,15 s");
        assert_eq!(desfase_escrito(0.05), "+0,05 s");
        assert_eq!(desfase_escrito(0.0), "0 s");
    }
}
