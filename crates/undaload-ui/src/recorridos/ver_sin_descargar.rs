//! Ver algo que está en una web y saltar a cualquier sitio, sin tenerlo.

use super::{Persona, internet, recorrido};
use crate::reproduccion::{self, Publicacion};

const LISTA: &str = "#EXTM3U\n#EXT-X-TARGETDURATION:300\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:300,\na.ts\n\
                     #EXTINF:300,\nb.ts\n#EXT-X-ENDLIST\n";

fn abre(p: &mut Persona, url: String) {
    let suya = Publicacion::de_un_archivo(url, "Faros".to_owned(), false);
    reproduccion::ver_en_linea(&mut p.rt.state, suya);
    p.hasta("llega de su web", |s| {
        s.viendo.as_ref().is_some_and(|v| v.ha_llegado())
    });
}

recorrido!(
    /// La app instalada preguntaba si se podía saltar antes de tener lo que lo dice: creía que no, y al pulsar la mitad
    /// de la barra se quedaba esperando a algo que no traía nadie.
    lo_que_se_ve_de_una_web_deja_ir_a_cualquier_sitio,
    || {
        let trozo = vec![0x47; 188 * 20];
        let web = internet::Servidor::nuevo(&[
            ("faro.mp4", &vec![7; 200_000]),
            ("faro.m3u8", LISTA.as_bytes()),
            ("a.ts", &trozo),
            ("b.ts", &trozo),
        ]);
        let mut p = Persona::abre();
        for nombre in ["faro.mp4", "faro.m3u8"] {
            abre(&mut p, web.url(nombre));
            for segundo in [300.0, 20.0, 590.0] {
                reproduccion::ir_a(&mut p.rt.state, segundo, true);
                p.mira();
                let v = p.s().viendo.as_ref().expect("abierto");
                assert_eq!(v.espera_a_que_llegue(), None, "{nombre} por {segundo}");
                assert_eq!(v.ahora(), segundo, "{nombre}");
            }
            assert!(!p.lee("Llegando hasta"));
            reproduccion::cerrar(&mut p.rt.state);
        }
    }
);
