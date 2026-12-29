//! En qué letras están los nombres de un comprimido antiguo, que no lo dice. Lo usan quien lo enseña y quien lo abre: así
//! sale con el mismo nombre en los dos sitios.

/// Una forma de escribir las letras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Escritura {
    /// Como la llama `tar`.
    pub para_tar: &'static str,
    /// Su número en Windows, que es con el que la conoce macOS.
    pub pagina: u32,
}

/// Con qué codificación se escribieron unos nombres. Un nombre es corto, y adivinar por
/// estadística falla: antes se mira cómo van los bytes. En español o en francés cada letra con tilde va
/// suelta entre letras corrientes; en ruso o en japonés van muchas seguidas.
#[must_use]
pub fn codificacion(nombres: &[&[u8]]) -> Escritura {
    let (mut altos, mut tandas) = (0, 0);
    for n in nombres {
        let mut antes = false;
        for b in *n {
            let alto = *b >= 0x80;
            altos += usize::from(alto);
            tandas += usize::from(alto && !antes);
            antes = alto;
        }
    }
    if altos >= tandas * 2 {
        let mut adivina = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        for n in nombres {
            adivina.feed(n, false);
            adivina.feed(b"\n", false);
        }
        adivina.feed(b"", true);
        let suya = adivina.guess(None, chardetng::Utf8Detection::Deny).name();
        let conocida = [
            ("Shift_JIS", "CP932", 932),
            ("EUC-JP", "EUC-JP", 51932),
            ("GBK", "GBK", 936),
            ("gb18030", "GB18030", 54936),
            ("Big5", "BIG5", 950),
            ("EUC-KR", "CP949", 949),
            ("IBM866", "CP866", 866),
            ("windows-1251", "CP1251", 1251),
            ("KOI8-U", "KOI8-U", 21866),
            ("KOI8-R", "KOI8-R", 20866),
            ("windows-1253", "CP1253", 1253),
            ("windows-1255", "CP1255", 1255),
            ("windows-1256", "CP1256", 1256),
        ];
        if let Some((_, para_tar, pagina)) = conocida.iter().find(|(n, ..)| *n == suya) {
            return Escritura {
                para_tar,
                pagina: *pagina,
            };
        }
    }
    // Las letras que se usan, en la de Windows y en la de MS-DOS, que es la que llevan los ZIP antiguos.
    const DE_WINDOWS: &[u8] = b"\xe1\xe9\xed\xf3\xfa\xf1\xfc\xe0\xe8\xf2\xe7\xea\xe2\xf4\xee\xe3\xf5\xe4\xf6\xdf\xc1\xc9\xcd\xd3\xda\xd1\xdc\xc7\xbf\xa1\xaa\xba\x80\x92\x96";
    const DE_DOS: &[u8] = b"\xa0\x82\xa1\xa2\xa3\xa4\x81\x85\x8a\x95\x87\x88\x83\x93\x8c\xc6\xe4\x84\x94\xe1\xb5\x90\xd6\xe0\xe9\xa5\x9a\x80\xa8\xad\xa6\xa7";
    let suman = |cuales: &[u8]| {
        nombres
            .iter()
            .flat_map(|n| n.iter())
            .filter(|b| **b >= 0x80 && cuales.contains(b))
            .count()
    };
    let (para_tar, pagina) = if suman(DE_WINDOWS) > suman(DE_DOS) {
        ("CP1252", 1252)
    } else {
        ("CP850", 850)
    };
    Escritura { para_tar, pagina }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_adivina_en_que_letras_estan() {
        let casos: [(&[&[u8]], &str); 6] = [
            (&[b"a\xa4o.txt", b"canci\xa2n.txt"], "CP850"),
            (&[b"ni\xf1o.txt", b"canci\xf3n.txt"], "CP1252"),
            (&[b"\xaf\xe0\xa8\xa2\xa5\xe2 \xac\xa8\xe0.txt"], "CP866"),
            (
                &[b"\x93\xfa\x96{\x8c\xea\x82\xcc\x83t\x83@\x83C\x83\x8b.txt"],
                "CP932",
            ),
            (&[b"\xd6\xd0\xce\xc4\xce\xc4\xbc\xfe\xc3\xfb.txt"], "GBK"),
            (&[b"\xef\xf0\xe8\xe2\xe5\xf2 \xec\xe8\xf0.txt"], "CP1251"),
        ];
        for (nombres, esperada) in casos {
            assert_eq!(codificacion(nombres).para_tar, esperada, "{nombres:?}");
        }
    }
}
