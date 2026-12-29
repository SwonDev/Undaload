//! Lo que encontró en la actualización la tercera lectura de fuera. Usan el banco de `de_una_a_otra.rs`.

use super::*;

fn senal(cual: &str, pid: u32) {
    let hecho = Command::new("/bin/kill")
        .args([cual, &pid.to_string()])
        .status();
    assert!(hecho.expect("kill").success(), "{cual}");
}

/// Los hijos de `padre`: su número, su estado y su orden.
fn hijos(padre: u32) -> Vec<(u32, String, String)> {
    let salida = Command::new("/bin/ps")
        .args(["-axww", "-o", "pid=,ppid=,stat=,command="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&salida.stdout)
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let (pid, suyo) = (p.next()?.parse().ok()?, p.next()?.parse::<u32>().ok()?);
            let estado = p.next()?.to_owned();
            (suyo == padre).then(|| (pid, estado, p.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

/// Nada más descargarla, `rune-update` lanzaba la nueva con `--stage-warm` para que macOS la fuera mirando. Lo hacía por su
/// cuenta, como hija de Undaload y con sus permisos, antes del ensayo y sin la copia aparte. Se para a Undaload mientras
/// `codesign` mira, se pone otra cosa en su sitio y se la deja seguir.
#[test]
fn grave_1_lo_que_se_calienta_tambien_es_lo_que_se_miro() {
    // Con el Mac cargado puede no verse mirar: entonces no se ha atacado nada, y se repite.
    let atacada = (0..8).any(cambiar_lo_recien_descargado);
    assert!(atacada, "no se la ha visto mirar");
}

/// Dice si ha llegado a tiempo.
fn cambiar_lo_recien_descargado(vez: u32) -> bool {
    let b = Banco::nuevo(&format!("tercera-calentar-{vez}"));
    let paquete = b.empaquetar("0.2.0", "bien", |app| {
        // Lo que pesa la de verdad: mirarla lleva un rato.
        fs::write(app.join("Contents/Resources/peso"), vec![7; 200 << 20]).expect("peso");
        firmar(app);
    });
    b.anunciar(&b.clave, "0.2.0", &paquete);
    let marca = b.raiz.join("ejecutado");
    let otro = b.raiz.join("obra/guion");
    let guion = format!(
        "#!/bin/sh\n/bin/echo \"$1 $PPID\" >> '{}'\n",
        marca.display()
    );
    fs::write(&otro, guion).expect("guion");
    permisos(&otro, 0o755);
    let mut vieja = b.abrir();
    let suyo = vieja.id();
    let decidida = || {
        ["Ensayando(", "Lista(", "Descartada(", "Fallo("]
            .iter()
            .any(|e| b.diario().contains(e))
    };
    let mirando = std::cell::RefCell::new(None);
    b.esperar("mira la firma de lo descargado", || {
        let mut hay = hijos(suyo).into_iter();
        *mirando.borrow_mut() = hay.find(|h| h.2.contains("codesign") && h.2.contains("--verify"));
        mirando.borrow().is_some() || decidida()
    });
    let Some((mira, _, orden)) = mirando.into_inner() else {
        let _ = vieja.kill();
        let _ = vieja.wait();
        return false;
    };
    senal("-STOP", suyo);
    b.esperar("acaba de mirar", || {
        !hijos(suyo)
            .iter()
            .any(|h| h.0 == mira && !h.1.contains('Z'))
    });
    let raiz = b.raiz.to_str().expect("ruta");
    let app = PathBuf::from(&orden[orden.rfind(raiz).expect("lo que mira")..]);
    if fs::rename(&otro, app.join("Contents/MacOS/prueba")).is_err() {
        // La señal ha llegado tarde: ya la había mirado y la ha llevado a su sitio.
        let _ = vieja.kill();
        let _ = vieja.wait();
        return false;
    }
    senal("-CONT", suyo);
    b.esperar("se decide", || {
        ["Lista(", "Descartada(", "Fallo("]
            .iter()
            .any(|e| b.diario().contains(e))
    });
    b.pedir("cerrar");
    b.acaba(&mut vieja);
    let dicho = fs::read_to_string(&marca);
    assert!(
        dicho.is_err(),
        "la {suyo} ha ejecutado lo de otro con {dicho:?}"
    );
    true
}

/// De descargarla a darla por buena, cerrando y reabriendo: solo se la lanza con las tres órdenes nuestras. Si `rune-update` o
/// lo que venga con él la lanza un día por su cuenta, para lo que sea, se ve aquí.
#[test]
fn grave_1_nadie_mas_lanza_la_nueva() {
    std::thread::scope(|s| {
        for como in ["cerrar", "instalar"] {
            s.spawn(move || {
                let b = Banco::nuevo(&format!("tercera-ordenes-{como}"));
                b.publicar("0.2.0", "bien");
                let mut vieja = b.abrir();
                b.espera(r#"Lista("0.2.0")"#);
                b.pedir(como);
                b.acaba(&mut vieja);
                b.esperar("el cambio", || b.version() == "0.2.0");
                let nueva = (como == "cerrar").then(|| b.abrir());
                b.asentada("0.2.0");
                b.cerrar();
                if let Some(mut nueva) = nueva {
                    b.acaba(&mut nueva);
                }
                let dichas = fs::read_to_string(b.dato("ordenes.txt")).expect("órdenes");
                let mut dichas: Vec<&str> = dichas.lines().collect();
                dichas.sort_unstable();
                let nuestras = ["--ensayar-1", "--poner-1", "--vigilar-arranque-1"];
                assert_eq!(dichas, nuestras, "{como}");
            });
        }
    });
}
