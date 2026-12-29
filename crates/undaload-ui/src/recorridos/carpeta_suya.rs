//! Una carpeta que la persona ya tenía, con sus películas numeradas: se ofrece sola, se ve ordenada, y con lo de dentro
//! se hace lo mismo que con lo que baja la app. Nada se comparte por haberla añadido.

use std::path::{Path, PathBuf};

use undaload_engines::biblioteca::etiquetas;

use super::{Persona, casa, escribir, recorrido};
use crate::biblioteca::acciones::{self, Cuadro};
use crate::biblioteca::cerca::{self, Cerca};
use crate::biblioteca::{Clase, Orden, Sitio};
use crate::descarga::Que;
use crate::state::{Dialogo, Pantalla, Reparto, State};

const NOMBRES: &str = include_str!("../../../undaload-sources/src/numerada/nombres.txt");

/// Miden y no ocupan.
fn peliculas(en: &Path) {
    std::fs::create_dir_all(en).expect("carpeta");
    for nombre in NOMBRES.lines() {
        let archivo = std::fs::File::create(en.join(nombre)).expect("película");
        archivo.set_len(700_000_000).expect("huecos");
    }
}

fn suya(s: &State, nombre: &str) -> Option<(i64, PathBuf)> {
    let vivas = s.biblioteca.fichas.iter().filter(|f| f.e.tirado == 0);
    let mut suyas = vivas.filter(|f| f.e.ruta.to_string_lossy().contains(nombre));
    suyas.next().map(|f| (f.e.id, f.e.ruta.clone()))
}

recorrido!(
    /// Se ofrece donde se vería, dice cuántas y dónde, y al decir que sí sale entera, limpia y por su número. Sus dos
    /// colecciones también se ofrecen, hechas. Un «no» vale también al reabrir.
    las_peliculas_que_ya_tenia_se_ofrecen_y_salen_en_su_orden,
    || {
        let en = casa().join("Documents/aMule Downloads/Películas");
        peliculas(&en);
        escribir(&casa().join("Downloads/Undaload/Quijote.epub"), b"libro");
        let mut p = Persona::abre();
        p.hasta("sale lo que bajó", |s| s.biblioteca.fichas.len() == 1);
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.hasta("se busca", |s| {
            matches!(s.biblioteca.cerca, Cerca::Hallada(_) | Cerca::PorPermiso(_))
        });
        // Según lo que macOS deje leer a quien lanza la prueba, antes pregunta.
        if matches!(p.s().biblioteca.cerca, Cerca::PorPermiso(_)) {
            p.pulsa("carpeta-cerca-si");
            p.hasta("la encuentra", |s| {
                matches!(s.biblioteca.cerca, Cerca::Hallada(_))
            });
        }
        p.hasta_ver("Tienes 76 películas en aMule Downloads › Películas");
        p.pulsa("carpeta-cerca-si");
        p.hasta("salen todas", |s| s.biblioteca.fichas.len() == 77);
        p.rt.update(|s, _| crate::biblioteca::ir(s, Sitio::Clase(Clase::Peliculas)));
        p.hasta("se ven", |s| s.biblioteca.entradas.len() == 76);
        assert_eq!(p.s().preferencias.biblioteca.orden, Orden::Recientes);
        let titulos: Vec<String> = p
            .s()
            .biblioteca
            .entradas
            .iter()
            .map(|e| e.titulo.clone())
            .collect();
        let desde = usize::from(titulos[0].starts_with("El motin"));
        assert_eq!(
            titulos[desde],
            "Capitán América - El primer vengador (2011)"
        );
        assert_eq!(titulos[desde + 74], "Spider-Man - Brand New Day (2026)");

        p.hasta_ver("Tus archivos ya traen 2 colecciones: «UCM», de 38, y «Fuera del UCM», de 37");
        p.pulsa("colecciones-hechas-si");
        p.hasta("están las dos", |s| s.biblioteca.colecciones.len() == 2);
        let nombres = p
            .s()
            .biblioteca
            .colecciones
            .iter()
            .map(|c| c.nombre.clone());
        assert_eq!(nombres.collect::<Vec<_>>(), ["UCM", "Fuera del UCM"]);
        // Añadirla es solo verla.
        assert!(p.s().propias.is_empty() && p.s().carpetas_ed2k.is_empty());
        assert!(p.s().carpetas.foto.suyas.is_empty());
        assert!(p.s().preferencias.biblioteca.solo_aqui.contains(&en));
        assert!(
            en.join(NOMBRES.lines().next().expect("una")).exists(),
            "sigue donde estaba"
        );
        p.cierra();

        let mut p = Persona::abre();
        p.hasta("siguen al reabrir", |s| {
            s.biblioteca.fichas.len() == 77 && s.biblioteca.colecciones.len() == 2
        });
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.sin_que("vuelve a ofrecer lo que ya está", |s| {
            cerca::dicho(&s.biblioteca.cerca).is_some()
        });
    }
);

recorrido!(
    /// Lo que se hace con un archivo que no bajó la app: verlo, cambiarle el nombre, llevarlo a otra carpeta,
    /// etiquetarlo, tirarlo y devolverlo, analizarlo y compartirlo en casa o con cualquiera.
    con_lo_de_una_carpeta_suya_se_hace_todo,
    || {
        let en = casa().join("Cine de casa");
        let otra = casa().join("Otra");
        std::fs::create_dir_all(&otra).expect("carpeta");
        for nombre in [
            "001 - [UCM] Iron Man (2008).mkv",
            "002 - [UCM] Thor (2011).mkv",
        ] {
            escribir(&en.join(nombre), nombre.as_bytes());
        }
        let mut p = Persona::abre();
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        // Soltándola encima, sin moverla.
        p.suelta_en("biblioteca-cuerpo", &[&en]);
        assert!(matches!(
            &p.s().dialogo,
            Some(Dialogo::Biblioteca(Cuadro::Traer { carpetas: true, .. }))
        ));
        p.pulsa("traer-dejar");
        p.hasta("salen", |s| s.biblioteca.fichas.len() == 2);
        assert!(en.join("001 - [UCM] Iron Man (2008).mkv").exists());

        // Todo lo que se ofrece para uno que no es de ninguna descarga se puede hacer.
        let (id, _) = suya(p.s(), "Iron Man").expect("está");
        let opciones = acciones::opciones(p.s(), &[id]);
        for que in [
            Que::Ver,
            Que::Finder,
            Que::Analizar,
            Que::Nombre,
            Que::Mover,
            Que::Enviar,
            Que::Publicar,
            Que::Coleccion,
            Que::Etiquetas,
            Que::Papelera,
        ] {
            let ofrecida = crate::descarga::ofrece(&opciones, que);
            assert!(ofrecida.is_some(), "falta {que:?}");
        }

        p.rt.update(move |s, tx| acciones::hacer(s, &[id], Que::Ver, tx));
        p.hasta("se abre", |s| s.viendo.is_some() || s.por_abrir.is_some());
        p.rt.update(|s, _| {
            s.por_abrir = None;
            crate::reproduccion::cerrar(s);
        });

        p.rt.update(move |s, _| acciones::llamar(s, id, "Iron Man de Jon").expect("vale"));
        p.hasta("cambia de nombre", |s| {
            suya(s, "Iron Man de Jon.mkv").is_some()
        });
        assert!(en.join("Iron Man de Jon.mkv").exists());

        p.rt.update(move |s, tx| acciones::hacer(s, &[id], Que::Mover, tx));
        p.rt.resolve_file_dialog(Some(otra.clone()))
            .expect("contestar");
        p.hasta("se mueve", |s| {
            s.biblioteca.en_marcha.is_none() && s.biblioteca.vueltas.len() == 2
        });
        assert!(otra.join("Iron Man de Jon.mkv").exists());
        for quedan in [1, 0] {
            p.rt.update(|s, _| acciones::deshacer(s));
            p.hasta("se deshace", |s| {
                s.biblioteca.en_marcha.is_none() && s.biblioteca.vueltas.len() == quedan
            });
        }
        p.hasta("vuelve como estaba", |s| {
            suya(s, "001 - [UCM] Iron Man (2008).mkv").is_some()
        });

        let (id, ruta) = suya(p.s(), "Thor").expect("está");
        p.rt.update(move |s, tx| {
            acciones::hacer(s, &[id], Que::Etiquetas, tx);
            if let Some(Dialogo::Biblioteca(Cuadro::Etiquetas { nueva, .. })) = &mut s.dialogo {
                *nueva = rune::TextEdit::new("Marvel");
            }
            acciones::etiquetar(s);
        });
        let puestas = ruta.clone();
        p.hasta("la etiqueta está en el archivo", move |_| {
            etiquetas::leer(&puestas).contains(&"Marvel".to_owned())
        });
        // Que esté en el archivo no es que esté apuntado para deshacerlo: con el Mac cargado se apuntaba después de la
        // Papelera, y lo que se deshacía era la etiqueta.
        p.hasta("la etiqueta se puede deshacer", |s| {
            s.biblioteca.vueltas.len() == 1
        });

        p.rt.update(move |s, _| acciones::tirar(s, &[id]));
        p.hasta("a la Papelera", |s| {
            suya(s, "Thor").is_none()
                && s.biblioteca.en_marcha.is_none()
                && s.biblioteca.vueltas.len() == 2
        });
        assert!(!ruta.exists());
        p.rt.update(|s, _| acciones::deshacer(s));
        p.hasta("de vuelta", |s| suya(s, "Thor").is_some());
        assert!(ruta.exists());

        p.rt.update(move |s, tx| acciones::hacer(s, &[id], Que::Analizar, tx));
        assert!(
            p.s().dialogo.is_some() || p.s().aviso.is_some(),
            "dice algo del análisis"
        );
        p.rt.update(|s, _| s.dialogo = None);

        // En casa, y con cualquiera por torrent.
        p.rt.update(move |s, tx| acciones::hacer(s, &[id], Que::Enviar, tx));
        assert!(matches!(
            p.s().dialogo,
            Some(Dialogo::Casa(crate::casa::Cuadro::Enviar { .. }))
        ));
        p.rt.update(move |s, tx| acciones::hacer(s, &[id], Que::Publicar, tx));
        assert!(matches!(
            &p.s().dialogo,
            Some(Dialogo::Compartir(Reparto::Elegido { ruta: r, .. })) if *r == ruta
        ));
        p.rt.update(|s, _| crate::runtime::compartir(s));
        p.hasta("se comparte", |s| !s.propias.is_empty());
        p.rt.update(|s, _| s.dialogo = None);
        assert!(ruta.exists(), "se comparte desde donde está");
        // Lo que se comparte desde ahí no se tira sin dejarlo antes, y se dice.
        p.rt.update(move |s, _| acciones::tirar(s, &[id]));
        p.hasta("lo dice", |s| {
            s.aviso
                .as_ref()
                .is_some_and(|a| a.detalle.contains("lo compartes desde ahí"))
        });
        assert!(ruta.exists() && !p.s().yendose.se_van(&[id]));
    }
);
