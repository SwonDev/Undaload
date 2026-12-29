//! Lo que ya estaba en el Mac: se abre con doble clic y se analiza, y sigue donde estaba.

use std::path::PathBuf;

use undaload_engines::hash::sha256_bytes;
use undaload_engines::store::{Store, VeredictoMalware};

use super::internet::Servidor;
use super::{Persona, casa, con_ajustes, datos, escribir, recorrido};
use crate::llegar;
use crate::state::{Dialogo, State};

/// El doble clic, tal como lo entrega macOS.
fn doble_clic(p: &mut Persona, rutas: &[PathBuf]) {
    let rutas = rutas.to_vec();
    p.rt.update(move |s, tx| {
        crate::abriendo::con_datos(s, tx, move |s, tx| {
            llegar::abrir::del_finder(s, &rutas, tx);
        });
    });
}

recorrido!(
    /// Un texto de Documentos se lee en su visor, sin preguntar, sin moverlo y sin meterlo en la Biblioteca.
    un_doble_clic_lo_abre_y_lo_deja_donde_esta,
    || {
        let suyo = casa().join("Documents/Notas de Lisboa.txt");
        escribir(&suyo, "La cena es en Alfama.".as_bytes());
        let mut p = Persona::abre();
        doble_clic(&mut p, std::slice::from_ref(&suyo));
        p.hasta("se abre", |s| s.visor.abierto.is_some());
        assert!(p.s().dialogo.is_none(), "se ha preguntado");
        p.sin_que("entra en la Biblioteca", |s| {
            !s.biblioteca.fichas.is_empty()
        });
        assert_eq!(
            std::fs::read(&suyo).expect("sigue"),
            "La cena es en Alfama.".as_bytes()
        );
        // Al cerrarlo se ofrece ser su app; del texto no, que se edita en otra.
        p.tecla(rune::Key::Escape);
        p.hasta("se cierra", |s| s.visor.abierto.is_none());
        p.sin_que("se ofrece", |s| s.aviso.is_some());
    }
);

recorrido!(
    /// Lo que dice qué bajar no se enseña: se añade. De una colección se elige antes, en el cuadro de añadir.
    un_doble_clic_en_una_lista_de_descarga_la_anade,
    || {
        let (dos, tres) = (b"el segundo", b"el tercero");
        let servidor = Servidor::nuevo(&[("dos.bin", dos), ("tres.bin", tres)]);
        let lista = |nombre: &str, datos: &[u8]| {
            format!(
                "<metalink xmlns=\"urn:ietf:params:xml:ns:metalink\"><file name=\"{nombre}\">\
                 <hash type=\"sha-256\">{}</hash><url>{}</url></file></metalink>",
                sha256_bytes(datos),
                servidor.url(nombre)
            )
        };
        let carpeta = casa().join("Documents");
        let hay = |s: &State, nombre: &str| s.filas().iter().any(|f| f.titulo().contains(nombre));
        let mut p = Persona::abre();
        for (archivo, datos, titulo) in [
            ("uno.torrent", super::seguir::torrent("Uno", 1 << 20), "Uno"),
            ("dos.metalink", lista("dos.bin", dos).into_bytes(), "dos"),
            ("tres.META4", lista("tres.bin", tres).into_bytes(), "tres"),
        ] {
            let ruta = carpeta.join(archivo);
            escribir(&ruta, &datos);
            doble_clic(&mut p, std::slice::from_ref(&ruta));
            p.hasta(archivo, |s| hay(s, titulo));
            assert!(p.s().visor.abierto.is_none(), "{archivo} se ha enseñado");
            assert!(ruta.exists(), "{archivo} sigue en su sitio");
        }
        let suya = "ed2k://|file|cuatro.avi|700|0123456789ABCDEF0123456789ABCDEF|/";
        let ruta = carpeta.join("cuatro.emulecollection");
        escribir(&ruta, suya.as_bytes());
        doble_clic(&mut p, &[ruta]);
        p.hasta(
            "el cuadro de añadir",
            |s| matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == suya),
        );
        assert!(!hay(p.s(), "cuatro"), "se ha pedido sin elegir");
        // De un acceso a un vídeo sale su dirección, y no se pide a nadie hasta que se diga.
        // El cuadro sigue abierto con lo de antes, que no se pierde: se pone debajo.
        let juntas = format!("{suya}\nhttps://v.example/cinco.mp4");
        let ruta = carpeta.join("cinco.strm");
        escribir(&ruta, b"https://v.example/cinco.mp4|User-Agent=x\n");
        doble_clic(&mut p, &[ruta]);
        p.hasta(
            "el cuadro de añadir con las dos direcciones",
            |s| matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == juntas),
        );
        assert!(!hay(p.s(), "cinco"), "se ha pedido sin elegir");
    }
);

/// Un programa cualquiera que ya se sabe que es malo.
const MALO: &[u8] = b"esto lo conoce el antivirus";

fn que_se_sepa_malo() {
    con_ajustes(|_| ());
    Store::abrir(&datos().join("undaload.db"))
        .expect("base")
        .guardar_en_cache(
            &sha256_bytes(MALO),
            VeredictoMalware::Malware,
            &["prueba".to_owned()],
        )
        .expect("caché");
}

recorrido!(
    /// Se analiza una carpeta que no bajó la app: lo malo se dice, y sigue ahí hasta que la persona lo quita.
    analizar_una_carpeta_no_toca_nada_hasta_que_se_dice,
    || {
        que_se_sepa_malo();
        let carpeta = casa().join("Documents/De un amigo");
        let malo = carpeta.join("regalo.bin");
        escribir(&malo, MALO);
        escribir(&carpeta.join("nota.txt"), b"hola");
        let mut p = Persona::abre();
        let suya = carpeta.clone();
        p.rt.update(move |s, _| llegar::examen::pedir(s, suya));
        p.hasta("hay informe", |s| s.llegar.examen.informe().is_some());
        let i = p.s().llegar.examen.informe().cloned().expect("informe");
        assert_eq!(i.malos.len(), 1, "{i:?}");
        assert_eq!(i.mirados, 2, "{i:?}");
        assert!(malo.exists(), "se ha apartado sin preguntar");
        p.hasta_ver("regalo.bin");
        p.pulsa_el_de("Mover regalo.bin a la Papelera");
        p.hasta("se quita", |s| !s.llegar.examen.quitados.is_empty());
        assert!(!malo.exists() && carpeta.join("nota.txt").exists());
        // Como lo de la cuarentena: con malware no se ofrece devolverlo.
        assert!(p.s().biblioteca.papelera.is_empty());
        p.cierra();
        // Lo ha pedido ella: de qué ha mirado no queda nada en el disco.
        let p = Persona::abre();
        assert!(p.s().llegar.examen.informe().is_none());
    }
);

recorrido!(
    /// Lo que bajó la app y tiene malware no se abre por hacerle doble clic, tampoco con la app recién abierta.
    el_doble_clic_no_se_salta_el_analisis,
    || {
        que_se_sepa_malo();
        let servidor = Servidor::nuevo(&[("apuntes.txt", MALO)]);
        let mut p = Persona::abre();
        p.baja(&servidor.url("apuntes.txt"));
        let malo = |s: &State| {
            s.filas()
                .first()
                .is_some_and(|f| crate::reproduccion::con_malware(s, &f.id))
        };
        p.hasta("se sabe que es malo", malo);
        // Aunque alguien lo haya vuelto a dejar en su sitio.
        let ruta = casa().join("Downloads/Undaload/apuntes.txt");
        escribir(&ruta, MALO);
        doble_clic(&mut p, &[ruta]);
        p.sin_que("se abre", |s| s.visor.abierto.is_some());
        assert!(!matches!(p.s().dialogo, Some(Dialogo::Llegar(_))));
    }
);
