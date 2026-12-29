//! Dos vecindades de verdad que se hablan por la interfaz de este Mac.

use undaload_encierro as _;

mod comun;

use std::time::Duration;

use comun::{Casa, contenido, esperar, prueba};
use tokio::task::JoinHandle;
use undaload_casa::Fallo;
use undaload_casa::vecindad::{Como, Marcha, Paso, Respuesta};

#[tokio::test(flavor = "multi_thread")]
async fn la_primera_vez_pregunta_y_despues_de_fiarse_no() {
    let (mut ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    let a = luis.llamar(&ana).await;
    std::fs::write(luis.dentro("nota.txt"), "hola").unwrap();

    let id = luis.casa.enviar(a, vec![luis.dentro("nota.txt")], None);
    let p = ana.peticion().await;
    assert_eq!(
        (p.archivos, p.bytes, p.muestra.as_slice()),
        (1, 4, &["nota.txt".to_owned()][..])
    );
    assert_eq!(p.de.nombre, "Luis");
    assert!(p.de.undaload && !p.de.de_confianza);
    ana.casa.responder(p.id, Respuesta::Siempre);
    let l = ana.llegado().await;
    assert_eq!(l.ruta, ana.llegada().join("nota.txt"));
    assert_eq!(std::fs::read_to_string(&l.ruta).unwrap(), "hola");
    assert_eq!(luis.acaba(id).await.marcha, Marcha::Hecho);
    assert_eq!(ana.guardados()[0].nombre, "Luis");

    // La segunda entra sola, y no pisa la primera.
    std::fs::write(luis.dentro("nota.txt"), "otra").unwrap();
    luis.casa.enviar(a, vec![luis.dentro("nota.txt")], None);
    let l = ana.llegado().await;
    assert_eq!(l.ruta, ana.llegada().join("nota-2.txt"));
    assert!(ana.foto().peticiones.is_empty());
    // De lo que entraba no queda rastro.
    assert_eq!(std::fs::read_dir(ana.llegada()).unwrap().count(), 2);

    // Si deja de fiarse, vuelve a preguntar.
    ana.casa.olvidar(&luis.casa.huella());
    let id = luis.casa.enviar(a, vec![luis.dentro("nota.txt")], None);
    let p = ana.peticion().await;
    ana.casa.responder(p.id, Respuesta::No);
    assert_eq!(luis.acaba(id).await.marcha, Marcha::Fallo(Fallo::Rechazado));
}

#[tokio::test(flavor = "multi_thread")]
async fn una_carpeta_llega_con_su_forma_y_sin_lo_que_no_debe_salir() {
    let (mut ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    let a = luis.llamar(&ana).await;
    ana.fiarse(&luis).await;
    let viaje = luis.dentro("Viaje");
    std::fs::create_dir_all(viaje.join("día 1/tarde")).unwrap();
    for i in 0..1_000 {
        std::fs::write(viaje.join(format!("día 1/{i}.txt")), format!("n{i}")).unwrap();
    }
    std::fs::write(viaje.join("día 1/tarde/ñandú.bin"), contenido(3_000_000)).unwrap();
    std::fs::write(viaje.join("vacío"), "").unwrap();
    std::fs::write(viaje.join(".env"), "clave").unwrap();
    std::os::unix::fs::symlink("/etc/passwd", viaje.join("enlace")).unwrap();

    let id = luis.casa.enviar(a, vec![viaje], None);
    let l = ana.llegado().await;
    let t = luis.acaba(id).await;
    assert_eq!(
        (t.marcha, t.hechos, t.archivos),
        (Marcha::Hecho, 1_002, 1_002)
    );
    assert_eq!(t.bytes, t.total);
    assert_eq!(l.ruta, ana.llegada().join("Viaje"));
    let llego = |r: &str| std::fs::read(l.ruta.join(r)).unwrap();
    assert_eq!(llego("día 1/777.txt"), b"n777");
    assert_eq!(llego("día 1/tarde/ñandú.bin"), contenido(3_000_000));
    assert_eq!(llego("vacío"), b"");
    assert!(!l.ruta.join(".env").exists() && !l.ruta.join("env").exists());
    assert!(!l.ruta.join("enlace").exists());
    // macOS sabe que viene de fuera, y conserva su fecha.
    let suyo = l.ruta.join("día 1/777.txt");
    assert!(prueba::en_cuarentena(&suyo));
    let fecha = |r: &std::path::Path| r.metadata().unwrap().modified().unwrap();
    let antes = fecha(&luis.dentro("Viaje/día 1/777.txt"));
    let pasa = antes.duration_since(fecha(&suyo)).unwrap_or_default();
    assert!(pasa < Duration::from_millis(5));
}

#[tokio::test(flavor = "multi_thread")]
async fn se_para_desde_los_dos_lados_y_lo_que_llego_entero_se_queda() {
    for para_quien_manda in [true, false] {
        let (mut ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
        let a = luis.llamar(&ana).await;
        ana.fiarse(&luis).await;
        let d = luis.dentro("Dos");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "entero").unwrap();
        // Hueco: grande de verdad, y sin gastar disco al crearlo.
        let grande = std::fs::File::create(d.join("b.bin")).unwrap();
        grande.set_len(8 << 30).unwrap();
        let id = luis.casa.enviar(a, vec![d], None);
        esperar(|| {
            ana.foto()
                .traslados
                .first()
                .is_some_and(|t| t.hechos == 1 && t.bytes > 1 << 24)
        })
        .await;
        if para_quien_manda {
            luis.casa.parar(id);
        } else {
            ana.casa.parar(ana.foto().traslados[0].id);
        }
        let l = ana.llegado().await;
        assert!(matches!(luis.acaba(id).await.marcha, Marcha::Fallo(_)));
        let aqui = ana.foto().traslados[0].clone();
        assert!(matches!(aqui.marcha, Marcha::Fallo(_)), "{aqui:?}");
        assert_eq!(
            std::fs::read_to_string(l.ruta.join("a.txt")).unwrap(),
            "entero"
        );
        assert!(!l.ruta.join("b.bin").exists());
        assert_eq!(std::fs::read_dir(ana.llegada()).unwrap().count(), 1);
    }
}

/// Un paso entre los dos que se puede cortar, como cuando se va la wifi. `callado` es que quien recibe no se entera: lo
/// suyo se queda abierto y sin que llegue nada.
async fn puente(hasta: u16, callado: bool) -> (u16, tokio::sync::watch::Sender<bool>) {
    use tokio::net::{TcpListener, TcpStream};
    let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = escucha.local_addr().unwrap().port();
    let (pasa, mira) = tokio::sync::watch::channel(true);
    tokio::spawn(async move {
        while let Ok((mut uno, _)) = escucha.accept().await {
            let mut mira = mira.clone();
            if !*mira.borrow_and_update() {
                continue;
            }
            tokio::spawn(async move {
                let mut otro = TcpStream::connect(("127.0.0.1", hasta)).await.unwrap();
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut uno, &mut otro) => return,
                    _ = mira.wait_for(|pasa| !pasa) => {}
                }
                drop(uno);
                if callado {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            });
        }
    });
    (puerto, pasa)
}

/// La wifi se va a mitad de un archivo y vuelve: llega entero y una sola vez, sin tocar nada en ninguno de los dos.
#[tokio::test(flavor = "multi_thread")]
async fn un_corte_de_la_red_no_tira_el_envio() {
    for callado in [false, true] {
        let (mut ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
        ana.fiarse(&luis).await;
        let (puerto, pasa) = puente(ana.puerto(), callado).await;
        let a = luis
            .casa
            .llamar(&format!("127.0.0.1:{puerto}"))
            .await
            .unwrap();
        let d = luis.dentro("Viaje");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "entero").unwrap();
        // Que no dé tiempo a que llegue antes de cortar. Al final lleva algo que no son ceros.
        let mut grande = std::fs::File::create(d.join("b.bin")).unwrap();
        grande.set_len(384 << 20).unwrap();
        std::io::Seek::seek(&mut grande, std::io::SeekFrom::End(0)).unwrap();
        std::io::Write::write_all(&mut grande, &contenido(1_000)).unwrap();
        let id = luis.casa.enviar(a, vec![d], None);
        esperar(|| {
            let t = ana.foto().traslados.into_iter().next();
            t.is_some_and(|t| t.bytes > 1 << 20)
        })
        .await;
        pasa.send(false).unwrap();
        tokio::time::sleep(Duration::from_millis(1_000)).await;
        assert_eq!(luis.foto().traslados[0].marcha, Marcha::EnMarcha);
        pasa.send(true).unwrap();
        assert_eq!(luis.acaba(id).await.marcha, Marcha::Hecho, "{callado}");
        let l = ana.llegado().await;
        let llego = std::fs::read(l.ruta.join("b.bin")).unwrap();
        assert_eq!(llego.len(), (384 << 20) + 1_000);
        assert!(llego.ends_with(&contenido(1_000)));
        assert_eq!(
            std::fs::read_to_string(l.ruta.join("a.txt")).unwrap(),
            "entero"
        );
        assert_eq!(std::fs::read_dir(ana.llegada()).unwrap().count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn un_enlace_se_ensena_y_no_deja_archivos() {
    let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    let a = luis.llamar(&ana).await;
    // También de alguien de confianza: para eso lo manda.
    ana.fiarse(&luis).await;
    let casa = luis.casa.clone();
    let dice = tokio::spawn(async move { casa.decir(a, "https://ejemplo.org/ñ\u{7}\ndos").await });
    let p = ana.peticion().await;
    assert_eq!(p.texto.as_deref(), Some("https://ejemplo.org/ñ\ndos"));
    ana.casa.responder(p.id, Respuesta::Si);
    assert_eq!(dice.await.unwrap(), Ok(()));
    assert!(ana.foto().traslados.is_empty());
    assert!(!ana.llegada().join(".undaload-casa").exists());
}

fn paso(c: &Casa) -> Option<Paso> {
    c.foto().pareja.map(|p| p.paso)
}

/// Luis pulsa «Emparejar» con Ana. Da el número que le sale.
async fn emparejar(luis: &Casa, ana: &Casa) -> (JoinHandle<Result<(), Fallo>>, String) {
    let a = luis.llamar(ana).await;
    let casa = luis.casa.clone();
    let fin = tokio::spawn(async move { casa.emparejar(&a).await });
    esperar(|| paso(ana).is_some() && paso(luis).is_some()).await;
    let Some(Paso::Ensena { numero, .. }) = paso(luis) else {
        panic!("quien llama es quien lo enseña");
    };
    (fin, numero.cifras().to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn se_emparejan_escribiendo_en_uno_el_numero_del_otro() {
    let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    let (fin, numero) = emparejar(&luis, &ana).await;
    // Quien lo escribe no lo tiene en ninguna parte.
    assert!(!format!("{:?}", ana.foto()).contains(&numero));
    assert_eq!(ana.foto().pareja.unwrap().con.nombre, "Luis");
    // Uno que no es, y después el bueno.
    let malo = if numero == "000000" {
        "000001"
    } else {
        "000000"
    };
    assert!(ana.casa.escribir_numero(malo));
    esperar(|| paso(&ana) == Some(Paso::Escribe { quedan: 2 })).await;
    // Confirmar antes de que esté bien escrito no hace nada.
    luis.casa.confirmar_pareja();
    assert!(ana.casa.escribir_numero(&numero));
    esperar(|| paso(&luis) == Some(Paso::Confirma) && paso(&ana) == Some(Paso::Falta)).await;
    assert!(ana.guardados().is_empty() && luis.guardados().is_empty());
    luis.casa.confirmar_pareja();
    assert_eq!(fin.await.unwrap(), Ok(()));
    assert!(ana.guardados()[0].comprobado && luis.guardados()[0].comprobado);
    let acabada = ana.foto().acabada.expect("se le cuenta");
    assert_eq!((acabada.como, ana.foto().pareja), (Como::Hecha, None));
}

/// Cualquiera de los dos puede dejarlo, antes de escribir y también cuando ya solo falta confirmar.
#[tokio::test(flavor = "multi_thread")]
async fn lo_deja_cualquiera_y_no_se_fia_ninguno() {
    for (ya_escrito, lo_deja_quien_llama) in
        [(false, true), (false, false), (true, true), (true, false)]
    {
        let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
        let (fin, numero) = emparejar(&luis, &ana).await;
        if ya_escrito {
            assert!(ana.casa.escribir_numero(&numero));
            esperar(|| paso(&ana) == Some(Paso::Falta)).await;
        }
        if lo_deja_quien_llama {
            luis.casa.dejar_pareja();
            assert_eq!(fin.await.unwrap(), Err(Fallo::Parado));
            esperar(|| ana.foto().pareja.is_none()).await;
            assert_eq!(ana.foto().acabada.unwrap().como, Como::Dejada);
        } else {
            ana.casa.dejar_pareja();
            // Si ya estaba escrito, se entera al confirmar.
            luis.casa.confirmar_pareja();
            assert_eq!(fin.await.unwrap(), Err(Fallo::Rechazado));
            assert!(ana.foto().acabada.is_none(), "ya lo sabe");
        }
        assert!(!ana.casa.escribir_numero(&numero));
        assert!(ana.guardados().is_empty() && luis.guardados().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn se_encuentran_solos_y_solo_se_pregunta_mientras_alguien_mira() {
    let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    let ve = |c: &Casa, n: &str| {
        c.foto()
            .aparatos
            .iter()
            .any(|a| a.nombre == n && a.presente)
    };
    esperar(|| ve(&ana, "Luis") && ve(&luis, "Ana")).await;
    // Quien se va deja de estar.
    ana.casa.mirando(true);
    luis.casa.apagar();
    esperar(|| !ve(&ana, "Luis")).await;
    ana.casa.mirando(false);
}

#[tokio::test(flavor = "multi_thread")]
async fn al_apagarla_no_queda_nadie_escuchando() {
    let ana = Casa::nueva("Ana");
    let puerto = ana.puerto();
    assert!(std::net::TcpStream::connect(("127.0.0.1", puerto)).is_ok());
    ana.casa.apagar();
    esperar(|| std::net::TcpStream::connect(("127.0.0.1", puerto)).is_err()).await;
}
