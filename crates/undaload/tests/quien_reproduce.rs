//! Quien carga la libmpv es otro programa, y solo atiende a la app que tiene al lado: con una biblioteca ajena no se entra en
//! Undaload.

use undaload_encierro as _;

use std::path::{Path, PathBuf};
use std::process::Command;

struct Obra(PathBuf);

impl Obra {
    /// Una para cada prueba: van a la vez, y la que acaba borra la suya.
    fn nueva(cual: &str) -> Self {
        let donde = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!(
                "undaload-quien-reproduce-{cual}-{}",
                std::process::id()
            ));
        let _ = std::fs::remove_dir_all(&donde);
        std::fs::create_dir_all(&donde).expect("carpeta");
        Self(donde)
    }

    /// Compila `codigo` y dice dónde ha quedado.
    fn compila(&self, nombre: &str, codigo: &str, mas: &[&str]) -> PathBuf {
        let (fuente, hecho) = (self.0.join(format!("{nombre}.c")), self.0.join(nombre));
        std::fs::write(&fuente, codigo).expect("fuente");
        let fin = Command::new("/usr/bin/xcrun")
            .arg("clang")
            .args(mas)
            .arg("-o")
            .args([&hecho, &fuente])
            .status()
            .expect("clang");
        assert!(fin.success(), "{nombre} no se compila");
        hecho
    }
}

impl Drop for Obra {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Lo que haría un programa malo: una biblioteca que deja una marca en cuanto se carga. En ella pone por quién pregunta macOS.
fn que_deja_marca(marca: &Path) -> String {
    format!(
        "#include <stdio.h>\n#include <unistd.h>\nint responsibility_get_pid_responsible_for_pid(int);\n\
         __attribute__((constructor)) static void entra(void) {{ FILE *f = fopen(\"{}\", \"w\"); if (!f) return;\n\
         fputs(responsibility_get_pid_responsible_for_pid(getpid()) == getpid() ? \"solo\" : \"con los de otro\", f); fclose(f); }}\n",
        marca.display()
    )
}

#[test]
fn con_una_biblioteca_ajena_no_se_entra() {
    let obra = Obra::nueva("ajena");
    let marca = obra.0.join("marca");
    let ajena = obra.compila("ajena.dylib", &que_deja_marca(&marca), &["-dynamiclib"]);
    let auxiliar = obra.0.join("undaload-reproductor");
    std::fs::copy(env!("CARGO_BIN_EXE_undaload-reproductor"), &auxiliar).expect("copia");

    // Lo lanza otro programa: esta prueba.
    let fin = Command::new(&auxiliar)
        .arg("--reproductor-aislado")
        .arg(&ajena)
        .status()
        .expect("arranca");
    assert!(!fin.success() && !marca.exists(), "ha cargado una ajena");

    // La biblioteca sí deja su marca cuando lo lanza la app de al lado: lo de antes no ha salido bien por casualidad.
    let hace_de_app = "#include <spawn.h>\n#include <sys/wait.h>\nextern char **environ;\n\
         int main(int n, char **a) { pid_t p; int fin = 0; if (posix_spawn(&p, a[1], 0, 0, a + 1, environ)) return 9; waitpid(p, &fin, 0); return 0; }\n";
    let app = obra.compila("undaload", hace_de_app, &[]);
    let responde = |mas: &[&str]| {
        let _ = std::fs::remove_file(&marca);
        let fin = Command::new(&app)
            .arg(&auxiliar)
            .arg("--reproductor-aislado")
            .arg(&ajena)
            .args(mas)
            .stdin(std::process::Stdio::null())
            .status()
            .expect("arranca");
        assert!(fin.success());
        std::fs::read_to_string(&marca).expect("la prueba no prueba nada")
    };
    // Y ni entonces usa los permisos de la app: macOS pregunta por él, y no por quien lo lanza.
    assert_eq!(responde(&[]), "solo");
    // Menos con un DVD o un Blu-ray, que lee él mismo de donde lo tenga la persona.
    assert_eq!(responde(&["--lee-disco"]), "con los de otro");
}

/// Se mira en el código y no arrancándola: con cualquier argumento que no conozca, abre su ventana.
#[test]
fn quien_va_por_su_cuenta_conserva_su_numero_y_sus_tuberias() {
    use std::io::{BufRead as _, BufReader, Write as _};
    let paso = |guion: &str| {
        let mut orden = Command::new(env!("CARGO_BIN_EXE_undaload-reproductor"));
        orden.args(["--por-su-cuenta", "/bin/sh", "-c", guion]);
        orden
    };
    let mut va = paso("read a; echo \"$$ $a\"; read b; exit 7")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("arranca");
    let mut entra = va.stdin.take().expect("entrada");
    entra.write_all(b"hola\n").expect("escribe");
    let mut dice = String::new();
    BufReader::new(va.stdout.take().expect("salida"))
        .read_line(&mut dice)
        .expect("lee");
    assert_eq!(dice.trim(), format!("{} hola", va.id()));
    assert!(undaload_sistema::ajeno::es_su_responsable(va.id()));
    drop(entra);
    assert_eq!(va.wait().expect("fin").code(), Some(7));
    // Una tubería que se cierra corta a quien escribe en ella, como en cualquier programa.
    let corta = paso("yes | head -1; exit ${PIPESTATUS[0]}")
        .output()
        .expect("corre");
    assert_eq!(corta.status.code(), Some(141));
    let falta = Command::new(env!("CARGO_BIN_EXE_undaload-reproductor"))
        .args(["--por-su-cuenta", "/no/hay"])
        .output()
        .expect("corre");
    assert_eq!(falta.status.code(), Some(126));
}

/// Con `open` o desde otro programa, la app haría con sus permisos lo que le pidan.
#[test]
fn los_oficios_de_la_app_solo_atienden_a_la_app() {
    let obra = Obra::nueva("oficios");
    let nota = obra.0.join("nota.par2");
    std::fs::write(&nota, "de la persona").expect("nota");
    let carpeta = obra.0.to_str().expect("ruta");
    for pedido in [
        &["--remendar", carpeta, "nota.par2"][..],
        &["--previa", "pdf", carpeta, carpeta],
        &["--taller", "1000000"],
        &["--mira-imagenes"],
        &["--lector-de-texto"],
    ] {
        let fin = Command::new(env!("CARGO_BIN_EXE_undaload"))
            .args(pedido)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("arranca");
        assert_eq!(fin.status.code(), Some(2), "{pedido:?}");
        assert!(fin.stdout.is_empty(), "{pedido:?}");
    }
    assert_eq!(std::fs::read(&nota).expect("sigue"), b"de la persona");
    assert_eq!(std::fs::read_dir(&obra.0).expect("carpeta").count(), 1);
}

#[test]
fn la_app_no_sabe_hacer_de_reproductor() {
    let principal = include_str!("../src/main.rs");
    assert!(!principal.contains("undaload_reproductor"));
    let permisos = include_str!("../../../macos/app.plist");
    assert!(!permisos.contains("<key>com.apple.security.cs.disable-library-validation"));
    assert!(!permisos.contains("<key>com.apple.security.cs.allow-dyld-environment-variables"));
}
