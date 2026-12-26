//! Makes a part of the window transparent, whatever was drawn there before.

use iced::Rectangle;
use iced::advanced::graphics::Viewport;
use iced::wgpu;
use iced::widget::shader::{Pipeline, Primitive};

#[derive(Debug)]
pub(crate) struct Hole;

pub(crate) struct Eraser(wgpu::RenderPipeline);

const SHADER: &str = "
@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    // A triangle that covers everything. Iced limits it to the bounds of the hole.
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
@fragment fn fragment() -> @location(0) vec4f {
    return vec4f(0.0);
}";

impl Pipeline for Eraser {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("curiosa-video hole"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("curiosa-video hole"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                // Without blending, the transparent colour replaces what is there.
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        }))
    }
}

impl Primitive for Hole {
    type Pipeline = Eraser;

    fn prepare(
        &self,
        _pipeline: &mut Eraser,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
    }

    fn draw(&self, pipeline: &Eraser, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pass.set_pipeline(&pipeline.0);
        pass.draw(0..3, 0..1);
        true
    }
}
