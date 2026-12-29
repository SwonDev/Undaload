//! Quién atiende en un puerto de este Mac. Un puerto se elige libre y se le dice a un programa, que tarda
//! en ocuparlo: mientras, puede quedárselo otro y contestar en su lugar.

use std::collections::HashMap;
use std::process::{Command, Stdio};

/// Quién atiende.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Atiende {
    /// Nadie todavía.
    Nadie,
    /// El proceso por el que se pregunta o uno que ha lanzado él, y ningún otro.
    Suyo,
    /// Otro programa, o no se ha podido saber.
    Otro,
}

/// Quién atiende en `puerto`, por TCP: `padre` y lo que haya lanzado, o cualquier otro. Bloquea unas
/// decenas de milisegundos.
#[must_use]
pub fn quien_atiende(puerto: u16, padre: u32) -> Atiende {
    let Some(lista) = salida(
        "/usr/sbin/lsof",
        &["-nP", &format!("-iTCP:{puerto}"), "-sTCP:LISTEN", "-Fp"],
    ) else {
        return Atiende::Otro;
    };
    let quienes: Vec<u32> = lista
        .lines()
        .filter_map(|l| l.strip_prefix('p')?.parse().ok())
        .collect();
    if quienes.is_empty() {
        return Atiende::Nadie;
    }
    let Some(padres) = padres() else {
        return Atiende::Otro;
    };
    if quienes.iter().all(|q| desciende(*q, padre, &padres)) {
        Atiende::Suyo
    } else {
        Atiende::Otro
    }
}

/// Lo que lleva un puerto de este Mac a otro. `sshd` también: es quien atiende cuando el túnel se abre desde el otro lado.
const TUNELES: [&str; 14] = [
    "ssh",
    "autossh",
    "mosh",
    "tailscale",
    "cloudflared",
    "ngrok",
    "frpc",
    "frps",
    "chisel",
    "bore",
    "socat",
    "gost",
    "rathole",
    "kubectl",
];

/// ¿Atiende en ese puerto un programa de este Mac? No si es la punta de un túnel: lo que contesta está en otro. Tampoco si no se sabe quién
/// es. Bloquea unas decenas de milisegundos.
#[must_use]
pub fn es_de_este_mac(puerto: u16) -> bool {
    let lista = salida(
        "/usr/sbin/lsof",
        &[
            "-nP",
            &format!("-iTCP:{puerto}"),
            "-sTCP:LISTEN",
            "-Fc",
            "+c0",
        ],
    );
    lista.is_some_and(|l| son_de_aqui(&l))
}

fn son_de_aqui(lista: &str) -> bool {
    let mut quienes = lista
        .lines()
        .filter_map(|l| l.strip_prefix('c'))
        .map(str::to_lowercase)
        .peekable();
    quienes.peek().is_some() && quienes.all(|q| !TUNELES.iter().any(|t| q.starts_with(t)))
}

/// Qué proceso tiene el puerto `suyo` y habla por él, en este Mac, con el `nuestro`. Bloquea unas decenas de
/// milisegundos.
#[must_use]
pub fn quien_llama(suyo: u16, nuestro: u16) -> Option<u32> {
    let lista = salida(
        "/usr/sbin/lsof",
        &["-nP", &format!("-iTCP@127.0.0.1:{suyo}"), "-Fpn"],
    )?;
    let conexion = format!("n127.0.0.1:{suyo}->127.0.0.1:{nuestro}");
    let mut proceso: Option<u32> = None;
    let mut quienes = Vec::new();
    for l in lista.lines() {
        if let Some(p) = l.strip_prefix('p') {
            proceso = p.parse().ok();
        } else if l == conexion {
            quienes.extend(proceso);
        }
    }
    quienes.dedup();
    // Un descriptor compartido entre dos procesos no dice cuál de los dos habla.
    match quienes[..] {
        [uno] => Some(uno),
        _ => None,
    }
}

/// ¿Lo ha lanzado ese proceso, o alguno que lanzó él? Bloquea unas decenas de milisegundos.
#[must_use]
pub fn es_descendiente(quien: u32, de: u32) -> bool {
    padres().is_some_and(|padres| desciende(quien, de, &padres))
}

/// Quién ha lanzado a cada proceso de este Mac.
fn padres() -> Option<HashMap<u32, u32>> {
    let procesos = salida("/bin/ps", &["-axo", "pid=,ppid="])?;
    let par = |l: &str| {
        let mut n = l.split_whitespace();
        Some((n.next()?.parse().ok()?, n.next()?.parse().ok()?))
    };
    Some(procesos.lines().filter_map(par).collect())
}

fn desciende(mut quien: u32, de: u32, padres: &HashMap<u32, u32>) -> bool {
    // El tope es por si la lista, que se lee con el Mac en marcha, diera una vuelta.
    for _ in 0..64 {
        if quien == de {
            return true;
        }
        match padres.get(&quien) {
            Some(padre) if *padre > 1 => quien = *padre,
            _ => return false,
        }
    }
    false
}

/// Lo que imprime una herramienta del sistema. `lsof` acaba en error cuando no encuentra nada.
fn salida(programa: &str, argumentos: &[&str]) -> Option<String> {
    let salida = Command::new(programa)
        .args(argumentos)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&salida.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn se_distingue_lo_propio_de_lo_ajeno() {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = escucha.local_addr().expect("puerto").port();
        let yo = std::process::id();
        assert_eq!(quien_atiende(puerto, yo), Atiende::Suyo);
        let mut hijo = Command::new("/bin/sleep").arg("30").spawn().expect("hijo");
        assert_eq!(quien_atiende(puerto, hijo.id()), Atiende::Otro);
        drop(escucha);
        assert_eq!(quien_atiende(puerto, yo), Atiende::Nadie);
        hijo.kill().expect("se cierra");
        hijo.wait().expect("acaba");
    }

    /// En el MacBook de la persona, 127.0.0.1:18790 es su Mac Studio: lo atiende `sshd-session`.
    #[test]
    fn la_punta_de_un_tunel_no_es_de_este_mac() {
        assert!(son_de_aqui("p1\ncollama\nf3\n"));
        for tunel in ["sshd-session", "ssh", "Tailscale", "cloudflared"] {
            assert!(!son_de_aqui(&format!("p34386\nc{tunel}\nf12\n")), "{tunel}");
        }
        assert!(
            !son_de_aqui("p1\ncollama\nf3\np2\ncssh\nf4\n"),
            "por si acaso"
        );
        assert!(!son_de_aqui(""));
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let puerto = escucha.local_addr().expect("puerto").port();
        assert!(es_de_este_mac(puerto));
        drop(escucha);
        assert!(!es_de_este_mac(puerto));
    }

    #[test]
    fn se_sabe_quien_esta_al_otro_lado() {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
        let nuestro = escucha.local_addr().expect("puerto").port();
        let mut otro = Command::new("/usr/bin/nc")
            .args(["127.0.0.1", &nuestro.to_string()])
            .stdin(Stdio::piped())
            .spawn()
            .expect("arranca");
        let (_abierta, suyo) = escucha.accept().expect("llama");
        assert_eq!(quien_llama(suyo.port(), nuestro), Some(otro.id()));
        assert_eq!(quien_llama(suyo.port(), 1), None);
        otro.kill().expect("se cierra");
        otro.wait().expect("acaba");
    }

    #[test]
    fn un_nieto_es_de_la_familia_y_un_huerfano_no() {
        let padres = HashMap::from([(10, 1), (20, 10), (30, 20), (40, 1)]);
        assert!(desciende(30, 10, &padres) && desciende(10, 10, &padres));
        assert!(!desciende(40, 10, &padres) && !desciende(99, 10, &padres));
    }
}
