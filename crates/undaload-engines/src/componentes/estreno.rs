//! Lo que la app se descarga sola la primera vez que se abre, y lo que acaba ocupando. Sale del tamaño de cada paquete, el
//! que se va a pedir en este Mac: al cambiar de versión cambia la cuenta.

use super::*;

/// Lo que se descarga y lo que ocupa ya puesto, en bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ocupa {
    /// Lo que se descarga.
    pub baja: u64,
    /// Lo que queda en el disco.
    pub queda: u64,
}

impl Ocupa {
    /// Las dos juntas.
    #[must_use]
    pub fn y(self, otra: Self) -> Self {
        Self {
            baja: self.baja + otra.baja,
            queda: self.queda + otra.queda,
        }
    }
}

/// De la lista de virus no se sabe lo que ocupa hasta que se pide, y crece poco a poco. Medida el 27 y el 28 de
/// diciembre de 2026: 89,1 MB la grande, 23,4 la de cada día y 0,3 la otra.
const LISTA_DE_VIRUS: u64 = 113_000_000;

/// Lo que ocupa desde la primera renovación, a las 24 horas: `freshclam` deja sin comprimir la de cada día, y son 86,3 MB.
const LISTA_RENOVADA: u64 = 176_000_000;

/// Lo que ocupa puesta, por cada cien que ocupa su paquete. Medido el 27 de diciembre de 2026 instalándolas de cero.
fn crece(pieza: Pieza) -> u64 {
    match pieza {
        Pieza::Amule => 156,
        // Del paquete solo se queda el antivirus, sin el resto de sus programas.
        Pieza::Clamav => 42,
        Pieza::SieteZip => 310,
        // Con la copia que se ve dentro de la ventana.
        Pieza::Mpv => 448,
        _ => 200,
    }
}

impl GestorComponentes {
    /// Lo que se descarga para poner `componente`, en bytes. De la lista de virus es un cálculo.
    #[must_use]
    pub fn lo_que_baja(&self, componente: Componente) -> u64 {
        let Some(pieza) = Self::pieza_de(componente) else {
            return LISTA_DE_VIRUS;
        };
        let partes = self.elegida(pieza).map_or(Vec::new(), |e| e.partes);
        // ffmpeg y ffprobe van juntos en la lista, y se ponen de uno en uno.
        let suya = match componente {
            Componente::Conversor => partes.first(),
            Componente::Medidor => partes.get(1),
            Componente::Ojos => {
                return partes.iter().map(|p| p.bytes).sum::<u64>() + Self::bytes_de_letras();
            }
            _ => return partes.iter().map(|p| p.bytes).sum(),
        };
        suya.map_or(0, |p| p.bytes)
    }

    /// Lo que falta por poner de lo que se prepara solo al abrir la app. Lo que no va en este Mac o no quiere la persona no
    /// cuenta; lo de vídeo tampoco, que espera al primero que se pida.
    #[must_use]
    pub fn del_estreno(&self) -> Ocupa {
        let suyas: [(Componente, &[Pieza]); 3] = [
            (Componente::Amule, &[Pieza::Amule]),
            (Componente::Antivirus, &[Pieza::Clamav, Pieza::SieteZip]),
            (Componente::Reproductor, &[Pieza::Mpv]),
        ];
        let falta = |c: Componente| {
            !self.sobra(c) && self.incompatible(c).is_none() && self.detectar(c).is_none()
        };
        let mut todo = Ocupa::default();
        for (_, piezas) in suyas.iter().filter(|(c, _)| falta(*c)) {
            for &pieza in *piezas {
                let baja = self.elegida(pieza).map_or(0, |e| e.bytes());
                todo = todo.y(Ocupa {
                    baja,
                    queda: baja * crece(pieza) / 100,
                });
            }
        }
        if falta(Componente::Firmas) {
            todo = todo.y(Ocupa {
                baja: LISTA_DE_VIRUS,
                queda: LISTA_RENOVADA,
            });
        }
        for componente in Componente::DE_FONDO.into_iter().filter(|c| falta(*c)) {
            let baja = self.lo_que_baja(componente);
            let pieza = Self::pieza_de(componente).map_or(200, crece);
            todo = todo.y(Ocupa {
                baja,
                queda: baja * pieza / 100,
            });
        }
        todo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn la_cuenta_sale_de_los_paquetes_de_este_mac_y_de_lo_que_falta() {
        let dir = std::env::temp_dir().join(format!("undaload-estreno-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mac = SistemaMac {
            version: VersionMac::nueva(27, 2, 0),
            arquitectura: Arquitectura::Arm64,
        };
        let gestor = GestorComponentes::nuevo(&dir)
            .solo_en_carpeta(true)
            .con_sistema(mac);
        let paquetes = artefacto_amule_oficial().bytes
            + artefacto_clamav_oficial().bytes
            + seleccionar_7zz(mac).bytes
            + seleccionar_mpv(mac).expect("va").bytes;
        let todo = gestor.del_estreno();
        // Lo que viene detrás, que es lo de Undine.
        let detras = Componente::DE_FONDO.map(|c| gestor.lo_que_baja(c));
        assert!(detras.iter().all(|b| *b > MIB), "{detras:?}");
        let detras: u64 = detras.iter().sum();
        assert_eq!(todo.baja, paquetes + LISTA_DE_VIRUS + detras);
        // Lo que ocupaban al instalarlas de verdad: 94, 65, 3 y 215 MB, más la lista.
        let medido = 377_000_000 + LISTA_RENOVADA + 2 * detras;
        assert!(todo.queda.abs_diff(medido) < 5 * MIB, "{}", todo.queda);
        // Sin eD2k no se descarga su programa.
        gestor.prescindir(Componente::Amule, true);
        let sin_ed2k = gestor.del_estreno();
        assert_eq!(todo.baja - sin_ed2k.baja, artefacto_amule_oficial().bytes);
        // En uno que no puede con el antivirus, ni él ni su lista.
        let viejo = GestorComponentes::nuevo(&dir)
            .solo_en_carpeta(true)
            .con_sistema(SistemaMac {
                version: VersionMac::nueva(14, 0, 0),
                arquitectura: Arquitectura::Arm64,
            });
        let sin_antivirus = paquetes - artefacto_clamav_oficial().bytes;
        assert!(viejo.del_estreno().baja < sin_antivirus + detras + 5 * MIB);
    }

    /// Mientras algo se descarga se dice cuánto es, venga de donde venga.
    #[test]
    fn de_cada_uno_se_sabe_lo_que_baja() {
        let gestor = GestorComponentes::nuevo("/no/existe").con_sistema(SistemaMac {
            version: VersionMac::nueva(27, 2, 0),
            arquitectura: Arquitectura::Arm64,
        });
        let mac = gestor.sistema_actual();
        for (cual, bytes) in [
            (Componente::Conversor, seleccionar_ffmpeg(mac).bytes),
            (Componente::Medidor, seleccionar_ffprobe(mac).bytes),
            (Componente::Manos, manos::oficial(mac.arquitectura).bytes),
            (Componente::Galerias, bytes_de_galerias()),
            (Componente::Firmas, LISTA_DE_VIRUS),
        ] {
            assert_eq!(gestor.lo_que_baja(cual), bytes, "{cual:?}");
        }
    }

    /// Lo medido envejece: en una carpeta con las piezas ya puestas (`UNDALOAD_PUESTAS`), dice si aún vale.
    #[test]
    #[ignore = "pide la carpeta de datos de una instalación de cero"]
    fn lo_medido_sigue_valiendo() {
        let puestas = PathBuf::from(std::env::var_os("UNDALOAD_PUESTAS").expect("la carpeta"));
        let vacia = std::env::temp_dir().join(format!("undaload-vacia-{}", std::process::id()));
        let cuenta = GestorComponentes::nuevo(vacia)
            .solo_en_carpeta(true)
            .del_estreno();
        fn mide(ruta: &Path) -> u64 {
            let Ok(meta) = ruta.symlink_metadata() else {
                return 0;
            };
            if !meta.is_dir() {
                return meta.len();
            }
            let dentro = std::fs::read_dir(ruta).into_iter().flatten().flatten();
            dentro.map(|e| mide(&e.path())).sum()
        }
        let gestor = GestorComponentes::nuevo(&puestas);
        let detras = [gestor.carpeta_ojos(), gestor.carpeta_apuntes()];
        let primeras = ["amule", "antivirus", "7zz", "reproductor", "firmas"];
        let todas = primeras.iter().map(|c| puestas.join(c)).chain(detras);
        let hay: u64 = todas.map(|c| mide(&c)).sum();
        println!("ocupan {hay}, se cuentan {}", cuenta.queda);
        assert!(hay.abs_diff(cuenta.queda) < cuenta.queda / 10);
    }
}
