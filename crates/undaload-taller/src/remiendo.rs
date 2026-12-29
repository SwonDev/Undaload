//! Arreglar archivos con sus PAR2. Es el mismo programa arrancado con otro argumento, encerrado en una carpeta
//! con copias: lo que diga un PAR2 preparado para hacer daño no sale de ahí.

use std::io::Read as _;
use std::path::{Component, Path};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use undaload_sistema::caja::{Caja, Permisos};

use crate::mensajes::Fallo;
use crate::taller::{Lanzador, Limites, ocupa};

/// Argumento con el que se arranca. Detrás van la carpeta y uno de los PAR2.
pub(crate) const ARGUMENTO: &str = "--remendar";
/// Lo más que se lee de lo que contesta.
const RESPUESTA: u64 = 4 << 20;

/// Cómo ha ido.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Remiendo {
    /// Estaba todo bien.
    NoHaciaFalta,
    /// Ya están bien estos, que estaban dañados o faltaban.
    Arreglados(Vec<String>),
    /// Hay más roto de lo que se puede rehacer: hacen falta estos bloques y hay estos.
    NoLlega { hacen_falta: u32, hay: u32 },
    /// Los PAR2 no se entienden o son de otra cosa.
    NoVale,
}

/// Lo que hace el proceso encerrado.
pub(crate) fn atender(mut argumentos: impl Iterator<Item = String>) -> Option<i32> {
    let (carpeta, par2) = (argumentos.next()?, argumentos.next()?);
    let fin = hacer(Path::new(&carpeta), &par2);
    let texto = serde_json::to_string(&fin).ok()?;
    println!("{texto}");
    Some(0)
}

fn hacer(carpeta: &Path, par2: &str) -> Remiendo {
    let Ok(suyos) = rust_par2::parse(&carpeta.join(par2)) else {
        return Remiendo::NoVale;
    };
    // Un nombre con carpetas querría escribir en otro sitio. La caja tampoco le deja.
    let llano = |n: &str| {
        let mut partes = Path::new(n).components();
        matches!(
            (partes.next(), partes.next()),
            (Some(Component::Normal(_)), None)
        )
    };
    if suyos.files.is_empty() || !suyos.files.values().all(|f| llano(&f.filename)) {
        return Remiendo::NoVale;
    }
    let visto = rust_par2::verify(&suyos, carpeta);
    if visto.all_correct() {
        return Remiendo::NoHaciaFalta;
    }
    let rotos = visto
        .damaged
        .iter()
        .map(|d| &d.filename)
        .chain(visto.missing.iter().map(|m| &m.filename))
        .cloned()
        .collect();
    match rust_par2::repair_from_verify(&suyos, carpeta, &visto) {
        Ok(fin) if fin.success => Remiendo::Arreglados(rotos),
        Err(rust_par2::RepairError::InsufficientRecovery { needed, available }) => {
            Remiendo::NoLlega {
                hacen_falta: needed,
                hay: available,
            }
        }
        Ok(_) | Err(_) => Remiendo::NoVale,
    }
}

/// Comprueba lo que hay en `carpeta` con `par2`, que está en ella, y arregla ahí mismo lo que esté dañado o
/// falte. `sigue` se mira a menudo: si dice que no, se para.
///
/// # Errors
/// Si no arranca, tarda demasiado, gasta demasiada memoria o se para. Lo que quede en la carpeta no vale.
pub fn remendar(
    lanzador: &Lanzador,
    carpeta: &Path,
    par2: &str,
    limites: Limites,
    sigue: &dyn Fn() -> bool,
) -> Result<Remiendo, Fallo> {
    let no_arranca = |e: std::io::Error| Fallo::SinTaller(e.to_string());
    let carpeta = carpeta.canonicalize().map_err(no_arranca)?;
    let mut proceso = Caja {
        programa: &lanzador.programa,
        lee: None,
        escribe: Some(&carpeta),
        puerto: None,
    }
    .orden_con(&Permisos::default())
    .map_err(no_arranca)?
    .arg(ARGUMENTO)
    .arg(&carpeta)
    .arg(par2)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .map_err(no_arranca)?;
    let hasta = Instant::now() + limites.plazo;
    let fin = loop {
        match proceso.try_wait() {
            Ok(Some(_)) => break Ok(()),
            Err(_) => break Err(Fallo::LoTumba),
            Ok(None) => {}
        }
        if !sigue() {
            break Err(Fallo::Cancelado);
        }
        if Instant::now() > hasta {
            break Err(Fallo::Tarda);
        }
        let gasta = libc::pid_t::try_from(proceso.id()).ok().and_then(ocupa);
        if gasta.is_some_and(|n| n > limites.memoria) {
            break Err(Fallo::Demasiado);
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    if let Err(no) = fin {
        let _ = proceso.kill();
        let _ = proceso.wait();
        return Err(no);
    }
    let mut dice = String::new();
    if let Some(salida) = proceso.stdout.take() {
        let _ = salida.take(RESPUESTA).read_to_string(&mut dice);
    }
    serde_json::from_str(&dice).map_err(|_| Fallo::LoTumba)
}
