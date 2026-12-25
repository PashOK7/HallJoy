//! Split only masks that exceed the actual adapter limit. Adjacent parts
//! overlap by a texel to keep linear filtering continuous at the seam.
use super::{Color32,Rect,egui,pos};
use std::sync::Arc;
use egui::{TextureHandle,TextureId,TextureOptions,ColorImage};

#[derive(Clone)]
struct Tile {
    handle:TextureHandle,
    dest:Rect,
    uv:Rect,
}
#[derive(Clone)]
enum Storage {
    Simple(TextureHandle),
    Split(Arc<[Tile]>)
}

#[derive(Clone)]
pub(super) struct Image {
    storage:Storage,
    bounds:Rect
}
pub(super) struct Draw {
    bounds:Rect,
    simple:Option<TextureId>,
    parts:Option<Arc<[Tile]>>,
}
const UNIT:Rect=Rect{min:egui::Pos2::ZERO,max:egui::Pos2::new(1.,1.)};
fn area(rect:Rect,fraction:Rect)->Rect{
    if fraction==UNIT{return rect;}
    Rect::from_min_max(rect.lerp_inside(fraction.min.to_vec2()),rect.lerp_inside(fraction.max.to_vec2()))
}
impl Draw {
    pub(super) fn paint(&self,p:&egui::Painter,rect:Rect,tint:Color32){
        let rect=area(rect,self.bounds);
        if let Some(id)=self.simple{
            p.image(id,rect,UNIT,tint);
        }
        if let Some(tiles)=&self.parts{
            for tile in tiles.iter(){
                let dest=area(rect,tile.dest);
                if dest.intersects(p.clip_rect()){p.image(tile.handle.id(),dest,tile.uv,tint);}
            }
        }
    }
}

impl super::texture_cache::Resource for Image{
    type Id=Draw;
    fn draw_id(&self)->Draw{self.view()}
    fn cost(&self)->usize{
        match &self.storage{
            Storage::Simple(t)=>t.byte_size(),
            Storage::Split(tiles)=>tiles.iter().map(|t|t.handle.byte_size()).sum(),
        }
    }
}

impl Image{
    #[cfg(test)]
    pub(super) fn ids(&self)->Vec<TextureId>{
        match &self.storage{
            Storage::Simple(t)=>vec![t.id()],
            Storage::Split(tiles)=>tiles.iter().map(|t|t.handle.id()).collect()
        }
    }
    pub(super) fn load(ctx:&egui::Context,name:&str,data:ColorImage,filter:TextureOptions)->Self{
        let limit=ctx.input(|i|i.max_texture_side);
        let [w,h]=data.size;
        if w.max(h)<=limit{
            return Self{storage:Storage::Simple(ctx.load_texture(name,data,filter)),bounds:UNIT};
        }
        let mut parts=vec![];
        let pad=usize::from(filter!=TextureOptions::NEAREST&&limit>=3);
        let step=limit.saturating_sub(pad*2).max(1);
        for y in (0..h).step_by(step){
            for x in (0..w).step_by(step){
                let (end,bottom)=((x+step).min(w),(y+step).min(h));
                let (x0,y0)=(x.saturating_sub(pad),y.saturating_sub(pad));
                let [a,b]=[(end+pad).min(w)-x0,(bottom+pad).min(h)-y0];
                let pixels=data.region_by_pixels([x0,y0],[a,b]);
                let target=|x:usize,y:usize|pos(x as f32/w as f32,y as f32/h as f32);
                let uv=|x:usize,y:usize|pos((x-x0)as f32/a as f32,(y-y0)as f32/b as f32);
                parts.push(Tile{handle:ctx.load_texture(name,pixels,filter),
                    dest:Rect::from_min_max(target(x,y),target(end,bottom)),
                    uv:Rect::from_min_max(uv(x,y),uv(end,bottom))});
            }
        }
        Self{storage:Storage::Split(parts.into()),bounds:UNIT}
    }
    pub(super) fn view(&self)->Draw{
        let (simple,parts)=match &self.storage{
            Storage::Simple(t)=>(Some(t.id()),None),
            Storage::Split(t)=>(None,Some(t.clone())),
        };
        Draw{bounds:self.bounds,simple,parts}
    }
    pub(super) fn caption(ctx:&egui::Context,text:&str,size:[u32;2],em:f32,style:super::CaptionStyle)->Option<Self>{
        let font=super::caption_font(text)?;
        // Wide label controls have large empty margins. Crop whole physical
        // pixels symmetrically so centered glyphs keep their original phase.
        let mut w=size[0];
        if w>256{
            let natural=font.caption_width(text,em)?.max(0) as u32;
            let spare=w.saturating_sub(natural.saturating_add((em*2.).ceil()as u32));
            w-=spare&!1;
        }
        let left=if style.centered{(size[0]-w)/2}else{0};
        let image={
            // Fit only on a cache miss. Hover/press and an unchanged preview
            // reuse the same mask without remeasuring the font.
            let em=if style==super::FIT_CAPTION {
                font.fitted_caption_em(text,[w,size[1]],em)?
            } else { em };
            let pixels=font.caption_mask(text,[w,size[1]],em,style)?;
            ColorImage::from_rgba_premultiplied([w as usize,size[1]as usize],pixels.data())
        };
        let mut result=Self::load(ctx,"HallJoy caption mask",image,TextureOptions::NEAREST);
        if w<size[0]{
            result.bounds.min.x=left as f32/size[0] as f32;
            result.bounds.max.x=(left+w)as f32/size[0]as f32;
        }
        Some(result)
    }
}
#[test] fn image_splits_both_axes_without_changing_the_coverage(){
    let ctx=egui::Context::default();
    let raw=egui::RawInput{max_texture_side:Some(2048),..Default::default()};
    let _=ctx.run(raw,|ctx|{
        for (w,h) in [(8192,27),(37,4121)]{
            for filter in [TextureOptions::NEAREST,TextureOptions::LINEAR]{
                let img=Image::load(ctx,"test",ColorImage::filled([w,h],Color32::WHITE),filter);
                let tiles=img.view().parts.unwrap();
                let mut total=0;
                for tile in tiles.iter(){
                    let [tw,th]=tile.handle.size();
                    assert!(tw<=2048&&th<=2048);
                    let inner=[(tw as f32*tile.uv.width()).round()as usize,(th as f32*tile.uv.height()).round()as usize];
                    assert_eq!(inner,[(tile.dest.width()*w as f32).round()as usize,(tile.dest.height()*h as f32).round()as usize]);
                    total+=inner[0]*inner[1];
                }
                assert_eq!(total,w*h);
            }
        }
    });
}
