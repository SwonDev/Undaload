//! Acabar con lo que ha lanzado la app cuando se cierra, menos con quien tiene que seguir.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::ajeno::los_que_siguen;

/// Cuándo empezó el proceso que lleva ese número, en microsegundos desde 1970. Nada si no hay ninguno, o es de otra persona.
///
/// Un número a secas no dice quién es: al acabar uno, macOS se lo da a otro, y tras reiniciar se reparten desde el principio. El
/// número y cuándo empezó, sí.
#[must_use]
pub fn empezo(pid: u32) -> Option<u64> {
    let dicho = lo_que_dice(pid)?;
    Some(dicho.pbi_start_tvsec * 1_000_000 + dicho.pbi_start_tvusec)
}

/// Quién lanzó el proceso que lleva ese número. Si ya ha acabado, es el 1.
#[must_use]
pub fn padre_de(pid: u32) -> Option<u32> {
    Some(lo_que_dice(pid)?.pbi_ppid)
}

fn lo_que_dice(pid: u32) -> Option<libc::proc_bsdinfo> {
    let pid = i32::try_from(pid).ok().filter(|p| *p > 0)?;
    let mide = size_of::<libc::proc_bsdinfo>();
    // SAFETY: son números y textos fijos: a cero valen.
    let mut dicho: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: escribe como mucho lo que mide, y devuelve cuánto.
    let escrito = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut dicho).cast(),
            i32::try_from(mide).ok()?,
        )
    };
    let entero = usize::try_from(escrito).is_ok_and(|e| e == mide);
    entero.then_some(dicho)
}

/// Con qué orden se lanzó el proceso que lleva ese número. Es para reconocer a los de la app: no se escribe en ningún sitio.
#[must_use]
pub fn orden_de(pid: u32) -> Option<String> {
    let salida = Command::new("/bin/ps")
        .args(["-ww", "-o", "command=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let dicho = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    (salida.status.success() && !dicho.is_empty()).then_some(dicho)
}

/// Los procesos vivos y de quién es cada uno.
fn todos() -> HashMap<u32, u32> {
    let Ok(salida) = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,stat="])
        .output()
    else {
        return HashMap::new();
    };
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter_map(|l| {
            let mut partes = l.split_whitespace();
            let (pid, padre) = (partes.next()?.parse().ok()?, partes.next()?.parse().ok()?);
            // Un zombi, o uno al que el sistema está recogiendo la memoria, ya ha terminado.
            (!partes.next()?.contains(['Z', 'E'])).then_some((pid, padre))
        })
        .collect()
}

/// Los de `raiz` y los de ellos, menos los que `siguen` y lo que lancen esos.
fn de_quien(procesos: &HashMap<u32, u32>, raiz: u32, siguen: &BTreeSet<u32>) -> HashSet<u32> {
    let mut suyos = HashSet::new();
    let mut nuevos = vec![raiz];
    while let Some(padre) = nuevos.pop() {
        for (&pid, _) in procesos.iter().filter(|(_, p)| **p == padre) {
            if !siguen.contains(&pid) && suyos.insert(pid) {
                nuevos.push(pid);
            }
        }
    }
    suyos
}

/// Los procesos que ha lanzado `raiz` y los que han lanzado ellos, menos [`los_que_siguen`].
#[must_use]
pub fn descendientes(raiz: u32) -> HashSet<u32> {
    let hay = todos();
    // Después de mirar: uno que estuviera naciendo ya se ha apuntado.
    de_quien(&hay, raiz, &los_que_siguen())
}

/// Espera a que terminen los de `apuntados` y los que `raiz` haya lanzado después; al cumplirse
/// `plazo` mata a los que queden, menos a [`los_que_siguen`]. Dice a cuántos.
pub fn acabar_con(raiz: u32, mut apuntados: HashSet<u32>, plazo: Duration) -> usize {
    let limite = Instant::now() + plazo;
    loop {
        let ahora = todos();
        let siguen = los_que_siguen();
        apuntados.extend(de_quien(&ahora, raiz, &siguen));
        // El `ps` de esta misma mirada ya no está.
        apuntados.retain(|pid| !siguen.contains(pid) && ahora.contains_key(pid) && vive(*pid));
        if apuntados.is_empty() {
            return 0;
        }
        if Instant::now() >= limite {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let numeros = apuntados.iter().map(u32::to_string);
    let _ = Command::new("/bin/kill")
        .arg("-KILL")
        .args(numeros)
        .stderr(Stdio::null())
        .status();
    apuntados.len()
}

fn vive(pid: u32) -> bool {
    // SAFETY: la señal cero no llega a nadie: solo pregunta si el proceso existe.
    pid.try_into()
        .is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esperar(que: &str, mut listo: impl FnMut() -> bool) {
        let limite = Instant::now() + Duration::from_secs(5);
        while !listo() {
            assert!(Instant::now() < limite, "no llega: {que}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// El mismo número con otro dueño no es el mismo proceso.
    #[test]
    fn de_un_proceso_se_sabe_cuando_empezo() {
        let yo = std::process::id();
        let mio = empezo(yo).expect("este");
        assert_eq!(empezo(yo), Some(mio), "no cambia");
        let mut otro = Command::new("/bin/sh")
            .args(["-c", "sleep 30; :", "sh", "--soy-yo"])
            .spawn()
            .expect("arranca");
        let suyo = empezo(otro.id()).expect("vive");
        assert!(suyo > mio);
        assert!(orden_de(otro.id()).is_some_and(|o| o.ends_with(" --soy-yo")));
        otro.kill().expect("matar");
        otro.wait().expect("fin");
        assert_eq!((empezo(otro.id()), orden_de(otro.id())), (None, None));
        assert_eq!(empezo(0), None);
    }

    #[test]
    fn los_nietos_tambien_cuentan() {
        let procesos = HashMap::from([(2, 1), (10, 2), (11, 10), (12, 11), (20, 1), (21, 20)]);
        let nadie = BTreeSet::new();
        assert_eq!(de_quien(&procesos, 10, &nadie), HashSet::from([11, 12]));
        assert_eq!(de_quien(&procesos, 2, &nadie), HashSet::from([10, 11, 12]));
        assert!(de_quien(&procesos, 12, &nadie).is_empty());
        // Ni el que sigue ni lo que haya lanzado; los de al lado, sí.
        assert_eq!(
            de_quien(&procesos, 1, &BTreeSet::from([10])),
            HashSet::from([2, 20, 21])
        );
    }

    #[test]
    fn a_quien_no_se_va_a_tiempo_se_le_mata_con_los_suyos() {
        // No hace caso a TERM y tiene un hijo.
        let mut terco = Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; /bin/sleep 60 & wait; wait"])
            .spawn()
            .expect("sh");
        let raiz = terco.id();
        esperar("el nieto", || !descendientes(raiz).is_empty());
        let mut suyos = descendientes(raiz);
        suyos.insert(raiz);
        assert_eq!(acabar_con(raiz, suyos.clone(), Duration::ZERO), 2);
        terco.wait().expect("fin");
        esperar("que no quede nadie", || !suyos.iter().any(|p| vive(*p)));
        assert_eq!(acabar_con(raiz, suyos, Duration::from_secs(1)), 0);
    }

    /// Al cerrar la app muere todo lo suyo menos quien pone la versión nueva, se lanzara antes o mientras se cierra.
    #[test]
    fn el_cierre_respeta_solo_a_quien_tiene_que_seguir() {
        let nada = std::fs::File::options()
            .write(true)
            .open("/dev/null")
            .expect("nada");
        let sh = std::path::Path::new("/bin/sh");
        let lanzar = || {
            let que = ["-c".into(), "/bin/sleep 60 & wait".into()];
            crate::ajeno::Ajeno::nuevo(sh, &que, &[], &nada)
        };
        let yo = std::process::id();
        let mut otro = lanzar().expect("arranca");
        let mut sigue = crate::ajeno::que_siga(lanzar).expect("arranca");
        let numero = |a: &crate::ajeno::Ajeno| u32::try_from(a.grupo()).expect("número");
        esperar("sus hijos", || {
            todos()
                .values()
                .filter(|p| [numero(&otro), numero(&sigue)].contains(p))
                .count()
                == 2
        });
        // De este proceso cuelgan los de otras pruebas: aquí se miran solo estos.
        let suyos = descendientes(yo);
        assert!(suyos.contains(&numero(&otro)) && !suyos.contains(&numero(&sigue)));
        // Aunque alguien lo hubiera contado entre los que se van.
        let apuntados = HashSet::from([numero(&otro), numero(&sigue)]);
        acabar_con(numero(&otro), apuntados, Duration::ZERO);
        esperar("el que se va", || otro.salio().is_some());
        assert!(
            sigue.salio().is_none() && sigue.vive(),
            "ha caído con los demás"
        );
        sigue.parar(Duration::ZERO);
    }
}
