use std::io::Cursor;

use super::*;

fn de(b: &[u8], nombre: &str) -> Res<Malla> {
    assert!(
        lo_es(&b[..b.len().min(4096)], b.len() as u64, nombre),
        "{nombre}"
    );
    leer(&mut Cursor::new(b.to_vec()), nombre, None)
}

/// Un cubo de lado dos, en STL binario.
fn cubo() -> Vec<u8> {
    let p = |n: usize| [n & 1, n >> 1 & 1, n >> 2 & 1].map(|b| b as f32 * 2.0);
    let caras = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    let mut b = vec![0; 80];
    b.extend((caras.len() as u32).to_le_bytes());
    for c in caras {
        b.extend([0; 12]);
        for v in c {
            for n in p(v) {
                b.extend(n.to_le_bytes());
            }
        }
        b.extend([0; 2]);
    }
    b
}

#[test]
fn todas_dicen_lo_que_miden() {
    let stl = de(&cubo(), "cubo.stl").expect("stl");
    assert_eq!((stl.triangulos(), stl.mide), (12, [2.0; 3]));
    let obj = de(
        b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 1 3 0\nv 0 3 0\nf 1/1 2/2 3/3 -1\n",
        "a.obj",
    )
    .expect("obj");
    assert_eq!((obj.triangulos(), obj.mide), (2, [1.0, 3.0, 0.0]));
    assert_eq!(obj.reparos.len(), 1);
    let ply = de(
        b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 255 0 0\n1 0 0 255 0 0\n0 1 0 255 0 0\n3 0 1 2\n",
        "a.ply",
    )
    .expect("ply");
    assert_eq!(
        (ply.triangulos(), &ply.colores[..]),
        (1, &[[255, 0, 0]][..])
    );
    let datos = "AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAA";
    let gltf = format!(
        r#"{{"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"scale":[2,2,2]}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],"buffers":[{{"byteLength":36,"uri":"data:application/octet-stream;base64,{datos}"}}]}}"#
    );
    let gltf = de(gltf.as_bytes(), "a.gltf").expect("gltf");
    assert_eq!((gltf.triangulos(), gltf.mide), (1, [2.0, 2.0, 0.0]));
}

#[test]
fn lo_roto_no_tumba_ni_se_inventa_nada() {
    let entero = cubo();
    let cortado = &entero[..entero.len() / 2];
    let m = leer(&mut Cursor::new(cortado.to_vec()), "cubo.stl", None).expect("lo que haya");
    assert!(m.triangulos() > 0 && !m.reparos.is_empty());
    // Un índice que no existe quita su cara, no la app.
    assert_eq!(
        de(b"v 0 0 0\nv 1 0 0\nf 1 2 900\n", "a.obj").map(|m| m.triangulos()),
        Ok(0)
    );
    let miente = r#"{"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":4000000000,"type":"VEC3"}],
        "bufferViews":[{"buffer":0}],"buffers":[{"uri":"data:;base64,AAAA"}]}"#;
    assert_eq!(de(miente.as_bytes(), "a.gltf"), Err(Falla::NoEs));
    assert!(leer(&mut Cursor::new(vec![0; 90]), "a.stl", None).is_err());
}

#[test]
fn se_pinta_en_el_centro_y_gira() {
    let m = de(&cubo(), "cubo.stl").expect("stl");
    let mut v = Mirada3d {
        giro: 0.6,
        alza: 0.4,
        cerca: 1.0,
        corre: [0.0; 2],
        ancho: 120,
        alto: 80,
        alambre: false,
        fina: false,
    };
    let mut una = vec![0; 120 * 80 * 4];
    assert!(pintar(&m, &v, &mut una, &|| true));
    let en = |b: &[u8], x: usize, y: usize| b[(y * 120 + x) * 4 + 3];
    assert_eq!((en(&una, 60, 40), en(&una, 1, 1)), (255, 0));
    let mut otra = una.clone();
    v.giro = 1.4;
    assert!(pintar(&m, &v, &mut otra, &|| true));
    assert_ne!(una, otra);
    assert!(!pintar(&m, &v, &mut otra, &|| false), "se deja a medias");
    // Quieta, sus bordes se transparentan en la parte que no es suya, y por dentro es la misma.
    let bordes = |b: &[u8]| b.chunks(4).filter(|p| !matches!(p[3], 0 | 255)).count();
    assert_eq!(bordes(&otra), 0);
    v.fina = true;
    assert!(pintar(&m, &v, &mut otra, &|| true));
    assert!(bordes(&otra) > 60, "{}", bordes(&otra));
    assert_eq!(en(&otra, 60, 40), 255);
    // Cada color va ya multiplicado por su opacidad: así lo espera la ventana.
    assert!(otra.chunks(4).all(|p| p[..3].iter().all(|c| *c <= p[3])));
    v.cerca = f32::NAN;
    assert!(!v.se_entiende());
}

/// El mismo cubo, comprimido por el programa de Google.
const CON_DRACO: &str = "RFJBQ08CAgEBAAAACAwACwEAA68+CgEBEAH/AAABAAkDAAACAQEBAAMDASgBGAMAhLAHJSAEAAAAAAD/BwAAAAAAAAAAAAAAAAAAAAAAQAs=";

#[test]
fn una_escena_comprimida_con_draco_se_ve() {
    let escena = |datos: &str, extension: &str| {
        format!(
            r#"{{"asset":{{"version":"2.0"}},"extensionsRequired":["{extension}"],"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"translation":[1,0,0]}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,
                "extensions":{{"{extension}":{{"bufferView":0,"attributes":{{"POSITION":0}}}}}}}}]}}],
            "accessors":[{{"componentType":5126,"count":8,"type":"VEC3"}},{{"componentType":5123,"count":36,"type":"SCALAR"}}],
            "bufferViews":[{{"buffer":0,"byteLength":80}}],
            "buffers":[{{"byteLength":80,"uri":"data:application/octet-stream;base64,{datos}"}}]}}"#
        )
    };
    let draco = "KHR_draco_mesh_compression";
    let m = de(escena(CON_DRACO, draco).as_bytes(), "cubo.gltf").expect("se ve");
    assert_eq!((m.triangulos(), m.reparos.len()), (12, 0));
    assert!(
        m.mide.iter().all(|n| (n - 2.0).abs() < 0.01),
        "{:?}",
        m.mide
    );
    // Rota, o comprimida de otra forma: ni se cae ni se dice que no es una escena.
    let rota = CON_DRACO.replace("AgEB", "////");
    for otra in [
        escena(&rota, draco),
        escena(CON_DRACO, "EXT_meshopt_compression"),
    ] {
        assert_eq!(de(otra.as_bytes(), "a.gltf"), Err(Falla::SinSoporte));
    }
}

/// Un mundo de los noventa con todo lo que no son caras sueltas: se ve, y cada cosa donde va.
#[test]
fn en_un_mundo_se_ven_los_relieves_las_extrusiones_y_las_lineas() {
    let vrml = |que: &str| de(format!("#VRML V2.0 utf8\n{que}").as_bytes(), "a.wrl");
    let x3d = |que: &str| {
        de(
            format!("<X3D><Scene>{que}</Scene></X3D>").as_bytes(),
            "a.x3d",
        )
    };
    let relieve = "xDimension 3 zDimension 2 xSpacing 5 zSpacing 4 height [0 1 0, 0 2 0]";
    let pico = "crossSection [-1 1, 1 1, 1 -1, -1 -1, -1 1] scale [1 1, 0 0] spine [0 0 0, 0 3 0]";
    for (que, m, caras, mide) in [
        (
            "relieve",
            vrml(&format!(
                "Shape {{ geometry ElevationGrid {{ {relieve} }} }}"
            )),
            4,
            [10.0, 2.0, 4.0],
        ),
        (
            "relieve en X3D",
            x3d(
                "<Shape><ElevationGrid xDimension='3' zDimension='2' xSpacing='5' zSpacing='4' \
                 height='0 1 0 0 2 0'/></Shape>",
            ),
            4,
            [10.0, 2.0, 4.0],
        ),
        (
            "pirámide",
            vrml(&format!("Shape {{ geometry Extrusion {{ {pico} }} }}")),
            12,
            [2.0, 3.0, 2.0],
        ),
        (
            "tubo sin tapas, tumbado",
            x3d("<Shape><Extrusion spine='0 0 0 7 0 0' beginCap='false' endCap='false'/></Shape>"),
            8,
            [7.0, 2.0, 2.0],
        ),
        (
            "la misma caja en dos sitios",
            vrml(
                "Transform { translation -4 0 0 children DEF CAJA Shape { geometry Box { size 2 2 2 } } }\n\
                 Transform { translation 4 0 0 children USE CAJA }",
            ),
            24,
            [10.0, 2.0, 2.0],
        ),
        (
            "la misma en X3D",
            x3d("<Shape DEF='CAJA'><Box size='2 2 2'/></Shape>\
                 <Transform translation='8 0 0'><Shape USE='CAJA'></Shape></Transform>"),
            24,
            [10.0, 2.0, 2.0],
        ),
        (
            "gira desde su centro",
            vrml(
                "Transform { center 5 0 0 rotation 0 0 1 3.14159265 children Shape { \
                 geometry IndexedFaceSet { coord Coordinate { point [0 0 0, 5 0 0, 0 1 0] } \
                 coordIndex [0 1 2 -1] } } }",
            ),
            1,
            [5.0, 1.0, 0.0],
        ),
    ] {
        let m = m.unwrap_or_else(|e| panic!("{que}: {e}"));
        assert_eq!(m.triangulos(), caras, "{que}");
        for (sale, va) in m.mide.into_iter().zip(mide) {
            assert!((sale - va).abs() < 1e-3, "{que}: {:?}", m.mide);
        }
    }
    let lineas = vrml(
        "Shape { appearance Appearance { material Material { emissiveColor 1 0 0 } } \
         geometry IndexedLineSet { coord Coordinate { point [0 0 0, 9 0 0, 9 9 0] } \
         coordIndex [0 1 2 -1] } }",
    )
    .expect("líneas");
    assert_eq!(lineas.triangulos(), 12);
    assert!(lineas.colores.iter().all(|c| *c == [255, 0, 0]));
    assert!((lineas.mide[0] - 9.0).abs() < 0.1 && lineas.mide[2] < 0.1);
    // De lo que no se enseña se avisa; con unas llaves dentro de un texto no se pierde la cuenta.
    let con_texto = vrml(
        "Shape { geometry Text { string \"a } # b\" } } Shape { geometry Sphere { radius 1 } }",
    )
    .expect("esfera");
    assert_eq!((con_texto.reparos.len(), con_texto.mide[1]), (1, 2.0));
}

/// Una pieza que se repite dentro de sí misma, o dentro de otra que se repite, y así.
#[test]
fn un_mundo_que_se_repite_sin_fin_se_deja() {
    let anidado = "<X3D><Group DEF='A'><Group USE='A'/></Group></X3D>";
    assert!(de(anidado.as_bytes(), "a.x3d").is_err());
    let mut doble = "#VRML V2.0 utf8\nDEF A0 Group { children Group { } }\n".to_owned();
    for i in 1..60 {
        let antes = i - 1;
        doble += &format!("DEF A{i} Group {{ children [ USE A{antes} USE A{antes} ] }}\n");
    }
    let empieza = std::time::Instant::now();
    assert_eq!(de(doble.as_bytes(), "a.wrl"), Err(Falla::Demasiado));
    assert!(empieza.elapsed().as_secs() < 30);
}
