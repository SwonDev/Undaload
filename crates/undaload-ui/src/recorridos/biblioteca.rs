//! Lo que se hace con lo que ya se tiene: llevarlo a otro disco y saber de qué va.

use std::path::Path;

use rune::Key;

use super::{OTRO_DISCO, Persona, bloquear, casa, con_ajustes, escribir, internet, recorrido};
use crate::preferencias::Preferencias;
use crate::state::{Pantalla, State};

/// Lo que se ve en una carpeta.
fn lo_que_hay(carpeta: &Path) -> Vec<String> {
    let dentro = std::fs::read_dir(carpeta).expect("carpeta").flatten();
    let mut hay: Vec<String> = dentro
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') || n.contains("undaload"))
        .collect();
    hay.sort();
    hay
}

recorrido!(
    /// Una app y un vídeo, a un disco de fuera. Con el vídeo bloqueado no se mueve ninguno y se dice. Con algo
    /// bloqueado dentro de la app se mueve entera: allí está todo y aquí no queda ni un resto.
    llevar_a_otro_disco,
    otro_disco = true,
    || {
        let bajadas = casa().join("Downloads/Undaload");
        let (app, video) = (bajadas.join("Prueba.app"), bajadas.join("Atado.mkv"));
        let dentro = Path::new("Contents/MacOS/prueba");
        escribir(&app.join("Contents/Info.plist"), b"<plist/>");
        escribir(&app.join(dentro), &[3; 200_000]);
        escribir(&video, &[4; 300_000]);
        bloquear(&app.join(dentro), true);
        bloquear(&video, true);
        let disco = casa().join(OTRO_DISCO);
        let mut p = Persona::abre();
        p.hasta("salen los dos", |s| s.biblioteca.fichas.len() == 2);
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        let mover = |p: &mut Persona| {
            p.elige_todo(2);
            p.rt.update(|s, _| s.biblioteca.ultimo = None);
            p.con_opcion('v');
            assert!(p.rt.file_dialog().is_some(), "{:?}", p.dichos());
            p.rt.resolve_file_dialog(Some(casa().join(OTRO_DISCO)))
                .expect("contestar");
            // Puede empezar y acabar en el mismo fotograma: se espera a que haya un resultado.
            p.hasta("acaba", |s| s.biblioteca.ultimo.is_some());
        };

        mover(&mut p);
        let dichos = p.dichos();
        assert!(dichos.iter().any(|d| d.contains("Atado")), "{dichos:?}");
        assert_eq!(lo_que_hay(&bajadas), ["Atado.mkv", "Prueba.app"]);
        assert_eq!(lo_que_hay(&disco), [""; 0]);
        assert_eq!(
            std::fs::read(app.join(dentro)).expect("sigue").len(),
            200_000
        );

        bloquear(&video, false);
        bloquear(&app.join(dentro), true);
        mover(&mut p);
        assert_eq!(lo_que_hay(&bajadas), [""; 0], "{:?}", p.dichos());
        assert_eq!(lo_que_hay(&disco), ["Atado.mkv", "Prueba.app"]);
        let suyo = disco.join("Prueba.app");
        assert_eq!(
            std::fs::read(suyo.join(dentro)).expect("está"),
            [3; 200_000]
        );
        assert!(suyo.join("Contents/Info.plist").exists());
        p.hasta("la Biblioteca sabe dónde están", |s| {
            let suyas = &s.biblioteca.fichas;
            suyas.len() == 2
                && suyas
                    .iter()
                    .all(|f| f.e.ruta.starts_with(casa().join(OTRO_DISCO)))
        });
    }
);

/// ¿Ha salido del Mac el título de lo que ya se tenía?
fn ha_salido(titulo: &str) -> bool {
    let pedidas = internet::pedidas();
    pedidas.iter().any(|u| u.to_lowercase().contains(titulo))
}

recorrido!(
    /// De lo que ya se tenía no sale ni un título hasta que se dice que sí. Un «No» vale también al reabrir, y se
    /// puede cambiar en Ajustes. Lo de adultos no sale nunca.
    lo_propio_no_sale_sin_permiso,
    || {
        let bajadas = casa().join("Downloads/Undaload");
        escribir(&bajadas.join("Metropolis (1927).mkv"), &[1; 4_000]);
        escribir(&bajadas.join("Horny in January (2020).mkv"), &[2; 4_000]);
        con_ajustes(|p| assert_eq!(p.fichas_de_lo_mio, None));
        let ofrece = |s: &State| crate::biblioteca::averiguar::se_ofrece(s) == Some(1);
        let mut p = Persona::abre();
        p.hasta("salen los dos", |s| s.biblioteca.fichas.len() == 2);
        p.rt.update(|s, _| s.ir_a(Pantalla::Biblioteca));
        p.hasta("se ofrece", ofrece);
        p.sin_que("sale sin permiso", |_| ha_salido("metropolis"));
        p.pulsa("fichas-no");
        p.sin_que("sale después de un no", |s| {
            ofrece(s) || ha_salido("metropolis")
        });
        p.cierra();

        let mut p = Persona::abre();
        p.hasta("salen los dos", |s| s.biblioteca.fichas.len() == 2);
        p.sin_que("se olvida del no", |s| ofrece(s) || ha_salido("metropolis"));
        p.rt.update(|s, _| s.ir_a(Pantalla::Ajustes));
        p.mira();
        p.rt.click_by_role("textbox", "Buscar un ajuste");
        p.rt.paste("ya tenías");
        p.mira();
        p.rt.click_by_role("switch", "Preguntar por las que ya tenías");
        p.hasta("se pregunta", |_| ha_salido("metropolis"));
        assert!(!ha_salido("horny"));
        p.tecla(Key::Escape);
        p.cierra();
        let ruta = super::datos().join("ajustes.json");
        let guardado = Preferencias::guardadas(&ruta).expect("ajustes");
        assert_eq!(guardado.fichas_de_lo_mio, Some(true));
    }
);
