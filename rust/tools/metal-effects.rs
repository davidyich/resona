// Included from gpui_platform_apple 0.3.0/src/metal_renderer.rs.
// Resources stay on the renderer's serial Metal command queue. There are no
// CPU readbacks and the desktop material under the layer is never sampled.
mod effects {
    include!("effects.rs");
}
mod region {
    include!("metal-region.rs");
}
#[cfg(test)]
mod resona_pixels {
    include!("metal-tests.rs");
}

type EffectTexture = Retained<ProtocolObject<dyn MTLTexture>>;
type EffectPipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

struct SurfaceEffects {
    horizontal: EffectPipeline,
    resolve: EffectPipeline,
    pool: Vec<EffectTexture>,
}

// A frame owns unmatched edge captures. A marker pair can span many batches,
// including other masks and passes that paint paths or glyphs.
struct EffectFrame<'a> {
    command: &'a ProtocolObject<dyn MTLCommandBuffer>,
    target: &'a ProtocolObject<dyn MTLTexture>,
    depth: &'a ProtocolObject<dyn MTLTexture>,
    viewport: Size<DevicePixels>,
    depth_scale: f32,
    edges: Vec<(usize, EffectTexture)>,
}

struct EffectPass {
    input: EffectTexture,
    second: EffectTexture,
    // Float4 in resona_strip_fragment and resona_effect_fragment.
    params: [f32; 4],
}

impl SurfaceEffects {
    fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        lib: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let horizontal = build_pipeline_state(
            device,
            lib,
            "resona_horizontal",
            "resona_strip_vertex",
            "resona_strip_fragment",
            MTLPixelFormat::BGRA8Unorm,
            false,
        )?;
        let resolve = build_pipeline_state(
            device,
            lib,
            "resona_resolve",
            "quad_vertex",
            "resona_effect_fragment",
            MTLPixelFormat::BGRA8Unorm,
            false,
        )?;
        Ok(Self {
            horizontal,
            resolve,
            pool: Vec::new(),
        })
    }

    fn texture(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        width: usize,
        height: usize,
        levels: usize,
    ) -> Result<EffectTexture> {
        if let Some(i) = self.pool.iter().rposition(|t| {
            t.width() == width && t.height() == height && t.mipmapLevelCount() == levels
        }) {
            return Ok(self.pool.remove(i));
        }
        let desc = MTLTextureDescriptor::new();
        // SAFETY: Captures are nonempty subrectangles of an existing target.
        unsafe {
            desc.setWidth(width);
            desc.setHeight(height);
            desc.setMipmapLevelCount(levels);
        }
        desc.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        desc.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        desc.setStorageMode(MTLStorageMode::Private);
        device
            .newTextureWithDescriptor(&desc)
            .context("allocating Resona effect texture")
    }

    fn recycle(&mut self, texture: EffectTexture) {
        // Bound retained memory while resizing. Metal keeps a reference to
        // any discarded texture until the last command using it completes.
        self.pool.push(texture);
        let mut pixels = 0;
        let mut keep = 0;
        for tex in self.pool.iter().rev().take(16) {
            let area = tex.width() * tex.height();
            pixels += if tex.mipmapLevelCount() > 1 {
                area * 4 / 3
            } else {
                area
            };
            if pixels > 16 * 1024 * 1024 {
                break;
            }
            keep += 1;
        }
        self.pool.drain(..self.pool.len() - keep);
    }

    fn capture(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        frame: &mut EffectFrame<'_>,
        scene: &Scene,
        index: usize,
        code: u32,
    ) -> Result<Option<EffectPass>> {
        let quad = &scene.quads[index];
        let bounds = quad.bounds;
        let scale = if code == 180 {
            bounds.size.height.0 / 56.
        } else {
            quad.background.resona_scale()
        };
        let Some(region::Region {
            left,
            top,
            width,
            height,
            level,
        }) = region::Region::clipped(
            code,
            scale,
            [
                bounds.left().0,
                bounds.top().0,
                bounds.right().0,
                bounds.bottom().0,
            ],
            [frame.target.width(), frame.target.height()],
        )
        else {
            return Ok(None);
        };
        let saved = if (202..=208).contains(&code) {
            // Disjoint quads can be reordered by the scene sorter. Identical
            // nested bands still pair in reverse paint order.
            let Some(pos) = frame.edges.iter().rposition(|(id, _)| {
                let other = &scene.quads[*id];
                other.bounds == bounds && other.content_mask.bounds == quad.content_mask.bounds
            }) else {
                return Ok(None);
            };
            Some(frame.edges.remove(pos).1)
        } else {
            None
        };
        let input = self.texture(device, width, height, level + 1)?;
        let blit = frame
            .command
            .blitCommandEncoder()
            .context("creating Resona capture encoder")?;
        // SAFETY: The source rect is clamped to the target, and the private
        // destination has exactly its dimensions, format and sample count.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                frame.target, 0, 0, MTLOrigin { x: left, y: top, z: 0 },
                MTLSize { width, height, depth: 1 }, &input, 0, 0, MTLOrigin { x: 0, y: 0, z: 0 },
            );
            if level > 0 {
                blit.generateMipmapsForTexture(&input);
            }
        }
        blit.endEncoding();
        if code == 201 {
            frame.edges.push((index, input));
            return Ok(None);
        }
        let params = [left as f32, top as f32, code as f32, scale];
        let second = if let Some(saved) = saved {
            saved
        } else {
            let scratch =
                self.texture(device, (width >> level).max(1), (height >> level).max(1), 1)?;
            let pass = MTLRenderPassDescriptor::new();
            // SAFETY: The strip pass only uses attachment zero.
            let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
            color.setTexture(Some(&scratch));
            color.setLoadAction(MTLLoadAction::DontCare);
            color.setStoreAction(MTLStoreAction::Store);
            let strip = frame
                .command
                .renderCommandEncoderWithDescriptor(&pass)
                .context("creating Resona horizontal blur encoder")?;
            strip.setRenderPipelineState(&self.horizontal);
            // SAFETY: Bytes are copied as float4. A single strip covers the
            // complete intermediate target; the source is a distinct texture.
            unsafe {
                strip.setFragmentBytes_length_atIndex(
                    ptr::NonNull::from(&params).cast(),
                    mem::size_of_val(&params),
                    6,
                );
                strip.setFragmentTexture_atIndex(Some(&input), 0);
                strip.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
            }
            strip.endEncoding();
            scratch
        };
        Ok(Some(EffectPass {
            input,
            second,
            params,
        }))
    }

    fn resolve(
        &mut self,
        pass: EffectPass,
        index: usize,
        quads: &InstanceBinding,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        encoder.setRenderPipelineState(&self.resolve);
        // SAFETY: Same vertex/fragment bindings and base instance as GPUI's
        // draw_quads. The fragment program reads two private captures and a
        // float4, and writes the premultiplied result with blending disabled.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(
                Some(&quads.buffer),
                quads.offset,
                QuadInputIndex::Quads as usize,
            );
            encoder.setFragmentBuffer_offset_atIndex(
                Some(&quads.buffer),
                quads.offset,
                QuadInputIndex::Quads as usize,
            );
            encoder.setFragmentBytes_length_atIndex(
                ptr::NonNull::from(&pass.params).cast(),
                mem::size_of_val(&pass.params),
                6,
            );
            encoder.setFragmentTexture_atIndex(Some(&pass.input), 0);
            encoder.setFragmentTexture_atIndex(Some(&pass.second), 1);
            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                MTLPrimitiveType::TriangleStrip,
                0,
                4,
                1,
                index,
            );
        }
        self.recycle(pass.input);
        self.recycle(pass.second);
    }
}
