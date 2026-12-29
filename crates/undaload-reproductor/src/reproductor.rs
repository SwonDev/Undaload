//! El lado de la app: arranca el proceso, le habla y enseña lo que pinta.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::native_surface::macos::PixelBuffer;
use rune::{ColorInfo, NativeSurface, Waker};
use rune_objc::cf::CfRef;
use rune_objc::io_surface::IOSurface;
use undaload_engines::de_rato::{DeLaTarjeta, TOPE_DE_TODOS};
use undaload_engines::procesos::Testigo;
use undaload_sistema::caja::{Caja, Permisos};

use crate::auxiliar::{ARGUMENTO, LEE_DISCO, MUDO, MUESTRA, TARJETA};
use crate::cuadro::Cuadro;
use crate::luz::{self, Compartido, Contar, Fotograma};
use crate::mensajes::{Orden, Suceso};

/// Lo más grande que se enseña, como al pintar.
const LADO_MAXIMO: usize = 8192;
/// Lo más largo que se acepta de una vez: la lista de pistas de un archivo con cientos de ellas.
const LINEA_MAXIMA: u64 = 1024 * 1024;

/// Con qué se arranca el proceso del reproductor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lanzador {
    /// Quien carga la libmpv: `undaload_engines::quien_reproduce::programa`.
    pub programa: PathBuf,
    /// La libmpv que ha preparado la app.
    pub biblioteca: PathBuf,
    /// Sin salida de sonido, pida lo que pida quien lo use: las pruebas no suenan en el Mac de nadie.
    pub mudo: bool,
    /// Solo para sacar fotogramas sueltos: sin sonido y gastando lo mínimo.
    pub muestra: bool,
}

/// El detalle del sistema va al diario.
fn no_arranca(error: std::io::Error) -> String {
    format!(
        "no se pudo arrancar el reproductor: {}",
        undaload_engines::fallos::causa(&error)
    )
}

impl Lanzador {
    /// `disco`: lo único de la persona que puede leer. `tarjeta`: lo único en lo que puede escribir.
    fn orden(
        &self,
        puerto: Option<u16>,
        disco: Option<&Path>,
        tarjeta: Option<&DeLaTarjeta>,
    ) -> Result<Command, String> {
        let caja = Caja {
            programa: &self.programa,
            lee: self.biblioteca.parent(),
            escribe: tarjeta.map(DeLaTarjeta::ruta),
            puerto,
        };
        let mut orden = match disco {
            Some(disco) => caja.orden_con(&Permisos {
                lee: &[disco],
                ..Permisos::default()
            }),
            None => caja.orden(),
        }
        .map_err(|e| undaload_engines::fallos::en_frase(e.into()))?;
        orden
            .arg(ARGUMENTO)
            .arg(&self.biblioteca)
            .args(self.mudo.then_some(MUDO))
            .args(self.muestra.then_some(MUESTRA))
            .args(disco.map(|_| LEE_DISCO))
            .stderr(Stdio::null());
        if let Some(tarjeta) = tarjeta {
            orden.arg(TARJETA).arg(tarjeta.nombre());
        }
        Ok(orden)
    }
}

/// Un vídeo o un audio abiertos. Al soltarlo se acaba el proceso y con él su memoria gráfica.
pub struct Reproductor {
    proceso: Option<Child>,
    /// Acaba con él si la app muere de golpe. Suele cerrarse solo al quedarse sin quien le hable, pero atascado no.
    _testigo: Option<Testigo>,
    /// Mientras viva está su carpeta y se vigila lo que pesa. Se suelta cuando el proceso ya no está.
    tarjeta: Option<Sender<()>>,
    ordenes: Sender<Orden>,
    superficie: NativeSurface,
    /// Lo de la capa de un vídeo HDR, que lleva [`crate::LuzDelVideo`].
    compartido: Arc<Compartido>,
    contar: Contar,
    /// Número de la superficie que se está enseñando; cero si aún no hay ninguna.
    a_la_vista: Arc<AtomicU32>,
}

impl std::fmt::Debug for Reproductor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reproductor").finish_non_exhaustive()
    }
}

impl Reproductor {
    /// Arranca el proceso, que solo podrá conectarse a `puerto` de este Mac. `contar` recibe lo que
    /// pase, desde otro hilo; `despertar` pide pintar cuando hay imagen nueva.
    ///
    /// # Errors
    /// Si no se puede arrancar.
    pub fn arrancar(
        lanzador: &Lanzador,
        puerto: u16,
        contar: impl Fn(Suceso) + Send + Sync + 'static,
        despertar: Option<Waker>,
    ) -> Result<Self, String> {
        Self::con_disco(lanzador, puerto, None, contar, despertar)
    }

    /// Como [`Self::arrancar`], y además puede leer ese disco: una imagen o su carpeta. Nada más.
    ///
    /// # Errors
    /// Si no se puede arrancar.
    pub fn con_disco(
        lanzador: &Lanzador,
        puerto: u16,
        disco: Option<&Path>,
        contar: impl Fn(Suceso) + Send + Sync + 'static,
        despertar: Option<Waker>,
    ) -> Result<Self, String> {
        Self::para_ver(lanzador, puerto, (disco, false), contar, despertar)
    }

    /// Como [`Self::con_disco`], diciendo si puede ser un Dolby Vision perfil 5 o no se sabe: entonces tiene dónde guardar lo que macOS
    /// prepara para la tarjeta gráfica. Sin eso se ve igual, y lo prepara otra vez en cada salto.
    ///
    /// # Errors
    /// Si no se puede arrancar.
    pub fn para_ver(
        lanzador: &Lanzador,
        puerto: u16,
        (disco, dolby): (Option<&Path>, bool),
        contar: impl Fn(Suceso) + Send + Sync + 'static,
        despertar: Option<Waker>,
    ) -> Result<Self, String> {
        let tarjeta = (dolby && !lanzador.muestra)
            .then(|| DeLaTarjeta::nueva().ok())
            .flatten();
        let mut proceso = lanzador
            .orden(Some(puerto), disco, tarjeta.as_ref())?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(no_arranca)?;
        let (Some(entrada), Some(salida)) = (proceso.stdin.take(), proceso.stdout.take()) else {
            let _ = proceso.kill();
            return Err("el reproductor no se deja hablar".to_owned());
        };
        let superficie = NativeSurface::new();
        let compartido = Arc::<Compartido>::default();
        if let Some(despertar) = despertar {
            compartido.detras.set_waker(despertar.clone());
            superficie.set_waker(despertar);
        }
        let contar: Contar = Arc::new(contar);
        let (ordenes, pendientes) = channel();
        std::thread::spawn(move || hablar(entrada, &pendientes));
        let (pantalla, vuelta) = (superficie.clone(), ordenes.clone());
        let a_la_vista = Arc::<AtomicU32>::default();
        let (ultima, muestra) = (a_la_vista.clone(), lanzador.muestra);
        let (suyo, avisar) = (compartido.clone(), contar.clone());
        std::thread::spawn(move || {
            let contar = avisar;
            escuchar(salida, (&pantalla, &suyo), &vuelta, &ultima, &|suceso| {
                // Reproduciendo hay uno en cada fotograma, y a nadie le importa.
                if muestra || !matches!(suceso, Suceso::Cuadro(_)) {
                    contar(suceso);
                }
            });
            contar(Suceso::Muerto);
        });
        let testigo = Testigo::de(proceso.id(), false).ok();
        let tarjeta = tarjeta.map(|suya| {
            let (contar, tope) = (contar.clone(), (TOPE_DE_TODOS, Duration::from_secs(2)));
            que_no_llene_el_disco(suya, proceso.id(), tope, move || contar(Suceso::Llenaba))
        });
        Ok(Self {
            proceso: Some(proceso),
            _testigo: testigo,
            tarjeta,
            ordenes,
            superficie,
            compartido,
            contar,
            a_la_vista,
        })
    }

    /// Da una orden. Si el proceso ya no está se pierde, y [`Suceso::Muerto`] lo cuenta.
    pub fn ordenar(&self, orden: Orden) {
        let _ = self.ordenes.send(orden);
    }

    /// Cambia a quién se despierta cuando hay imagen nueva: a la ventana que la enseña.
    pub fn despertar_a(&self, despertar: Waker) {
        self.compartido.detras.set_waker(despertar.clone());
        self.superficie.set_waker(despertar);
    }

    /// El fotograma que se está viendo, para guardarlo. Se lee después, fuera del hilo de la interfaz:
    /// sigue siendo legible aunque el reproductor ya se haya cerrado.
    #[must_use]
    pub fn cuadro(&self) -> Option<Cuadro> {
        Cuadro::de(self.a_la_vista.load(Ordering::Acquire))
    }

    /// Donde se ve la imagen. Si hay [`crate::LuzDelVideo::capa`], lo que se ve está en ella y esto se queda como estaba.
    #[must_use]
    pub fn superficie(&self) -> &NativeSurface {
        &self.superficie
    }

    pub(crate) fn compartido(&self) -> &Arc<Compartido> {
        &self.compartido
    }

    pub(crate) fn contar(&self) -> &Contar {
        &self.contar
    }
}

impl Drop for Reproductor {
    fn drop(&mut self) {
        if let Some(mut proceso) = self.proceso.take() {
            // No guarda nada: se corta en seco y el sonido calla al momento.
            let _ = proceso.kill();
            let tarjeta = self.tarjeta.take();
            std::thread::spawn(move || {
                let _ = proceso.wait();
                drop(tarjeta);
            });
        }
        self.superficie.clear();
    }
}

/// Un vídeo hecho a mala idea podría dedicarse a escribir. Se mira `cada` poco lo que pesa su carpeta y, si pasa del tope, se
/// avisa y se acaba con él. Dura lo que se tenga lo que devuelve: al soltarlo se deja de mirar y se borra.
fn que_no_llene_el_disco(
    tarjeta: DeLaTarjeta,
    proceso: u32,
    (tope, cada): (u64, Duration),
    avisar: impl FnOnce() + Send + 'static,
) -> Sender<()> {
    let (mientras, acaba) = channel();
    std::thread::spawn(move || {
        while acaba.recv_timeout(cada) == Err(RecvTimeoutError::Timeout) {
            if tarjeta.pesa() <= tope {
                continue;
            }
            // Antes de acabar con él: si no, llegaría primero que se ha cerrado, y sin saber por qué.
            avisar();
            let _ = Command::new("/bin/kill")
                .args(["-KILL", &proceso.to_string()])
                .status();
            let _ = acaba.recv();
            break;
        }
    });
    mientras
}

fn hablar(mut entrada: ChildStdin, ordenes: &std::sync::mpsc::Receiver<Orden>) {
    for orden in ordenes {
        let Ok(mut linea) = serde_json::to_vec(&orden) else {
            continue;
        };
        linea.push(b'\n');
        if entrada.write_all(&linea).is_err() {
            return;
        }
    }
}

/// Lo que llega del proceso encerrado no se da por bueno: la tarjeta gráfica va a leerlo con estas medidas.
fn se_puede_leer(s: &IOSurface) -> bool {
    let punto = if s.pixel_format() == luz::AMPLIA {
        8
    } else {
        4
    };
    let (ancho, alto, fila) = (s.width(), s.height(), s.bytes_per_row());
    (1..=LADO_MAXIMO).contains(&ancho)
        && (1..=LADO_MAXIMO).contains(&alto)
        && s.bytes_per_element() == punto
        && fila >= ancho * punto
        && s.alloc_size() >= fila * alto
}

fn escuchar(
    salida: ChildStdout,
    (pantalla, compartido): (&NativeSurface, &Compartido),
    vuelta: &Sender<Orden>,
    a_la_vista: &AtomicU32,
    contar: &impl Fn(Suceso),
) {
    let mut lector = BufReader::new(salida);
    let mut superficies: HashMap<u32, CfRef<IOSurface>> = HashMap::new();
    let mut numero_de_cuadro = 0;
    let mut linea = Vec::new();
    loop {
        linea.clear();
        match (&mut lector)
            .take(LINEA_MAXIMA)
            .read_until(b'\n', &mut linea)
        {
            Ok(n) if n > 0 && linea.ends_with(b"\n") => {}
            _ => return,
        }
        let Ok(suceso) = serde_json::from_slice(&linea) else {
            continue;
        };
        match suceso {
            Suceso::Superficies(numeros) => {
                superficies = numeros
                    .into_iter()
                    .take(8)
                    .filter_map(|n| Some((n, IOSurface::lookup(n)?)))
                    .filter(|(_, s)| se_puede_leer(s))
                    .collect();
            }
            Suceso::Cuadro(n) => {
                let Some(superficie) = superficies.get(&n) else {
                    contar(Suceso::Fallo("no llega la imagen".to_owned()));
                    return;
                };
                let vuelta = vuelta.clone();
                numero_de_cuadro += 1;
                let amplio = superficie.pixel_format() == luz::AMPLIA;
                let color = if amplio {
                    luz::color()
                } else {
                    ColorInfo::default()
                };
                let puesto = PixelBuffer::from_io_surface(superficie, color)
                    .map(|b| {
                        b.on_release(move || {
                            let _ = vuelta.send(Orden::Libre(n));
                        })
                    })
                    .and_then(|b| {
                        if !amplio {
                            return pantalla.push(b, numero_de_cuadro);
                        }
                        if let Some(nucleo) = compartido.nucleo() {
                            nucleo.poner(Fotograma::nuevo(superficie.clone(), b.clone()));
                        }
                        compartido.detras.push(b, numero_de_cuadro)
                    });
                if let Err(motivo) = puesto {
                    contar(Suceso::Fallo(motivo));
                    return;
                }
                a_la_vista.store(n, Ordering::Release);
                // Vuelve a verse en la de siempre: la capa ya sobra.
                if !amplio
                    && compartido
                        .nucleo()
                        .is_some_and(|n| n.retirar(&compartido.en_la_capa))
                {
                    contar(Suceso::EnSuLuz(false));
                }
                contar(Suceso::Cuadro(n));
            }
            otro => contar(otro),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lienzo::{Formato, superficie};

    /// Uno que no hace nada, con su carpeta vigilada: él, dónde está, lo que la mantiene, y lo que avisa. Cuando se deja de
    /// vigilar, de ahí ya no llega nada.
    fn vigilado(cada: Duration) -> (Child, PathBuf, Sender<()>, std::sync::mpsc::Receiver<()>) {
        let tarjeta = DeLaTarjeta::nueva().expect("se crea");
        let ruta = tarjeta.ruta().to_owned();
        let quieto = Command::new("/bin/sleep").arg("60").spawn();
        let quieto = quieto.expect("arranca");
        let (avisa, avisos) = channel();
        let mientras = que_no_llene_el_disco(tarjeta, quieto.id(), (1_000, cada), move || {
            let _ = avisa.send(());
        });
        (quieto, ruta, mientras, avisos)
    }

    fn se_va(ruta: &Path) -> bool {
        (0..400).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            !ruta.exists()
        })
    }

    #[test]
    fn el_que_llena_el_disco_se_cierra_y_avisa_una_vez() {
        use std::os::unix::process::ExitStatusExt as _;
        let (mut el, ruta, mientras, avisos) = vigilado(Duration::from_millis(20));
        std::fs::write(ruta.join("poco"), [0; 900]).expect("escribe");
        let espera = avisos.recv_timeout(Duration::from_millis(500));
        assert_eq!(espera, Err(RecvTimeoutError::Timeout), "cabe");
        assert!(el.try_wait().expect("se sabe").is_none(), "y sigue");
        std::fs::write(ruta.join("mucho"), [0; 200]).expect("escribe");
        let plazo = Duration::from_secs(20);
        assert_eq!(avisos.recv_timeout(plazo), Ok(()));
        assert_eq!(el.wait().expect("acaba").signal(), Some(9));
        assert!(ruta.exists(), "hasta que se suelte");
        drop(mientras);
        let otro = avisos.recv_timeout(plazo);
        assert_eq!(otro, Err(RecvTimeoutError::Disconnected), "ni otra vez");
        assert!(se_va(&ruta));
    }

    #[test]
    fn al_cerrar_se_deja_de_mirar_y_se_borra_en_el_acto() {
        // Si esperase a la mirada siguiente, tardaría una hora.
        let (mut el, ruta, mientras, avisos) = vigilado(Duration::from_secs(3_600));
        std::fs::write(ruta.join("mucho"), [0; 2_000]).expect("escribe");
        el.kill().and_then(|()| el.wait()).expect("se cierra");
        drop(mientras);
        let fin = avisos.recv_timeout(Duration::from_secs(20));
        assert_eq!(fin, Err(RecvTimeoutError::Disconnected));
        assert!(se_va(&ruta));
    }

    #[test]
    fn solo_se_leen_superficies_como_las_que_se_piden() {
        for formato in [Formato::DeSiempre, Formato::Amplio] {
            let buena = superficie(64, 32, formato).expect("memoria gráfica");
            assert!(se_puede_leer(&buena), "{formato:?}");
        }
        let enorme = superficie(9000, 2, Formato::DeSiempre).expect("memoria gráfica");
        assert!(!se_puede_leer(&enorme));
    }
}
