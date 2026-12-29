use super::*;
use crate::state::Pantalla;
use rune::TextEdit;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

fn huella(n: usize) -> String {
    format!("{n:040x}")
}

fn magnet(n: usize, nombre: &str) -> String {
    format!("magnet:?xt=urn:btih:{}&dn={nombre}", huella(n))
}

fn tenida(id: &str) -> Transferencia {
    Transferencia {
        infohash: id.to_owned(),
        nombre: id.to_owned(),
        progreso: 10.0,
        estado: EstadoDescarga::Descargando,
        tamano: Some(1_000),
        motor: EngineKind::Rqbit,
        velocidad: None,
        restante: None,
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

fn con(texto: &str) -> State {
    let mut s = State {
        transferencias: vec![tenida(&huella(2))],
        ..State::default()
    };
    s.poner(Dialogo::Anadir {
        texto: TextEdit::new(texto),
        carpeta: None,
    });
    s
}

#[test]
fn de_lo_pegado_se_sabe_que_sobra_y_por_que() {
    let texto = format!(
        "hola, mira ({}) y {}\n{} otra vez {}\nhttps://a.example/b.cbz, https://a.example/v\ned2k://|file|x|1",
        magnet(1, "Silo.S01E01.1080p"),
        magnet(2, "Silo.S01E02.1080p"),
        // El mismo con otro nombre es el mismo.
        magnet(1, "otro-nombre"),
        magnet(3, "Metropolis.1927.1080p"),
    );
    let s = con(&texto);
    let lote = s.lote.as_ref().expect("son varios");
    let tipos: Vec<Tipo> = lote.lineas.iter().map(|l| l.tipo).collect();
    assert_eq!(
        tipos,
        [
            Tipo::Torrent,
            Tipo::Torrent,
            Tipo::Torrent,
            Tipo::Archivo,
            Tipo::Pagina
        ]
    );
    assert_eq!(lote.lineas[0].clase, Some(Clase::Series));
    assert_eq!(lote.lineas[3].clase, Some(Clase::Comics));
    assert_eq!((lote.van(), lote.repetidos(), lote.ya_estan()), (4, 1, 1));
    assert_eq!(
        lote.lo_que_no().as_deref(),
        Some("1 ya lo tienes · 1 repetido · 1 está cortado")
    );
}

#[test]
fn con_mas_de_cien_se_dice_cuantos_se_quedan_fuera() {
    let texto: Vec<String> = (10..113).map(|n| magnet(n, "x")).collect();
    let s = con(&texto.join("\n"));
    let lote = s.lote.as_ref().expect("lote");
    assert_eq!((lote.lineas.len(), lote.de_mas), (MAX_ENLACES, 3));
}

#[test]
fn un_rango_muestra_cuantos_salen_y_deja_elegir() {
    let mut s = con("https://ejemplo.org/ep-[01-120].cbz");
    let lote = s.lote.as_ref().expect("lote");
    assert_eq!((lote.lineas.len(), lote.de_mas), (MAX_ENLACES, 20));
    assert_eq!(
        lote.rangos_dicho().as_deref(),
        Some("Del rango salen 120 enlaces")
    );
    alternar(&mut s, 0);
    let lote = s.lote.as_ref().expect("lote");
    assert_eq!(lote.van(), MAX_ENLACES - 1);
    assert_eq!(
        lote.lineas[0].enlace.texto(),
        "https://ejemplo.org/ep-001.cbz"
    );
}

#[test]
fn lo_decidido_de_uno_sigue_al_pegar_mas() {
    let mut s = con(&format!("{} {}", magnet(5, "a"), magnet(6, "b")));
    alternar(&mut s, 0);
    if let Some(lote) = &mut s.lote {
        lote.lineas[1].carpeta = Some("/tmp/aparte".into());
        lote.calidad = Calidad::P720;
    }
    if let Some(Dialogo::Anadir { texto, .. }) = &mut s.dialogo {
        *texto = TextEdit::new(format!("{}\n{}", magnet(7, "c"), texto.text));
    }
    al_escribir(&mut s);
    let lote = s.lote.as_ref().expect("lote");
    assert!(lote.lineas[1].quitada && !lote.lineas[0].quitada);
    let pedidas = lote.pedidas(&s, Some(Path::new("/tmp/todos")), false);
    let carpetas: Vec<_> = pedidas.iter().map(|p| p.carpeta.clone()).collect();
    assert_eq!(
        carpetas,
        [Some("/tmp/todos".into()), Some("/tmp/aparte".into())]
    );
    assert!(pedidas.iter().all(|p| p.calidad == Calidad::P720));
}

/// Sin motores todo falla: cada uno se queda con su motivo, se cuenta una vez y se reintenta solo lo que falló.
#[test]
fn un_fallo_no_para_a_los_demas_y_se_reintenta_solo_lo_que_fallo() {
    let mut s = con(&format!(
        "{} {} {}",
        magnet(5, "a"),
        magnet(6, "b"),
        magnet(7, "c")
    ));
    crate::runtime::anadir(&mut s);
    assert_eq!(s.pantalla, Pantalla::Descargas);
    assert_eq!(s.altas.len(), 3);
    assert!(!latir(&mut s), "aún no se sabe cómo han ido");
    let claves: Vec<String> = s.altas.keys().cloned().collect();
    for (i, clave) in claves.iter().enumerate() {
        let resultado = if i == 0 {
            Ok(huella(5))
        } else {
            Err("El servidor tarda demasiado en contestar".to_owned())
        };
        crate::runtime::aplicar(
            &mut s,
            crate::runtime::Evento::Alta {
                clave: clave.clone(),
                resultado,
            },
        );
    }
    assert_eq!(s.altas.len(), 2, "el que ha entrado ya no espera");
    assert!(latir(&mut s));
    let aviso = s.aviso.clone().expect("se cuenta");
    assert_eq!(aviso.texto, "2 de 3 no se han podido añadir");
    assert_eq!(aviso.lleva, Some(Lleva::Reintentar));
    assert!(s.avisos_detras.is_empty(), "una vez, no una por enlace");
    assert!(!latir(&mut s), "y no se repite");

    crate::altas::reintentar_todas(&mut s);
    assert_eq!(s.altas.len(), 2);
    assert!(
        s.altas
            .values()
            .all(|a| a.fallo.is_none() && a.pedido.is_some())
    );
}
