//! De pedir algo a tenerlo.

use rune::Key;
use undaload_engines::hash::sha256_bytes;
use undaload_engines::store::{Store, VeredictoMalware};
use undaload_engines::{EngineKind, EstadoDescarga};

use super::internet::Servidor;
use super::{Persona, casa, con_ajustes, datos, escribir, mac, recorrido};
use crate::state::{Pantalla, Verificacion};

recorrido!(
    /// Se pega una dirección y, sin tocar nada más, sale en la Biblioteca, cuenta como sin ver y se avisa.
    de_un_enlace_a_la_biblioteca,
    || {
        let suyo = [b'%'; 300_000];
        ya_mirados(&[&suyo], VeredictoMalware::Limpio);
        let servidor = Servidor::nuevo(&[("Metropolis.1927.pdf", &suyo)]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("Metropolis.1927.pdf"));
        // En Descargas ya se estaría viendo.
        p.rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
        p.hasta("termina", |s| {
            s.filas()
                .iter()
                .any(|f| f.estado == EstadoDescarga::Completada)
        });
        p.hasta("se analiza", |s| {
            let id = &s.filas()[0].id;
            matches!(s.verificaciones.get(id), Some(Verificacion::Hecha(_)))
        });
        p.hasta("sale en la Biblioteca", |s| {
            let suyas = &s.biblioteca.fichas;
            suyas
                .iter()
                .any(|f| f.e.ruta.ends_with("Metropolis.1927.pdf") && !f.e.falta)
        });
        assert_eq!(crate::sin_ver::cuantas(p.s()), 1);
        let id = p.s().filas()[0].id.clone();
        let suyos: Vec<_> = mac::avisos().into_iter().filter(|a| a.id == id).collect();
        assert_eq!(suyos.len(), 1, "{suyos:?}");
        assert_eq!(suyos[0].titulo, "Descarga terminada");
        assert!(p.s().por_contar.is_empty());
        p.cierra();
        // La marca del Dock sigue ahí hasta que se ve.
        let mut p = Persona::abre();
        assert_eq!(crate::sin_ver::cuantas(p.s()), 1);
        p.hasta("sigue en la lista", |s| s.filas().len() == 1);
        p.rt.window_focus(true);
        p.rt.update(|s, _| s.ir_a(Pantalla::Descargas));
        p.hasta("se ha visto", |s| crate::sin_ver::cuantas(s) == 0);
        p.cierra();
        assert_eq!(crate::sin_ver::cuantas(Persona::abre().s()), 0);
    }
);

recorrido!(
    /// Se añade una carpeta con el selector de macOS y sale lo que hay en ella, también lo que llega después.
    anadir_una_carpeta,
    || {
        let suya = casa().join("Documentos sueltos");
        escribir(&suya.join("Quijote.epub"), &[1; 4_000]);
        let mut p = Persona::abre();
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.pulsa("anadir-carpeta");
        assert!(p.rt.file_dialog().is_some(), "no se abre el selector");
        p.rt.resolve_file_dialog(Some(suya.clone()))
            .expect("contestar");
        let esta = |nombre: &'static str| {
            move |s: &crate::state::State| {
                let fichas = &s.biblioteca.fichas;
                fichas.iter().any(|f| f.e.ruta.ends_with(nombre))
            }
        };
        p.hasta("sale lo que había", esta("Quijote.epub"));
        escribir(&suya.join("Silo.S01E02.mkv"), &[2; 4_000]);
        p.hasta("sale lo que llega", esta("Silo.S01E02.mkv"));
        p.cierra();
        let mut p = Persona::abre();
        p.hasta("sigue al reabrir", esta("Quijote.epub"));
    }
);

/// Lo que el antivirus ya sabe de unos archivos. Aquí no arranca: tiene su propia caja, y no cabe una en otra.
pub(super) fn ya_mirados(archivos: &[&[u8]], que: VeredictoMalware) {
    con_ajustes(|_| ());
    let base = Store::abrir(&datos().join("undaload.db")).expect("base");
    for datos in archivos {
        base.guardar_en_cache(&sha256_bytes(datos), que, &["prueba".to_owned()])
            .expect("caché");
    }
}

/// Un programa cualquiera que ya se sabe que es malo.
pub(super) const MALO: &[u8] = b"esto lo conoce el antivirus";

recorrido!(
    /// Lo malo se aparta, se dice, no se ofrece abrirlo y sigue apartado al reabrir.
    un_archivo_malo_se_aparta,
    || {
        ya_mirados(&[MALO], VeredictoMalware::Malware);
        let servidor = Servidor::nuevo(&[("factura.bin", MALO)]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("factura.bin"));
        let apartada = |s: &crate::state::State| {
            s.filas()
                .first()
                .is_some_and(|f| crate::reproduccion::con_malware(s, &f.id))
        };
        p.hasta("se aparta", apartada);
        let f = p.s().filas()[0].clone();
        assert_eq!(
            crate::descarga::acceso(p.s(), &f),
            crate::descarga::Acceso::No
        );
        let bajado = casa().join("Downloads/Undaload/factura.bin");
        assert!(!bajado.exists(), "sigue donde se puede abrir");
        // Un aviso y no dos: decir antes que ha terminado sería invitar a abrirlo.
        let avisado = mac::avisos();
        assert_eq!(avisado.len(), 1, "{avisado:?}");
        assert!(avisado[0].id == f.id && avisado[0].titulo.contains("malware"));
        p.cierra();
        let mut p = Persona::abre();
        p.hasta("sigue apartado", apartada);
        assert!(!bajado.exists());
    }
);

recorrido!(
    /// Un torrent de otra persona y una descarga de una web, terminados: se pueden abrir y quitar, y siguen así al
    /// reabrir.
    lo_de_cada_motor_acaba_igual,
    || {
        use undaload_engines::manager::EngineManager;
        use undaload_engines::rqbit::OpcionesRed;
        let (uno, otro) = (b"de una web", [b'a'; 200_000]);
        ya_mirados(&[uno, &otro], VeredictoMalware::Limpio);
        let servidor = Servidor::nuevo(&[("uno.txt", uno)]);
        // La otra persona, en su carpeta.
        let otra = casa().join("otra");
        escribir(&otra.join("suyo.txt"), &otro);
        let hilos = tokio::runtime::Runtime::new().expect("hilos");
        let suya = EngineManager::nueva(Store::en_memoria().expect("base"))
            .con_rqbit_persistente(&otra, &otra.join("sesion"))
            .con_opciones_red(OpcionesRed {
                pares_de_este_mac: true,
                ..OpcionesRed::default()
            });
        let enlace = hilos.block_on(async {
            let c = suya
                .compartir(&otra.join("suyo.txt"), Default::default())
                .await
                .expect("compartir");
            let puerto = suya.puerto_escucha().expect("escucha");
            format!("{}&x.pe=127.0.0.1:{puerto}", c.magnet)
        });
        let mut p = Persona::abre();
        p.baja(&servidor.url("uno.txt"));
        p.baja(&enlace);
        let listas = |s: &crate::state::State| {
            let filas = s.filas();
            [EngineKind::Directa, EngineKind::Rqbit].iter().all(|m| {
                filas.iter().any(|f| {
                    f.motor == *m
                        && f.estado == EstadoDescarga::Completada
                        && matches!(s.verificaciones.get(&f.id), Some(Verificacion::Hecha(_)))
                })
            })
        };
        p.hasta("acaban las dos", listas);
        p.cierra();
        let mut p = Persona::abre();
        p.hasta("siguen al reabrir", listas);
        for f in p.s().filas() {
            let opciones = crate::descarga::opciones(p.s(), &f);
            for que in [crate::descarga::Que::Abrir, crate::descarga::Que::Quitar] {
                assert!(
                    crate::descarga::ofrece(&opciones, que).is_some(),
                    "{que:?} de {}",
                    f.nombre
                );
            }
        }
    }
);

recorrido!(
    /// La carpeta vigilada: un `.torrent` que cae en ella se añade solo.
    lo_que_cae_en_la_carpeta_vigilada,
    || {
        let vigilada = casa().join("Vigilada");
        std::fs::create_dir_all(&vigilada).expect("carpeta");
        con_ajustes(|p| {
            p.vigilar = true;
            p.vigilada = vigilada.clone();
        });
        let mut p = Persona::abre();
        p.tecla(Key::Escape);
        escribir(
            &vigilada.join("nuevo.torrent"),
            &super::seguir::torrent("Nuevo", 1 << 20),
        );
        p.hasta("entra solo", |s| {
            s.filas().iter().any(|f| f.nombre.contains("Nuevo"))
        });
    }
);

/// Recién instalada, baja un torrent que tiene otra persona. `cerrada`: nadie puede llamar a este Mac, como si a la pregunta
/// del cortafuegos de macOS se le hubiera dicho que no. Es lo que promete el aviso de la primera vez.
fn el_primer_torrent(cerrada: bool) {
    use std::io::Read as _;
    use std::net::TcpStream;
    use std::time::{Duration, Instant};
    use undaload_engines::manager::EngineManager;
    use undaload_engines::rqbit::OpcionesRed;
    let obra: Vec<u8> = (0..24_000_000_u32).map(|i| (i % 251) as u8).collect();
    let otra = casa().join("otra");
    escribir(&otra.join("obra.bin"), &obra);
    let hilos = tokio::runtime::Runtime::new().expect("hilos");
    let suya = EngineManager::nueva(Store::en_memoria().expect("base"))
        .con_rqbit_persistente(&otra, &otra.join("sesion"))
        .con_opciones_red(OpcionesRed {
            pares_de_este_mac: true,
            ..OpcionesRed::default()
        });
    let (magnet, de_ella) = hilos.block_on(async {
        let c = suya
            .compartir(&otra.join("obra.bin"), Default::default())
            .await;
        let magnet = c.expect("compartir").magnet;
        (magnet, suya.puerto_escucha().expect("escucha"))
    });
    if cerrada {
        undaload_encierro::cerrar_entrada(de_ella);
    }
    let mut p = Persona::abre();
    let empieza = Instant::now();
    p.baja(&format!("{magnet}&x.pe=127.0.0.1:{de_ella}"));
    p.hasta("lo dice", |s| !s.preferencias.red_por_estrenar);
    assert!(p.lee("si usas su cortafuegos, si aceptas conexiones"));
    let sin_errores = |s: &crate::state::State| {
        s.por_leer.is_empty()
            && s.fallos_motor.is_empty()
            && s.averias.is_empty()
            && !s.aviso.as_ref().is_some_and(|a| a.tono.malo())
    };
    p.hasta("escucha", |s| s.entorno.motores.puerto_escucha().is_some());
    let suyo = p.s().entorno.motores.puerto_escucha().expect("escucha");
    p.hasta("termina", |s| {
        assert!(sin_errores(s), "{:?} {:?}", s.aviso, s.averias);
        let filas = s.filas();
        !filas.is_empty() && filas.iter().all(|f| f.estado == EstadoDescarga::Completada)
    });
    println!("TARDA: cerrada {cerrada}, {:.1?}", empieza.elapsed());
    let bajada = std::fs::read(casa().join("Downloads/Undaload/obra.bin")).expect("está");
    assert!(bajada == obra, "llega entera");
    // Quien llama de fuera: con la entrada cerrada se le cuelga sin que la app lo sepa.
    let mut llama = TcpStream::connect(("127.0.0.1", suyo)).expect("macOS lo coge");
    llama
        .set_read_timeout(Some(Duration::from_millis(500)))
        .expect("plazo");
    let colgado =
        !matches!(llama.read(&mut [0; 1]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
    assert_eq!(colgado, cerrada);
    let motores = p.s().entorno.motores.clone();
    let averias = hilos.block_on(motores.reparar());
    assert!(averias.is_empty(), "{averias:?}");
    p.sin_que("se enseña un error", |s| !sin_errores(s));
}

recorrido!(el_primer_torrent_baja_y_se_puede_llamar, || {
    el_primer_torrent(false)
});
recorrido!(
    /// Con el cortafuegos cerrado se descarga igual y no se enseña ningún error.
    el_primer_torrent_baja_aunque_nadie_pueda_llamar,
    || el_primer_torrent(true)
);
