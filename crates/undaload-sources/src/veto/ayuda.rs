//! Con quién se puede hablar, según el país del Mac. Se ofrece debajo de [`super::NO`] cuando se para una búsqueda
//! escrita por la persona: sin acusar, que podría haberse parado por error.
//!
//! Solo están los países en los que se ha leído el teléfono en su página oficial; en los demás no se dice nada. No sale
//! nada del Mac: ni se llama ni se apunta que se ha enseñado.

/// Un servicio oficial de ayuda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ayuda {
    /// El país, con las dos letras de su código.
    pub pais: &'static str,
    pub telefono: &'static str,
    /// Quién atiende, como se llama él.
    pub quien: &'static str,
    /// La página en la que se ha leído, el 27 de diciembre de 2026.
    pub web: &'static str,
}

const AYUDAS: [Ayuda; 6] = [
    Ayuda {
        pais: "ES",
        telefono: "017",
        quien: "INCIBE",
        web: "https://www.incibe.es/linea-de-ayuda-en-ciberseguridad",
    },
    Ayuda {
        pais: "MX",
        telefono: "088",
        quien: "Guardia Nacional",
        web: "https://www.gob.mx/gncertmx/articulos/en-caso-de-ser-victima-de-algun-ciberdelito-llama-al-088-atencion-ciudadana-399697",
    },
    Ayuda {
        pais: "AR",
        telefono: "137",
        quien: "Ministerio de Justicia",
        web: "https://www.argentina.gob.ar/justicia/violencia-familiar-sexual",
    },
    Ayuda {
        pais: "GB",
        telefono: "0808 1000 900",
        quien: "Stop It Now",
        web: "https://www.stopitnow.org.uk/helpline/",
    },
    Ayuda {
        pais: "US",
        telefono: "1-800-422-4453",
        quien: "Childhelp",
        web: "https://childhelphotline.org/",
    },
    Ayuda {
        pais: "CN",
        telefono: "12355",
        quien: "青少年服务台",
        web: "https://www.gqt.org.cn/xxgk/zdgz/202209/t20220921_789696.htm",
    },
];

/// La de ese país: «ES», «es» o una región entera, como «es_ES» o «zh-Hans-CN».
#[must_use]
pub fn de_su_pais(region: &str) -> Option<&'static Ayuda> {
    // «es_ES@currency=EUR»: lo de detrás no dice el país.
    let pais = region.split(['@', '.']).next()?.rsplit(['_', '-']).next()?;
    AYUDAS.iter().find(|a| a.pais.eq_ignore_ascii_case(pais))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_pais_da_la_suya_y_los_demas_ninguna() {
        for (region, telefono) in [
            ("ES", "017"),
            ("es_ES", "017"),
            ("ca_ES@currency=EUR", "017"),
            ("en-GB", "0808 1000 900"),
            ("en_US.UTF-8", "1-800-422-4453"),
            ("zh-Hans-CN", "12355"),
            ("es-MX", "088"),
            ("es_AR", "137"),
        ] {
            assert_eq!(
                de_su_pais(region).map(|a| a.telefono),
                Some(telefono),
                "{region}"
            );
        }
        for region in ["FR", "es_419", "", "zh-Hant-TW", "de_DE"] {
            assert_eq!(de_su_pais(region), None, "{region}");
        }
    }

    #[test]
    fn todas_dicen_a_quien_se_llama_y_donde_se_ha_leido() {
        for a in &AYUDAS {
            assert!(
                a.web.starts_with("https://") && !a.quien.is_empty(),
                "{}",
                a.pais
            );
            assert!(
                a.telefono
                    .chars()
                    .all(|c| c.is_ascii_digit() || " -".contains(c)),
                "{}",
                a.pais
            );
        }
    }
}
