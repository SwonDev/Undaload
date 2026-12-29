//! Quien pinta las piezas de vidrio en la tarjeta gráfica.
//!
//! Rune deja un hueco en su propia pasada por cada pieza (`El::effect`) y nos da copiado lo que
//! ya hay pintado debajo; aquí se desenfoca y se pinta la pieza. Lo que hay detrás de la ventana
//! no pasa por aquí: lo esmerila macOS y llega por la transparencia.

use rune::compose::paint::AtlasPrepareBefore;
use rune::compose::{CacheTrim, DeviceKey, EffectCompositor, PaintFrame};
use rune::render::{CLIP_WGSL, EffectPhase, EffectSite};
use rune::wgpu;

use super::material::{ALREDEDOR, SIGMA};
use super::video::Debajo;
use super::{MARCA, leer};
use crate::vista::tinta;
use crate::vista::turnos::{Turnos, escribir};

/// Bytes de los datos de una pieza.
const DATOS: usize = 208;
/// Lo desenfocado se guarda reducido; esta es la reducción por cada píxel de un punto.
const REDUCCION: f32 = 4.0;
const TRABAJO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Dibuja la interfaz de Rune con el vidrio dentro.
#[derive(Default)]
pub struct Pintor {
    taller: Option<Taller>,
    /// Lo de los sombreadores que van en la misma pasada.
    tintas: Option<(DeviceKey, tinta::Taller)>,
    /// En el último fotograma había algo que pintar aquí.
    con_algo: bool,
}

impl EffectCompositor for Pintor {
    fn render(&mut self, f: &mut PaintFrame<'_>) {
        let (mut piezas, mut pintadas) = (0, 0);
        for p in f.effect_slots() {
            piezas += u64::from(p.mark == MARCA);
            pintadas += u64::from(p.mark == tinta::MARCA);
        }
        self.con_algo = piezas + pintadas > 0;
        if !self.con_algo {
            f.draw_ui();
            return;
        }
        let clave = f.device_key();
        if self.tintas.as_ref().is_none_or(|(c, _)| *c != clave) {
            self.tintas = Some((clave, tinta::Taller::nuevo(f.device)));
        }
        if self.taller.as_ref().is_none_or(|t| t.clave != clave) {
            self.taller = Some(Taller::nuevo(f.device, clave));
        }
        let (Some(taller), Some((_, tintas))) = (&mut self.taller, &mut self.tintas) else {
            return;
        };
        taller.preparar();
        taller.debajo = (piezas > 0).then(|| Debajo::de(f)).flatten();
        tintas.preparar(f);
        let (device, queue, limpio) = (f.device, f.queue, f.clear_color());
        if piezas > 0 {
            f.prepare_ui();
        } else {
            como_sin_huecos(f);
        }
        f.ui.draw_with_backdrop(f.encoder, f.target, limpio, &mut |fase, sitio| {
            if sitio.mark == tinta::MARCA {
                if let EffectPhase::Draw(pasada) = fase {
                    tintas.pintar(device, queue, pasada, sitio);
                }
                return;
            }
            if sitio.mark != MARCA {
                return;
            }
            match fase {
                EffectPhase::Backdrop(encoder) => {
                    taller.desenfocar(device, queue, encoder, sitio);
                }
                EffectPhase::Draw(pasada) => taller.pintar(device, queue, pasada, sitio),
            }
        });
        // El fotograma es de mpv: no se retiene hasta el siguiente.
        taller.debajo = None;
        if tintas.compilando() {
            f.request_redraw();
        }
    }

    fn release_gpu(&mut self) {
        self.taller = None;
        self.tintas = None;
    }

    fn trim_caches(&mut self, recorte: CacheTrim) -> bool {
        // En reposo no se redibuja: las texturas de trabajo sobran hasta el próximo fotograma.
        if matches!(recorte, CacheTrim::Active) {
            return false;
        }
        let laminas = self.tintas.as_mut().is_some_and(|(_, t)| t.soltar());
        self.taller
            .as_mut()
            .is_some_and(|t| t.trabajo.take().is_some())
            || laminas
    }

    fn draws_own(&self) -> bool {
        self.con_algo
    }
}

/// Prepara la ventana como [`PaintFrame::draw_ui`]. `prepare_ui` redondea los colores de otra manera, y el texto cambia
/// en una o dos partes de 255: con vidrio en pantalla siempre ha sido así, y sin él no.
fn como_sin_huecos(f: &mut PaintFrame<'_>) {
    f.core.frame.clear_default_ui_prepared();
    f.ui.set_fade_stops(f.core.fade_stops());
    f.ui.set_effect_backdrops(f.core.effect_backdrops());
    f.ui.set_spatial_nodes(f.core.spatial_nodes());
    let antes = AtlasPrepareBefore::capture(f.core);
    let suyo = f.core.paint_buffers_mut();
    f.ui.prepare_ui(f.device, f.queue, suyo.atlas, suyo.instances, f.size);
    antes.invalidate_if_evicted(f.core);
}

struct Tuberia {
    formato: wgpu::TextureFormat,
    /// Con el fondo copiado se escribe tal cual; sin él, encima de lo que haya.
    sobre_fondo: wgpu::RenderPipeline,
    a_ciegas: wgpu::RenderPipeline,
}

/// Dos texturas reducidas entre las que se desenfoca.
struct Trabajo {
    lado: [u32; 2],
    vistas: [wgpu::TextureView; 2],
}

struct Taller {
    clave: DeviceKey,
    modulo: wgpu::ShaderModule,
    molde: wgpu::BindGroupLayout,
    disposicion: wgpu::PipelineLayout,
    reducir: wgpu::RenderPipeline,
    horizontal: wgpu::RenderPipeline,
    vertical: wgpu::RenderPipeline,
    tuberias: Vec<Tuberia>,
    lineal: wgpu::Sampler,
    datos: Turnos<wgpu::Buffer>,
    fotograma: u64,
    /// Pieza cuyo fondo está desenfocado ahora mismo y sus datos.
    ultima: Option<(u32, wgpu::Buffer)>,
    trabajo: Option<Trabajo>,
    /// El vídeo que se ve por un hueco en este fotograma.
    debajo: Option<Debajo>,
    vacio: wgpu::TextureView,
}

fn textura(device: &wgpu::Device, lado: [u32; 2], nombre: &'static str) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(nombre),
            size: wgpu::Extent3d {
                width: lado[0],
                height: lado[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TRABAJO,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn reservar(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vidrio: datos"),
        size: DATOS as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn tuberia(
    device: &wgpu::Device,
    modulo: &wgpu::ShaderModule,
    disposicion: &wgpu::PipelineLayout,
    [vertices, puntos]: [&'static str; 2],
    formato: wgpu::TextureFormat,
    mezcla: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(puntos),
        layout: Some(disposicion),
        vertex: wgpu::VertexState {
            module: modulo,
            entry_point: Some(vertices),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: modulo,
            entry_point: Some(puntos),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: formato,
                blend: mezcla,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Taller {
    fn nuevo(device: &wgpu::Device, clave: DeviceKey) -> Self {
        let modulo = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vidrio"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{CLIP_WGSL}\n{}", include_str!("vidrio.wgsl")).into(),
            ),
        });
        let imagen = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let molde = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vidrio"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                imagen(1),
                imagen(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                imagen(4),
            ],
        });
        let disposicion = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vidrio"),
            bind_group_layouts: &[Some(&molde)],
            immediate_size: 0,
        });
        let pasada = |puntos| {
            tuberia(
                device,
                &modulo,
                &disposicion,
                ["vs_trabajo", puntos],
                TRABAJO,
                None,
            )
        };
        Self {
            clave,
            reducir: pasada("fs_reducir"),
            horizontal: pasada("fs_horizontal"),
            vertical: pasada("fs_vertical"),
            tuberias: Vec::new(),
            lineal: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vidrio"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            datos: Turnos::default(),
            fotograma: 0,
            ultima: None,
            trabajo: None,
            debajo: None,
            vacio: textura(device, [1, 1], "vidrio: vacío"),
            modulo,
            molde,
            disposicion,
        }
    }

    fn preparar(&mut self) {
        self.fotograma += 1;
        self.ultima = None;
    }

    /// Escribe los datos de la pieza y devuelve dónde quedan.
    fn anotar(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        s: &EffectSite<'_>,
        medidas: &Medidas,
    ) -> wgpu::Buffer {
        let i = s.instance;
        let [ox, oy] = s.origin;
        let v = leer(s.data);
        let radio = i.radii.iter().fold(0.0_f32, |m, r| m.max(r.abs())) / s.scale.max(0.01);
        let corto = i.rect[2].min(i.rect[3]) / s.scale.max(0.01);
        let cara = v.cara(corto, radio.min(corto * 0.5), s.opacity);
        let mut filo = cara.filo;
        filo[1] *= s.scale;
        let mut d = [0.0_f32; DATOS / 4];
        d[0..4].copy_from_slice(&[i.rect[0] - ox, i.rect[1] - oy, i.rect[2], i.rect[3]]);
        d[4..8].copy_from_slice(&i.radii);
        d[8..12].copy_from_slice(&[
            i.clip[0] - ox,
            i.clip[1] - oy,
            i.clip[2] - ox,
            i.clip[3] - oy,
        ]);
        d[12..16].copy_from_slice(&i.fade.map(f32::from_bits));
        d[16..20].copy_from_slice(&medidas.zona);
        d[20..24].copy_from_slice(&[
            s.size[0] as f32,
            s.size[1] as f32,
            medidas.reduccion,
            s.scale,
        ]);
        d[24..28].copy_from_slice(&cara.tono);
        d[28..32].copy_from_slice(&cara.tinte);
        d[32..36].copy_from_slice(&filo);
        d[36..38].copy_from_slice(&v.lectura);
        d[38..40].copy_from_slice(&v.escritorio);
        d[40..44].copy_from_slice(&[
            cara.cobertura,
            SIGMA * s.scale / medidas.reduccion,
            f32::from(u8::from(s.srgb_blend)),
            f32::from(u8::from(s.backdrop.is_none())),
        ]);
        let lado = self.trabajo.as_ref().map_or([1, 1], |t| t.lado);
        d[44..46].copy_from_slice(&lado.map(|n| n as f32));
        if let Some(Debajo {
            hueco: [x, y, ancho, alto],
            ..
        }) = self.debajo
        {
            d[48..52].copy_from_slice(&[x - ox, y - oy, ancho, alto]);
        }
        let mut bytes = [0_u8; DATOS];
        for (trozo, n) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(d) {
            *trozo = n.to_ne_bytes();
        }
        let datos = self.datos.tomar(self.fotograma, || reservar(device));
        escribir(device, queue, datos, &bytes);
        datos.clone()
    }

    fn atar(
        &self,
        device: &wgpu::Device,
        datos: &wgpu::Buffer,
        fondo: &wgpu::TextureView,
        borroso: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vidrio"),
            layout: &self.molde,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: datos,
                        offset: 0,
                        size: wgpu::BufferSize::new(DATOS as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(fondo),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(borroso),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.lineal),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(
                        self.debajo.as_ref().map_or(&self.vacio, |d| &d.vista),
                    ),
                },
            ],
        })
    }

    /// Reduce y desenfoca lo que hay detrás de la pieza.
    fn desenfocar(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        s: &EffectSite<'_>,
    ) {
        let Some(fondo) = s.backdrop else { return };
        let medidas = Medidas::de(s);
        let [ancho, alto] = medidas.lado();
        if self
            .trabajo
            .as_ref()
            .is_none_or(|t| t.lado[0] < ancho || t.lado[1] < alto)
        {
            let antes = self.trabajo.as_ref().map_or([0, 0], |t| t.lado);
            // De 32 en 32, para que una pieza que crece no estrene textura en cada fotograma.
            let lado = [
                ancho.max(antes[0]).next_multiple_of(32),
                alto.max(antes[1]).next_multiple_of(32),
            ];
            self.trabajo = Some(Trabajo {
                lado,
                vistas: [
                    textura(device, lado, "vidrio: borroso"),
                    textura(device, lado, "vidrio: a medias"),
                ],
            });
        }
        let datos = self.anotar(device, queue, s, &medidas);
        self.ultima = Some((s.index, datos.clone()));
        let Some(t) = &self.trabajo else { return };
        let [borroso, medias] = &t.vistas;
        for (tuberia, origen, destino) in [
            (&self.reducir, &self.vacio, borroso),
            (&self.horizontal, borroso, medias),
            (&self.vertical, medias, borroso),
        ] {
            let atado = self.atar(device, &datos, fondo, origen);
            let mut pasada = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vidrio: desenfoque"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: destino,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pasada.set_scissor_rect(0, 0, ancho, alto);
            pasada.set_pipeline(tuberia);
            pasada.set_bind_group(0, &atado, &[]);
            pasada.draw(0..3, 0..1);
        }
    }

    fn pintar(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pasada: &mut wgpu::RenderPass<'_>,
        s: &EffectSite<'_>,
    ) {
        if s.opacity <= 0.0 {
            return;
        }
        let datos = match &self.ultima {
            Some((pieza, datos)) if *pieza == s.index && s.backdrop.is_some() => datos.clone(),
            _ => self.anotar(device, queue, s, &Medidas::de(s)),
        };
        if !self.tuberias.iter().any(|t| t.formato == s.format) {
            let hacer = |mezcla| {
                tuberia(
                    device,
                    &self.modulo,
                    &self.disposicion,
                    ["vs_pieza", "fs_pieza"],
                    s.format,
                    mezcla,
                )
            };
            self.tuberias.push(Tuberia {
                formato: s.format,
                sobre_fondo: hacer(None),
                a_ciegas: hacer(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            });
        }
        let Some(t) = self.tuberias.iter().find(|t| t.formato == s.format) else {
            return;
        };
        let borroso = self.trabajo.as_ref().map_or(&self.vacio, |t| &t.vistas[0]);
        let (tuberia, atado) = match s.backdrop {
            Some(fondo) => (&t.sobre_fondo, self.atar(device, &datos, fondo, borroso)),
            None => (
                &t.a_ciegas,
                self.atar(device, &datos, &self.vacio, &self.vacio),
            ),
        };
        pasada.set_pipeline(tuberia);
        pasada.set_bind_group(0, &atado, &[]);
        pasada.draw(0..4, 0..1);
    }
}

/// Qué trozo del fondo se lee y cuánto se reduce.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Medidas {
    zona: [f32; 4],
    reduccion: f32,
}

impl Medidas {
    fn de(s: &EffectSite<'_>) -> Self {
        Self::nuevas(s.instance.rect, s.origin, s.size, s.scale).sin_lo_cortado(
            s.instance.rect,
            s.instance.clip,
            s.origin,
        )
    }

    /// Si algo corta la pieza, como al irse por un borde, de ese lado no hay fondo copiado: leerlo daría una mancha
    /// negra. Los lados enteros se quedan como están.
    fn sin_lo_cortado(mut self, caja: [f32; 4], recorte: [f32; 4], origen: [f32; 2]) -> Self {
        for eje in 0..2 {
            let (desde, hasta) = (caja[eje], caja[eje] + caja[eje + 2]);
            let [x0, x1] = [self.zona[eje], self.zona[eje + 2]];
            if recorte[eje] > desde {
                self.zona[eje] = x0.max((recorte[eje] - origen[eje]).ceil()).min(x1 - 1.0);
            }
            if recorte[eje + 2] < hasta {
                let tope = (recorte[eje + 2] - origen[eje]).floor();
                self.zona[eje + 2] = x1.min(tope).max(self.zona[eje] + 1.0);
            }
        }
        self
    }

    fn nuevas(caja: [f32; 4], origen: [f32; 2], destino: [u32; 2], escala: f32) -> Self {
        // Siempre par: el bloque se lee de dos en dos píxeles.
        let reduccion = ((REDUCCION * escala * 0.5).round() * 2.0).clamp(2.0, 16.0);
        let aire = ALREDEDOR * escala;
        let (x, y) = (caja[0] - origen[0], caja[1] - origen[1]);
        let (ancho, alto) = (destino[0] as f32, destino[1] as f32);
        // En múltiplos de la reducción: si la pieza se mueve, el desenfoque no tiembla.
        let baja = |v: f32, tope: f32| {
            ((v / reduccion).floor() * reduccion).clamp(0.0, (tope - 1.0).max(0.0))
        };
        let zona = [baja(x - aire, ancho), baja(y - aire, alto)];
        Self {
            zona: [
                zona[0],
                zona[1],
                (x + caja[2] + aire).ceil().clamp(zona[0] + 1.0, ancho),
                (y + caja[3] + aire).ceil().clamp(zona[1] + 1.0, alto),
            ],
            reduccion,
        }
    }

    /// Téxeles que ocupa reducido.
    fn lado(&self) -> [u32; 2] {
        let [x0, y0, x1, y1] = self.zona;
        [x1 - x0, y1 - y0].map(|n| (n / self.reduccion).ceil().max(1.0) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_una_pieza_cortada_no_se_lee_lo_que_no_hay() {
        let caja = [400.0, 300.0, 600.0, 200.0];
        let entera = Medidas::nuevas(caja, [0.0; 2], [2240, 1480], 2.0);
        // Con sitio de sobra, o a ras de su borde, no cambia nada.
        for recorte in [[0.0, 0.0, 2240.0, 1480.0], [400.0, 300.0, 1000.0, 500.0]] {
            assert_eq!(entera.sin_lo_cortado(caja, recorte, [0.0; 2]), entera);
        }
        let derecha = entera.sin_lo_cortado(caja, [0.0, 0.0, 800.0, 1480.0], [0.0; 2]);
        assert_eq!(derecha.zona, [320.0, 216.0, 800.0, 580.0]);
        let fuera = entera.sin_lo_cortado(caja, [0.0, 0.0, 10.0, 1480.0], [0.0; 2]);
        assert!(fuera.zona[0] < fuera.zona[2], "nunca queda en nada");
    }

    #[test]
    fn la_zona_leida_no_se_sale_y_no_tiembla() {
        let destino = [2240, 1480];
        let quieta = Medidas::nuevas([400.0, 300.0, 600.0, 200.0], [0.0; 2], destino, 2.0);
        assert_eq!(quieta.reduccion, 8.0);
        assert_eq!(quieta.zona, [320.0, 216.0, 1080.0, 580.0]);
        assert_eq!(quieta.lado(), [95, 46]);
        let movida = Medidas::nuevas([403.0, 303.0, 600.0, 200.0], [0.0; 2], destino, 2.0);
        assert_eq!(movida.zona[..2], quieta.zona[..2], "la rejilla no se mueve");
        for caja in [
            [-300.0, -300.0, 100.0, 100.0],
            [2230.0, 1470.0, 900.0, 900.0],
            [0.0, 0.0, 9000.0, 9000.0],
        ] {
            let [x0, y0, x1, y1] = Medidas::nuevas(caja, [0.0; 2], destino, 2.0).zona;
            assert!(x0 >= 0.0 && y0 >= 0.0 && x0 < x1 && y0 < y1);
            assert!(x1 <= 2240.0 && y1 <= 1480.0);
        }
    }
}
