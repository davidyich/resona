// Included in the pinned GPUI D3D11 renderer by windows-clock.ps1.
mod region {
    include!("metal-region.rs");
}
mod effects {
    include!("effects.rs");
}

#[derive(Default)]
struct Filters {
    // Match by position as well as size. GPUI may reorder non-overlapping
    // edges, and nested scroll views can have identical bounds.
    edges: Vec<([u32; 4], DockStrip)>,
    free: std::collections::VecDeque<DockStrip>,
}

impl Filters {
    fn recycle(&mut self, strip: DockStrip) {
        self.free.push_back(strip);
        while self.free.len() > 10
            || self
                .free
                .iter()
                .map(|s| u64::from(s.width) * u64::from(s.height))
                .sum::<u64>()
                > 9_000_000
        {
            self.free.pop_front();
        }
    }

    fn take(
        &mut self,
        device: &ID3D11Device,
        desc: D3D11_TEXTURE2D_DESC,
        lod: u32,
    ) -> Result<DockStrip> {
        if let Some(ix) = self
            .free
            .iter()
            .position(|s| (s.width, s.height, s.lod) == (desc.Width, desc.Height, lod))
        {
            return self
                .free
                .remove(ix)
                .context("missing cached filter texture");
        }
        DockStrip::new(device, desc, lod)
    }
}

struct DockStrip {
    lod: u32,
    scratch: ID3D11Texture2D,
    width: u32,
    height: u32,
    source: ID3D11Texture2D,
    source_view: Option<ID3D11ShaderResourceView>,
    horizontal: Option<ID3D11RenderTargetView>,
    filtered: Option<ID3D11ShaderResourceView>,
}

impl DockStrip {
    fn new(device: &ID3D11Device, mut desc: D3D11_TEXTURE2D_DESC, lod: u32) -> Result<Self> {
        use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        let (width, height) = (desc.Width, desc.Height);
        desc.MiscFlags = 0;
        if lod > 0 {
            use windows::Win32::Graphics::Direct3D11::D3D11_RESOURCE_MISC_GENERATE_MIPS;
            desc.BindFlags |= D3D11_BIND_RENDER_TARGET.0 as u32;
            desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32;
            desc.MipLevels = lod + 1;
        }
        let mut source = None;
        let mut scratch = None;
        let mut source_view = None;
        let mut horizontal = None;
        let mut filtered = None;
        // SAFETY: Each view is created from a texture on the same device.
        // The views keep their backing textures alive until the strip changes.
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut source))?;
            let source = source.context("missing dock texture")?;
            device.CreateShaderResourceView(&source, None, Some(&mut source_view))?;
            desc.BindFlags |= D3D11_BIND_RENDER_TARGET.0 as u32;
            desc.MiscFlags = 0;
            desc.MipLevels = 1;
            desc.Width = (width >> lod).max(1);
            desc.Height = (height >> lod).max(1);
            device.CreateTexture2D(&desc, None, Some(&mut scratch))?;
            let scratch = scratch.context("missing filter target")?;
            device.CreateRenderTargetView(&scratch, None, Some(&mut horizontal))?;
            device.CreateShaderResourceView(&scratch, None, Some(&mut filtered))?;
            Ok(Self {
                width,
                height,
                lod,
                scratch,
                source,
                source_view,
                horizontal,
                filtered,
            })
        }
    }
}

impl D3D11Renderer {
    fn draw_library_quads(
        &mut self,
        scene: &Scene,
        range: Range<usize>,
        markers: &mut std::iter::Peekable<impl Iterator<Item = (usize, u32)>>,
    ) -> Result<()> {
        let mut start = range.start;
        while let Some(&(i, code)) = markers.peek() {
            if i >= range.end {
                break;
            }
            markers.next();
            let quad = &scene.quads[i];
            self.draw_quads(start, i - start)?;
            self.draw_filter(i as u32, quad, code)?;
            // Only now may this layer's opaque pixels enter the render target.
            let limit = markers.peek().map_or(scene.quads.len(), |&(j, _)| j);
            self.draw_opaque_quads(i + 1..limit)?;
            // Draw the tinted fill, border and antialiasing over the blurred copy.
            start = if matches!(code, 8 | 14 | 28) {
                i
            } else {
                i + 1
            };
        }
        self.draw_quads(start, range.end - start)
    }

    fn draw_filter(&mut self, index: u32, quad: &Quad, code: u32) -> Result<()> {
        use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
        let devices = self.devices.as_ref().context("missing dock device")?;
        let ctx = &devices.device_context;
        let resources = self.resources.as_mut().context("missing dock resources")?;
        let target = resources
            .render_target
            .as_ref()
            .context("missing dock target")?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { target.GetDesc(&mut desc) };
        let bounds = quad.bounds;
        let scale = if code == 180 {
            bounds.size.height.0 / 56.
        } else {
            quad.background.resona_scale()
        };
        let Some(copy) = region::Region::clipped(
            code,
            scale,
            [
                bounds.left().0,
                bounds.top().0,
                bounds.right().0,
                bounds.bottom().0,
            ],
            [desc.Width as usize, desc.Height as usize],
        ) else {
            return Ok(());
        };
        let pool = resources.dock.get_or_insert_with(Filters::default);
        let lod = copy.level as u32;
        let (left, top) = (copy.left as u32, copy.top as u32);
        desc.Width = copy.width as u32;
        desc.Height = copy.height as u32;
        let (right, bottom) = (left + desc.Width, top + desc.Height);
        let rect = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        let key = [left, top, right, bottom];
        let strip = if code > 201 {
            let Some(i) = pool.edges.iter().rposition(|(pos, _)| pos == &key) else {
                return Ok(());
            };
            pool.edges.remove(i).1
        } else {
            pool.take(&devices.device, desc, lod)?
        };
        if code == 201 {
            // Snapshot only the mask strip, including its composited background.
            unsafe {
                ctx.CopySubresourceRegion(&strip.scratch, 0, 0, 0, 0, target, 0, Some(&rect));
            }
            pool.edges.push((key, strip));
            return Ok(());
        }
        let viewport = D3D11_VIEWPORT {
            Width: (desc.Width >> lod).max(1) as f32,
            Height: (desc.Height >> lod).max(1) as f32,
            MaxDepth: 1.,
            ..Default::default()
        };
        let params = self
            .globals
            .batch_params_buffer
            .as_ref()
            .context("missing batch params")?;
        update_batch_start(ctx, params, index)?;
        let bind = |p: &PipelineState<Quad>| {
            set_pipeline_state(
                ctx,
                slice::from_ref(&self.pipelines.quad_pipeline.instances.view),
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
                &p.vertex,
                &p.fragment,
                &p.blend_state,
                &p.depth_stencil_state,
            )
        };
        // SAFETY: The copy is bounded by the current swap chain, t0 and t4
        // never alias an active render target, and all views outlive the draw.
        unsafe {
            ctx.OMSetRenderTargets(None, None);
            ctx.CopySubresourceRegion(&strip.source, 0, 0, 0, 0, target, 0, Some(&rect));
            ctx.PSSetSamplers(0, Some(slice::from_ref(&self.globals.sampler)));
            if lod > 0 {
                ctx.GenerateMips(strip.source_view.as_ref().context("missing blur source")?);
            }
            if code < 201 {
                ctx.OMSetRenderTargets(Some(slice::from_ref(&strip.horizontal)), None);
                ctx.RSSetViewports(Some(slice::from_ref(&viewport)));
                bind(&self.pipelines.strip_pipeline);
                ctx.PSSetShaderResources(0, Some(slice::from_ref(&strip.source_view)));
                ctx.DrawInstanced(4, 1, 0, 0);
            }
            ctx.OMSetRenderTargets(
                Some(slice::from_ref(&resources.render_target_view)),
                resources.depth_stencil_view.as_ref(),
            );
            ctx.RSSetViewports(Some(slice::from_ref(&resources.viewport)));
            bind(&self.pipelines.dock_pipeline);
            ctx.PSSetShaderResources(0, Some(slice::from_ref(&strip.source_view)));
            ctx.PSSetShaderResources(4, Some(slice::from_ref(&strip.filtered)));
            ctx.DrawInstanced(4, 1, 0, 0);
            ctx.PSSetShaderResources(4, Some(&[None]));
            ctx.PSSetShaderResources(0, Some(&[None]));
        }
        pool.recycle(strip);
        Ok(())
    }
}
