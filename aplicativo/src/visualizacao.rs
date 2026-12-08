use std::sync::Arc;

use eframe::{
    egui::{self, epaint::PaintCallbackInfo},
    egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor},
    wgpu,
};
use glam::{Mat4, Vec3};

use crate::malhas::{Malha, Vertice, atingir};

pub const PROFUNDIDADE: u8 = 24;
const DISTANCIA_CAMERA: f32 = 420.0;
const PLANO_PROXIMO: f32 = 1.0;
const PLANO_DISTANTE: f32 = 850.0;

pub struct Camera {
    azimute: f32,
    elevacao: f32,
    altura: f32,
    deslocamento: Vec3,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            azimute: -1.1,
            elevacao: 0.45,
            altura: 173.0,
            deslocamento: Vec3::ZERO,
        }
    }
}

impl Camera {
    pub fn orientar(&mut self, azimute: f32, elevacao: f32) {
        self.azimute = azimute;
        self.elevacao = elevacao;
    }

    pub fn interagir(
        &mut self,
        resposta: &egui::Response,
        centro: Vec3,
        vertices: &[Vertice],
        pincel: bool,
    ) {
        use egui::PointerButton::{Middle, Primary, Secondary};

        let primario = resposta.dragged_by(Primary);
        let modificadores = resposta.ctx.input(|entrada| entrada.modifiers);
        if resposta.dragged_by(Secondary)
            || resposta.dragged_by(Middle)
            || (primario && modificadores.shift)
        {
            self.deslocamento -=
                self.deslocar_na_tela(resposta.drag_delta(), resposta.rect.height());
        } else if primario && (!pincel || modificadores.alt) {
            let delta = resposta.drag_motion();
            self.azimute = (self.azimute - delta.x * 0.009).rem_euclid(std::f32::consts::TAU);
            self.elevacao = (self.elevacao + delta.y * 0.009).clamp(-1.5, 1.5);
        }

        if let Some(cursor) = resposta.hover_pos() {
            let rolagem = resposta.ctx.input(|entrada| entrada.smooth_scroll_delta.y);
            self.zoom(
                cursor - resposta.rect.center(),
                resposta.rect.height(),
                (-rolagem * 0.003).exp(),
            );
        }

        if !pincel
            && resposta.double_clicked_by(Primary)
            && let Some(cursor) = resposta.interact_pointer_pos()
            && let Some((_, ponto)) = self.acertar(centro, resposta.rect, cursor, vertices)
        {
            self.deslocamento = ponto - centro;
        }
    }

    pub fn tamanho_na_tela(&self, milimetros: f32, altura: f32) -> f32 {
        milimetros * altura / self.altura
    }

    pub fn acertar(
        &self,
        centro: Vec3,
        area: egui::Rect,
        cursor: egui::Pos2,
        vertices: &[Vertice],
    ) -> Option<(usize, Vec3)> {
        let direcao = self.direcao();
        let origem = centro
            + self.deslocamento
            + self.deslocar_na_tela(cursor - area.center(), area.height())
            + direcao * (DISTANCIA_CAMERA - PLANO_PROXIMO);
        atingir(vertices, origem, -direcao, PLANO_DISTANTE - PLANO_PROXIMO)
    }

    fn zoom(&mut self, cursor: egui::Vec2, altura_pontos: f32, fator: f32) {
        let nova_altura = (self.altura * fator).clamp(6.0, 340.0);
        if nova_altura != self.altura {
            self.deslocamento +=
                self.deslocar_na_tela(cursor, altura_pontos) * (1.0 - nova_altura / self.altura);
            self.altura = nova_altura;
        }
    }

    pub fn direcao(&self) -> Vec3 {
        let (seno, cosseno) = self.azimute.sin_cos();
        Vec3::new(
            cosseno * self.elevacao.cos(),
            seno * self.elevacao.cos(),
            self.elevacao.sin(),
        )
    }

    pub fn eixos_corte(&self) -> (Vec3, Vec3) {
        let vista = self.direcao();
        let direita = Vec3::Z.cross(vista).normalize();
        (vista.cross(direita).normalize(), vista)
    }

    fn deslocar_na_tela(&self, delta: egui::Vec2, altura_pontos: f32) -> Vec3 {
        let direcao = self.direcao();
        let direita = Vec3::Z.cross(direcao).normalize();
        let cima = direcao.cross(direita);
        (direita * delta.x - cima * delta.y) * (self.altura / altura_pontos.max(1.0))
    }

    pub fn matriz(&self, centro: Vec3, proporcao: f32) -> Mat4 {
        let alvo = centro + self.deslocamento;
        let vista = Mat4::look_at_rh(alvo + self.direcao() * DISTANCIA_CAMERA, alvo, Vec3::Z);
        let meia_altura = self.altura / 2.0;
        let meia_largura = meia_altura * proporcao;
        Mat4::orthographic_rh(
            -meia_largura,
            meia_largura,
            -meia_altura,
            meia_altura,
            PLANO_PROXIMO,
            PLANO_DISTANTE,
        ) * vista
    }
}

const FORMATO_PROFUNDIDADE: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

pub fn desenhar_plano(
    pintor: &egui::Painter,
    area: egui::Rect,
    matriz: Mat4,
    centro: Vec3,
    [x, y]: [f32; 2],
    altura: f32,
) {
    let ponto = |x, y| {
        let projecao = matriz.transform_point3(Vec3::new(centro.x + x, centro.y + y, altura));
        area.center() + egui::vec2(projecao.x * area.width(), -projecao.y * area.height()) * 0.5
    };
    let mut cantos = vec![ponto(-x, -y), ponto(x, -y), ponto(x, y), ponto(-x, y)];
    let lateral = cantos[1] - cantos[0];
    let diagonal = cantos[2] - cantos[0];
    if lateral.x * diagonal.y - lateral.y * diagonal.x < 0.0 {
        cantos.reverse();
    }
    pintor.with_clip_rect(area).add(egui::Shape::convex_polygon(
        cantos,
        egui::Color32::from_rgba_unmultiplied(103, 204, 190, 22),
        egui::Stroke::new(
            1.3,
            egui::Color32::from_rgba_unmultiplied(138, 228, 205, 184),
        ),
    ));
}

pub struct Renderizador {
    pipeline: wgpu::RenderPipeline,
    pipeline_destaque: wgpu::RenderPipeline,
    pipeline_profundidade: wgpu::RenderPipeline,
    matriz: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    layout_textura: wgpu::BindGroupLayout,
    referencia: Option<Referencia>,
    malha_visivel: Option<(wgpu::Buffer, (usize, u64))>,
    malha_original: Option<wgpu::Buffer>,
}

struct Referencia {
    textura: wgpu::TextureView,
    bindings: wgpu::BindGroup,
    tamanho: [u32; 2],
    ultima_cena: Option<([f32; 16], [i32; 4])>,
}

impl Renderizador {
    pub fn instalar(render: &RenderState) {
        let device = &render.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("modelo.wgsl"));
        let atributos = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4];
        let layout_matriz = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout_textura = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout_simples = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout_matriz)],
            immediate_size: 0,
        });
        let layout_destaque = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout_matriz), Some(&layout_textura)],
            immediate_size: 0,
        });
        let alvos = [Some(render.target_format.into())];
        let criar_pipeline = |layout: &wgpu::PipelineLayout, fragmento: Option<&str>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Visualização STL"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertice"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertice>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &atributos,
                    })],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: FORMATO_PROFUNDIDADE,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: fragmento.map(|nome| wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(nome),
                    compilation_options: Default::default(),
                    targets: &alvos,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = criar_pipeline(&layout_simples, Some("fragmento"));
        let pipeline_destaque = criar_pipeline(&layout_destaque, Some("fragmento_com_destaque"));
        let pipeline_profundidade = criar_pipeline(&layout_simples, None);
        let matriz = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Matriz da câmera"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout_matriz,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: matriz.as_entire_binding(),
            }],
        });
        render.renderer.write().callback_resources.insert(Self {
            pipeline,
            pipeline_destaque,
            pipeline_profundidade,
            matriz,
            bindings,
            layout_textura,
            referencia: None,
            malha_visivel: None,
            malha_original: None,
        });
    }
}

impl Referencia {
    fn nova(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, tamanho: [u32; 2]) -> Self {
        let textura = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Profundidade da malha original"),
                size: wgpu::Extent3d {
                    width: tamanho[0],
                    height: tamanho[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMATO_PROFUNDIDADE,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&textura),
            }],
        });
        Self {
            textura,
            bindings,
            tamanho,
            ultima_cena: None,
        }
    }
}

pub struct Desenho {
    matriz: [f32; 16],
    area: egui::Rect,
    capacidade: u64,
    chave: (usize, u64),
    vertices: Arc<[Vertice]>,
    original: Option<Arc<[Vertice]>>,
}

impl Desenho {
    pub fn novo(
        malha: &Malha,
        matriz: Mat4,
        area: egui::Rect,
        capacidade: u64,
        original: Option<&Malha>,
    ) -> Self {
        Self {
            matriz: matriz.to_cols_array(),
            area,
            capacidade,
            chave: (malha.indice, 0),
            vertices: Arc::clone(&malha.vertices),
            original: original.map(|malha| Arc::clone(&malha.vertices)),
        }
    }

    pub fn com_retoques(mut self, vertices: Arc<[Vertice]>, revisao: u64) -> Self {
        self.vertices = vertices;
        self.chave.1 = revisao;
        self
    }
}

impl CallbackTrait for Desenho {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        recursos: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let render = recursos.get_mut::<Renderizador>().unwrap();
        queue.write_buffer(&render.matriz, 0, bytemuck::cast_slice(&self.matriz));
        if render
            .malha_visivel
            .as_ref()
            .is_none_or(|(buffer, _)| buffer.size() < self.capacidade)
        {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Vértices da malha em exibição"),
                size: self.capacidade,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            render.malha_visivel = Some((buffer, (usize::MAX, 0)));
        }
        let (buffer, indice) = render.malha_visivel.as_mut().unwrap();
        if *indice != self.chave {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&self.vertices));
            *indice = self.chave;
        }
        let Some(original) = &self.original else {
            return Vec::new();
        };
        let buffer = render.malha_original.get_or_insert_with(|| {
            use wgpu::util::DeviceExt as _;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Vértices da malha original para o destaque"),
                contents: bytemuck::cast_slice(original),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let viewport = egui::epaint::ViewportInPixels::from_points(
            &self.area,
            screen.pixels_per_point,
            screen.size_in_pixels,
        );
        if viewport.width_px <= 0 || viewport.height_px <= 0 {
            return Vec::new();
        }
        if render
            .referencia
            .as_ref()
            .is_none_or(|r| r.tamanho != screen.size_in_pixels)
        {
            render.referencia = Some(Referencia::nova(
                device,
                &render.layout_textura,
                screen.size_in_pixels,
            ));
        }
        let referencia = render.referencia.as_mut().unwrap();
        let cena = (
            self.matriz,
            [
                viewport.left_px,
                viewport.top_px,
                viewport.width_px,
                viewport.height_px,
            ],
        );
        if referencia.ultima_cena != Some(cena) {
            referencia.ultima_cena = Some(cena);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Desenhar profundidade original"),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &referencia.textura,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_viewport(
                viewport.left_px as f32,
                viewport.top_px as f32,
                viewport.width_px as f32,
                viewport.height_px as f32,
                0.0,
                1.0,
            );
            pass.set_pipeline(&render.pipeline_profundidade);
            pass.set_bind_group(0, &render.bindings, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..original.len() as u32, 0..1);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        recursos: &CallbackResources,
    ) {
        let render = recursos.get::<Renderizador>().unwrap();
        if let Some(referencia) = render
            .referencia
            .as_ref()
            .filter(|_| self.original.is_some())
        {
            pass.set_pipeline(&render.pipeline_destaque);
            pass.set_bind_group(1, &referencia.bindings, &[]);
        } else {
            pass.set_pipeline(&render.pipeline);
        }
        pass.set_bind_group(0, &render.bindings, &[]);
        let (buffer, _) = render.malha_visivel.as_ref().unwrap();
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..self.vertices.len() as u32, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_preserva_o_ponto_sob_o_cursor_ao_atingir_o_limite() {
        let mut camera = Camera::default();
        let centro = Vec3::new(42.0, -3.0, 5.0);
        let cursor = egui::vec2(170.0, -120.0);
        let ponto = centro + camera.deslocar_na_tela(cursor, 720.0);
        let antes = camera.matriz(centro, 1.4).transform_point3(ponto);
        camera.zoom(cursor, 720.0, 0.001);
        let depois = camera.matriz(centro, 1.4).transform_point3(ponto);
        assert!(antes.abs_diff_eq(depois, 0.0001));
        assert_eq!(camera.altura, 6.0);
    }
}
