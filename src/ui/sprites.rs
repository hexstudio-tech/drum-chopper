// =====================================================================
//  Sprite: gli elementi dell'interfaccia che non cambiano a ogni frame
//  (pulsanti nei vari stati, LED, viti, manopole, riquadri...) si disegnano
//  una volta sola in una piccola texture, poi si riusano: 4 vertici invece
//  di migliaia.
//
//  - `fixed`: elemento di dimensione fissa (un pulsante, un LED);
//  - `slot`: elemento che cambia ogni tanto (il cappuccio di una manopola):
//    un solo posto, ridisegnato quando cambia la sua "versione";
//  - `nine`: riquadro che si ridimensiona (moduli, pannello, cornici):
//    disegnato una volta in 9 parti, con angoli fissi e bordi e centro che
//    si allungano. Funziona perche' bordi e centro sono uniformi nella
//    direzione in cui si allungano (tinte unite, ombre lontane dagli angoli).
//
//  Gli sprite non contengono testo: i caratteri si disegnano a parte, cosi'
//  l'atlante dei font puo' cambiare senza invalidare nulla.
//  Le posizioni sono allineate ai pixel fisici, perche' la texture si copia
//  pixel per pixel (al massimo mezzo pixel di spostamento).
//  DC_NOSPRITES=1 disegna tutto direttamente a ogni frame, per confronto.
// =====================================================================
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use eframe::egui_wgpu;
use eframe::wgpu;
use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Color32, Context, Id, LayerId, Order, Painter, Pos2, Rect, Shape, TextureId};

struct Sprite {
    id: TextureId,
    tex: wgpu::Texture,
    size: [u32; 2],
    version: u64,
    used: u64,
}

#[derive(Default)]
pub struct Sprites {
    rs: Option<egui_wgpu::RenderState>,
    map: HashMap<u64, Sprite>,
    last_sweep: u64,
    /// sprite disegnati dall'avvio (per DC_PROF)
    pub renders: u64,
}

fn hash_of(x: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

fn record_layer() -> LayerId {
    LayerId::new(Order::Background, Id::unique("dc-sprite"))
}

/// posizione in pixel fisici, arrotondata
fn px(v: f32, ppp: f32) -> f32 {
    (v * ppp).round()
}

impl Sprites {
    pub fn new(rs: Option<egui_wgpu::RenderState>) -> Self {
        let off = std::env::var_os("DC_NOSPRITES").is_some();
        Sprites { rs: if off { None } else { rs }, map: HashMap::new(), last_sweep: 0, renders: 0 }
    }

    /// elemento di dimensione fissa. `r` e' il suo rettangolo, `m` il margine per ombre e bagliori
    /// che escono dal rettangolo; `draw` lo disegna nel rettangolo che riceve.
    pub fn fixed(&mut self, p: &Painter, key: impl Hash, r: Rect, m: f32, draw: impl FnOnce(&Painter, Rect)) {
        self.slot(p, key, (), r, m, 0, draw);
    }

    /// come `fixed`, ruotato di `quarter` quarti di giro in senso orario (elementi quadrati)
    pub fn rotated(&mut self, p: &Painter, key: impl Hash, r: Rect, m: f32, quarter: u8, draw: impl FnOnce(&Painter, Rect)) {
        self.slot(p, key, (), r, m, quarter, draw);
    }

    /// elemento con un solo posto, ridisegnato quando cambia `version`
    pub fn slot(&mut self, p: &Painter, key: impl Hash, version: impl Hash, r: Rect, m: f32, quarter: u8, draw: impl FnOnce(&Painter, Rect)) {
        if !self.ready() {
            draw(p, r);
            return;
        }
        let ppp = p.pixels_per_point();
        let (w, h) = ((r.width() * ppp).round().max(1.0), (r.height() * ppp).round().max(1.0));
        let mp = (m * ppp).ceil();
        let size = [(w + 2.0 * mp) as u32, (h + 2.0 * mp) as u32];
        let local = Rect::from_min_size(pos2(mp / ppp, mp / ppp), vec2(w / ppp, h / ppp));
        let slot = hash_of((hash_of(key), ppp.to_bits(), size));
        let Some(id) = self.get(p.ctx(), slot, hash_of(version), size, |lp| draw(lp, local)) else { return };
        let (x0, y0) = (px(r.min.x, ppp) - mp, px(r.min.y, ppp) - mp);
        let xs = [x0, x0 + size[0] as f32];
        let ys = [y0, y0 + size[1] as f32];
        let mut uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
        uv.rotate_right(quarter as usize % 4);
        let mut mesh = Mesh::with_texture(id);
        let corners = [pos2(xs[0], ys[0]), pos2(xs[1], ys[0]), pos2(xs[1], ys[1]), pos2(xs[0], ys[1])];
        for (c, t) in corners.iter().zip(uv) {
            mesh.vertices.push(Vertex { pos: (c.to_vec2() / ppp).to_pos2(), uv: t, color: Color32::WHITE });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
    }

    /// riquadro ridimensionabile in 9 parti. `ins` = [sinistra, alto, destra, basso]: quanto sono
    /// grandi gli angoli dentro il rettangolo (oltre queste distanze dal bordo il disegno deve essere
    /// uniforme lungo il bordo). Se il rettangolo e' troppo piccolo in una direzione, in quella
    /// direzione si disegna alla misura esatta.
    pub fn nine(&mut self, p: &Painter, key: impl Hash, r: Rect, m: f32, ins: [f32; 4], draw: impl FnOnce(&Painter, Rect)) {
        if !self.ready() {
            draw(p, r);
            return;
        }
        const C: f32 = 2.0; // pixel del centro nella texture
        let ppp = p.pixels_per_point();
        let mp = (m * ppp).ceil();
        let (x0, x1, y0, y1) = (px(r.min.x, ppp), px(r.max.x, ppp), px(r.min.y, ppp), px(r.max.y, ppp));
        let [il, it, ir, ib] = ins.map(|v| (v * ppp).ceil());
        // per ogni direzione: (lato canonico, tagliata?)
        let axis = |len: f32, a: f32, b: f32| if len >= a + b + 1.0 { (a + b + C, true) } else { (len.max(1.0), false) };
        let (cw, cut_x) = axis(x1 - x0, il, ir);
        let (ch, cut_y) = axis(y1 - y0, it, ib);
        let size = [(cw + 2.0 * mp) as u32, (ch + 2.0 * mp) as u32];
        let local = Rect::from_min_size(pos2(mp / ppp, mp / ppp), vec2(cw / ppp, ch / ppp));
        let slot = hash_of((hash_of(key), ppp.to_bits(), size, [il, it, ir, ib].map(f32::to_bits), cut_x, cut_y));
        let Some(id) = self.get(p.ctx(), slot, 0, size, |lp| draw(lp, local)) else { return };
        // coordinate dei vertici (pixel dello schermo) e delle texture (pixel della texture)
        let (tw, th) = (size[0] as f32, size[1] as f32);
        let (xs, us): (Vec<f32>, Vec<f32>) = if cut_x {
            (vec![x0 - mp, x0 + il, x1 - ir, x1 + mp], vec![0.0, mp + il, mp + il + C, tw])
        } else {
            (vec![x0 - mp, x1 + mp], vec![0.0, tw])
        };
        let (ys, vs): (Vec<f32>, Vec<f32>) = if cut_y {
            (vec![y0 - mp, y0 + it, y1 - ib, y1 + mp], vec![0.0, mp + it, mp + it + C, th])
        } else {
            (vec![y0 - mp, y1 + mp], vec![0.0, th])
        };
        let mut mesh = Mesh::with_texture(id);
        for (y, v) in ys.iter().zip(&vs) {
            for (x, u) in xs.iter().zip(&us) {
                mesh.vertices.push(Vertex { pos: pos2(x / ppp, y / ppp), uv: pos2(u / tw, v / th), color: Color32::WHITE });
            }
        }
        let n = xs.len() as u32;
        for j in 0..ys.len() as u32 - 1 {
            for i in 0..n - 1 {
                let k = j * n + i;
                mesh.add_triangle(k, k + 1, k + n + 1);
                mesh.add_triangle(k, k + n + 1, k + n);
            }
        }
        p.add(Shape::mesh(mesh));
    }

    /// si possono fare sprite? Serve il renderer e la texture dei font gia' sulla GPU (contiene il
    /// pixel bianco usato da tutte le forme): al primo frame non c'e' ancora
    fn ready(&self) -> bool {
        self.rs.as_ref().is_some_and(|rs| rs.renderer.read().texture(&TextureId::default()).is_some())
    }

    /// texture dello sprite `slot` alla versione `version`: se manca o e' vecchia la disegna
    fn get(&mut self, ctx: &Context, slot: u64, version: u64, size: [u32; 2], draw: impl FnOnce(&Painter)) -> Option<TextureId> {
        let frame = ctx.cumulative_pass_nr();
        self.sweep(frame);
        if let Some(s) = self.map.get_mut(&slot) {
            if s.version == version && s.size == size {
                s.used = frame;
                return Some(s.id);
            }
        }
        let rs = self.rs.clone()?;
        let ppp = ctx.pixels_per_point();
        // registra le forme su un livello d'appoggio e le tessella
        let layer = record_layer();
        let start = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().len()).unwrap_or(0));
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32 / ppp, size[1] as f32 / ppp));
        draw(&Painter::new(ctx.clone(), layer, clip));
        let shapes: Vec<_> = ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let out: Vec<_> = list.all_entries().skip(start).cloned().collect();
            for i in start..start + out.len() {
                list.reset_shape(egui::layers::ShapeIdx(i));
            }
            out
        });
        let prims = ctx.tessellate(shapes, ppp);

        // disegna nella texture con lo stesso renderer di egui (stesso risultato del disegno a schermo).
        // La pipeline scrive nel formato della finestra; la texture si legge come "non sRGB", come le
        // texture di egui (valori gia' in gamma).
        let device = &rs.device;
        let queue = &rs.queue;
        let fmt = rs.target_format;
        let read_fmt = fmt.remove_srgb_suffix();
        let mut renderer = rs.renderer.write();
        let reuse = self.map.get(&slot).filter(|s| s.size == size).map(|s| s.tex.clone());
        let tex = reuse.unwrap_or_else(|| {
            let view_formats: Vec<wgpu::TextureFormat> = if read_fmt != fmt { vec![read_fmt] } else { Vec::new() };
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("drum-chopper: sprite"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &view_formats,
            })
        });
        let target = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let read = tex.create_view(&wgpu::TextureViewDescriptor { format: Some(read_fmt), ..Default::default() });
        let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("drum-chopper: sprite") });
        // ogni sprite scrive i buffer del renderer e viene inviato subito: le scritture restano in ordine
        let mut cmds = renderer.update_buffers(device, queue, &mut enc, &prims, &sd);
        {
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("drum-chopper: sprite"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            renderer.render(&mut pass, &prims, &sd);
        }
        cmds.push(enc.finish());
        queue.submit(cmds);
        self.renders += 1;
        let id = match self.map.get(&slot) {
            Some(s) => {
                renderer.update_egui_texture_from_wgpu_texture(device, &read, wgpu::FilterMode::Nearest, s.id);
                if s.size != size {
                    s.tex.destroy();
                }
                s.id
            }
            None => renderer.register_native_texture(device, &read, wgpu::FilterMode::Nearest),
        };
        self.map.insert(slot, Sprite { id, tex, size, version, used: frame });
        Some(id)
    }

    /// libera gli sprite non usati da un po' (per esempio i riquadri alla vecchia scala)
    fn sweep(&mut self, frame: u64) {
        if frame < self.last_sweep + 300 {
            return;
        }
        self.last_sweep = frame;
        let Some(rs) = self.rs.clone() else { return };
        let old: Vec<u64> = self.map.iter().filter(|(_, s)| s.used + 600 < frame).map(|(k, _)| *k).collect();
        if old.is_empty() {
            return;
        }
        let mut renderer = rs.renderer.write();
        for k in old {
            if let Some(s) = self.map.remove(&k) {
                renderer.free_texture(&s.id);
                s.tex.destroy();
            }
        }
    }

    /// sprite in memoria
    pub fn count(&self) -> usize {
        self.map.len()
    }
}
