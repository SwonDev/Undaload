//! Traer algo del Finder y soltarlo: en cada sitio pasa una cosa distinta.

use rune::Key;

use super::seguir::torrent;
use super::{Persona, casa, con_ajustes, escribir, recorrido};
use crate::biblioteca::acciones::Cuadro;
use crate::state::{Dialogo, Pantalla, State};

fn cuadro(s: &State) -> Option<&Cuadro> {
    match &s.dialogo {
        Some(Dialogo::Biblioteca(c)) => Some(c),
        _ => None,
    }
}

recorrido!(
    /// En la ventana se pregunta qué hacer; en la Biblioteca, si se copia o se mueve; en Favoritos y en la Papelera
    /// de su lateral se hace; en Compartir se elige con quién, y un `.torrent` se baja en cualquier parte.
    soltar_un_archivo_en_cada_sitio,
    || {
        let mesa = casa().join("Desktop");
        let bajadas = casa().join("Downloads/Undaload");
        let [copiado, movido, mandado] =
            ["Copiado.epub", "Movido.epub", "Mandado.txt"].map(|n| mesa.join(n));
        for ruta in [&copiado, &movido, &mandado] {
            escribir(ruta, ruta.to_string_lossy().as_bytes());
        }
        let suelto = mesa.join("Suelto.torrent");
        escribir(&suelto, &torrent("Suelto.mkv", 50 << 20));
        escribir(&bajadas.join("Viejo.epub"), b"viejo");
        con_ajustes(|p| p.biblioteca.desplegada = true);
        let mut p = Persona::abre();
        // La Papelera y Favoritos salen en el lateral cuando tienen algo.
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.elige_todo(1);
        p.con_comando(Key::Backspace, false);
        p.hasta("se tira", |s| s.biblioteca.papelera.len() == 1);
        let esta = |nombre: &'static str| {
            move |s: &State| {
                let suyas = s.biblioteca.fichas.iter();
                let suya = suyas
                    .filter(|f| f.e.tirado == 0)
                    .find(|f| f.e.ruta.ends_with(nombre));
                suya.map(|f| f.e.clone())
            }
        };

        // En la ventana.
        p.rt.update(|s, _| s.ir_a(Pantalla::Buscar));
        p.suelta_en("abrir-anadir", &[&copiado]);
        assert!(matches!(cuadro(p.s()), Some(Cuadro::Soltado { .. })));
        p.pulsa("soltado-guardar");
        p.pulsa("traer-copiar");
        p.hasta("se copia", |s| esta("Copiado.epub")(s).is_some());
        assert!(copiado.exists());

        // En la Biblioteca.
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.elige_todo(1);
        p.atajo('l');
        p.hasta("hay un favorito", |s| s.biblioteca.cuentas.favoritos == 1);
        p.suelta_en("biblioteca-lista", &[&movido]);
        assert!(matches!(cuadro(p.s()), Some(Cuadro::Traer { .. })));
        p.pulsa("traer-mover");
        p.hasta("se mueve", |s| esta("Movido.epub")(s).is_some());
        assert!(!movido.exists());

        // Lo que ya está en ella, encima de su lateral y encima de ella misma.
        let suyo = esta("Movido.epub")(p.s()).expect("acaba de llegar").ruta;
        assert!(suyo.starts_with(&bajadas), "{suyo:?}");
        p.suelta_en("biblioteca-lista", &[&suyo]);
        assert!(p.s().dialogo.is_none() && suyo.exists());
        p.suelta_en("sitio-favoritos", &[&suyo]);
        p.hasta("es favorito", |s| {
            esta("Movido.epub")(s).is_some_and(|e| e.favorito)
        });
        p.suelta_en("sitio-papelera", &[&suyo]);
        p.hasta("está en la Papelera", |s| {
            s.biblioteca.papelera.len() == 2 && s.biblioteca.en_marcha.is_none()
        });
        assert!(!suyo.exists());

        // En Compartir.
        p.rt.update(|s, _| s.ir_a(Pantalla::Compartir));
        p.suelta_en("abrir-anadir", &[&mandado]);
        assert!(matches!(
            p.s().dialogo,
            Some(Dialogo::Carpetas(crate::carpetas::Cuadro::Mandar { .. }))
        ));
        p.tecla(Key::Escape);
        p.suelta_en("abrir-anadir", &[&suelto]);
        p.hasta("el torrent entra", |s| {
            s.filas().iter().any(|f| f.titulo().contains("Suelto"))
        });
        assert!(!p.s().arrastrando);
    }
);

recorrido!(
    /// Un `.txt` que solo lleva enlaces es una lista: quedan en el cuadro de añadir. De otro se pregunta, como siempre.
    un_txt_con_enlaces_se_suelta_y_se_eligen,
    || {
        let (lista, nota) = (
            casa().join("Desktop/lista.txt"),
            casa().join("Desktop/nota.txt"),
        );
        escribir(&lista, "\u{feff}# Los de hoy\r\nhttps://a.example/uno.zip\r\n\r\nhttps://a.example/dos.zip\r\n".as_bytes());
        escribir(&nota, "Mirar esto:\nhttps://a.example/uno.zip\n".as_bytes());
        let mut p = Persona::abre();
        let suya = nota.clone();
        p.rt.update(move |s, _| crate::runtime::recibir_archivos(s, &[suya]));
        p.hasta("se pregunta", |s| {
            matches!(
                &s.dialogo,
                Some(Dialogo::Biblioteca(
                    crate::biblioteca::acciones::Cuadro::Soltado { .. }
                ))
            )
        });
        p.rt.update(move |s, _| {
            s.dialogo = None;
            crate::runtime::recibir_archivos(s, &[lista]);
        });
        p.hasta("el cuadro de añadir con los dos", |s| {
            matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. })
                if texto.text == "https://a.example/uno.zip\nhttps://a.example/dos.zip")
        });
    }
);

recorrido!(
    /// En el asistente, Undine mira venir lo que se arrastra por encima del velo. Si se va sin caer lo siente, y si cae
    /// deja de mirarlo.
    undine_mira_venir_lo_que_se_arrastra,
    || {
        let libro = casa().join("Desktop/Quijote.epub");
        escribir(&libro, b"libro");
        let mut p = Persona::abre();
        p.rt.update(|s, _| s.ir_a(Pantalla::Asistente));
        p.hasta("se la ve", |s| s.undine.se_la_ve());
        let ahi = Some((560.0, 300.0));
        p.rt.drag_files(vec![libro.clone()], ahi);
        p.mira();
        assert!(p.s().arrastrando && p.s().undine.se_le_nota().1);
        p.rt.drag_files_to(Some((900.0, 80.0)));
        p.mira();
        p.donde("undine-lo-ve-venir");
        p.rt.drag_files_leave();
        p.mira();
        let (dice, mira) = p.s().undine.se_le_nota();
        assert!(!mira && dice.is_some(), "se fue: {dice:?}");
        p.rt.drag_files(vec![libro.clone()], ahi);
        p.mira();
        p.rt.drop_files(vec![libro.clone()], ahi);
        p.mira();
        assert!(!p.s().undine.se_le_nota().1 && !p.s().arrastrando);
        assert!(matches!(cuadro(p.s()), Some(Cuadro::Soltado { .. })));
    }
);
