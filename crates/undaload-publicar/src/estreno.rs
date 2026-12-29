//! Lo que la app se descarga la primera vez y lo que acaba ocupando, con las cifras que enseña ella en la bienvenida. Con
//! esto se comprueba que los documentos dicen lo mismo.

use undaload_brain::significado::Significado;
use undaload_engines::componentes::{GestorComponentes, Ocupa};
use undaload_sistema::{Arquitectura, SistemaMac, VersionMac};

/// Las dos cifras de un Mac al día y sin nada puesto, separadas por una barra: `700 MB|850 MB`.
pub(crate) fn cuanto_baja() -> String {
    let mac = SistemaMac {
        version: VersionMac::nueva(27, 2, 0),
        arquitectura: Arquitectura::Arm64,
    };
    let programas = GestorComponentes::nuevo("/var/empty")
        .solo_en_carpeta(true)
        .con_sistema(mac)
        .del_estreno();
    let [baja, queda] = Significado::del_estreno(None);
    let todo = programas.y(Ocupa { baja, queda });
    format!("{}|{}", a_bulto(todo.baja), a_bulto(todo.queda))
}

/// Redondea como `undaload_ui::formato::a_bulto`: de 50 en 50 MB, y desde mil, en GB con un decimal.
fn a_bulto(bytes: u64) -> String {
    const PASO: u64 = 50_000_000;
    let megas = (bytes + PASO / 2) / PASO * 50;
    if megas < 1_000 {
        format!("{megas} MB")
    } else {
        format!("{},{} GB", megas / 1_000, megas % 1_000 / 100)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_redondea_como_en_la_bienvenida() {
        let dice = |mb: u64| a_bulto(mb * 1_000_000);
        assert_eq!(dice(701), "700 MB");
        assert_eq!(dice(726), "750 MB");
        assert_eq!(dice(1_093), "1,1 GB");
    }

    #[test]
    fn se_cuenta_lo_que_baja_un_mac_vacio() {
        let dicho = cuanto_baja();
        let (baja, queda) = dicho.split_once('|').expect("dos cifras");
        assert!(
            baja != "0 MB" && queda != "0 MB" && baja != queda,
            "{dicho}"
        );
    }
}
