//! Deterministic test-only egui mesh reader. No display, hook, GL context,
//! GPU readback or desktop screenshot is needed for the measurements.
use super::*;
use egui::{ColorImage,TextureId,TextureFilter,epaint::{Vertex,Primitive,ImageData}};
use std::{sync::Arc,collections::HashMap,io::Write};

struct Texture{
    data:Arc<ColorImage>,
    nearest:bool,
}
type Pixel=[f32;4];
fn mix(a:Pixel,b:Pixel,t:f32)->Pixel{
    std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)
}
impl Texture{
    fn color(&self,x:i32,y:i32)->Pixel{
        let [w,h]=self.data.size;
        let x=x.clamp(0,w as i32-1)as usize;
        let y=y.clamp(0,h as i32-1)as usize;
        self.data.pixels[y*w+x].to_array().map(f32::from)
    }
    fn at(&self,uv:Pos2)->Pixel{
        let x=uv.x*self.data.size[0]as f32;
        let y=uv.y*self.data.size[1]as f32;
        if self.nearest{return self.color(x.floor()as i32,y.floor()as i32);}
        let (x,y)=(x-0.5,y-0.5);
        let (u,v)=(x.floor()as i32,y.floor()as i32);
        let f=x-u as f32;
        mix(mix(self.color(u,v),self.color(u+1,v),f),
            mix(self.color(u,v+1),self.color(u+1,v+1),f),y-v as f32)
    }
}

#[derive(Default)]
struct Render{
    textures:HashMap<TextureId,Texture>,
}

impl Render{
    fn consume(&mut self,ctx:&egui::Context,output:egui::FullOutput,dest:Option<&mut Surface>){
        for (id,d) in output.textures_delta.set{
            let ImageData::Color(img)=d.image;
            if let Some([x,y])=d.pos{
                let data=Arc::make_mut(&mut self.textures.get_mut(&id).unwrap().data);
                for (i,row) in img.pixels.chunks_exact(img.size[0]).enumerate(){
                    let offset=(y+i)*data.size[0]+x;
                    data.pixels[offset..offset+row.len()].copy_from_slice(row);
                }
            }else{
                self.textures.insert(id,Texture{data:img,nearest:d.options.magnification==TextureFilter::Nearest});
            }
        }
        if let Some(dest)=dest{
            let p=output.pixels_per_point;
            for primitive in ctx.tessellate(output.shapes,p){
                let Primitive::Mesh(mesh)=primitive.primitive else{panic!("platform paint callback")};
                let texture=&self.textures[&mesh.texture_id];
                let clip=Rect::from_min_max((primitive.clip_rect.min*p).round(),(primitive.clip_rect.max*p).round());
                for tri in mesh.indices.chunks_exact(3){
                    let vertices=[0,1,2].map(|n|{let mut v=mesh.vertices[tri[n]as usize];v.pos*=p;v});
                    dest.triangle(clip,vertices,texture);
                }
            }
        }
        for id in output.textures_delta.free{self.textures.remove(&id);}
    }
}
struct Surface{
    width:usize,
    height:usize,
    rgb:Vec<u8>,
}
impl Surface{
    fn new(w:usize,h:usize)->Self{
        Self{width:w,height:h,rgb:vec![0;3*w*h]}
    }
    fn triangle(&mut self,clip:Rect,mut tri:[Vertex;3],tex:&Texture){
        let edge=|a:Pos2,b:Pos2,p:Pos2|(b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
        let top=|a:Pos2,b:Pos2|b.y<a.y||b.y==a.y&&b.x>a.x;
        let area=edge(tri[0].pos,tri[1].pos,tri[2].pos);
        if area.abs()<1e-5{return;}
        if area<0.{tri.swap(1,2);}
        let [a,b,c]=tri.map(|v|v.pos);
        let x0=a.x.min(b.x).min(c.x).max(clip.min.x).floor().max(0.) as usize;
        let x1=a.x.max(b.x).max(c.x).min(clip.max.x).ceil().min(self.width as f32)as usize;
        let y0=a.y.min(b.y).min(c.y).max(clip.min.y).floor().max(0.) as usize;
        let y1=a.y.max(b.y).max(c.y).min(clip.max.y).ceil().min(self.height as f32)as usize;
        let allowed=[top(b,c),top(c,a),top(a,b)];
        let [u,v,t]=tri.map(|v|v.uv.to_vec2());
        let [ca,cb,cc]=tri.map(|v|v.color.to_array().map(f32::from));
        let solid=(u==v&&u==t).then(||tex.at(u.to_pos2()));
        let uniform=(ca==cb&&ca==cc).then_some(ca);
        let inv=1./area.abs();
        for y in y0..y1{
            for x in x0..x1{
                let p=pos(x as f32+0.5,y as f32+0.5);
                let (r,s,z)=(edge(b,c,p),edge(c,a,p),edge(a,b,p));
                if r<0.||s<0.||z<0.||r==0.&&!allowed[0]||s==0.&&!allowed[1]||z==0.&&!allowed[2]{continue;}
                let (r,s,z)=(r*inv,s*inv,z*inv);
                let src=solid.unwrap_or_else(||tex.at((u*r+v*s+t*z).to_pos2()));
                let color=uniform.unwrap_or_else(||std::array::from_fn(|i|ca[i]*r+cb[i]*s+cc[i]*z));
                let off=3*(y*self.width+x);
                let mix=1.-color[3]*src[3]/65025.;
                for i in 0..3{
                    let entry=&mut self.rgb[off+i];
                    *entry=(src[i]*color[i]/255.+f32::from(*entry)*mix).round()as u8;
                }
            }
        }
    }
    fn write(&self,path:PathBuf){
        let mut f=fs::File::create_new(path).unwrap();
        write!(f,"P6\n{} {}\n255\n",self.width,self.height).unwrap();
        f.write_all(&self.rgb).unwrap();
    }
}

#[test]
#[ignore = "Optional off-screen frames in a new HALLJOY_MEASURE_DIR"]
fn measure_tabs(){
    let dest=PathBuf::from(std::env::var_os("HALLJOY_MEASURE_DIR").unwrap());
    fs::create_dir(&dest).unwrap();
    let tmp=Directory::new().unwrap();
    let mut app=tmp.window().unwrap();
    let (language, scale, mouse) = match std::env::var("HALLJOY_MEASURE_SCENE") {
        Err(std::env::VarError::NotPresent) => ("en", 1.0, false),
        Ok(scene) if scene == "ru-mouse" => ("ru", 1.5, true),
        other => panic!("Unknown measurement scene {other:?}"),
    };
    let index = halljoy_mapping::language::LANGUAGES.iter()
        .position(|(tag, _)| *tag == language).unwrap();
    app.change_language(index).unwrap();
    app.live.depths=Some([0.;halljoy_mapping::KEY_COUNT]);
    app.live.layout=Some("Keychron K4 HE ANSI - Imported");
    app.layout=app.catalog.index(app.live.layout.unwrap()).unwrap();
    app.live.onboard=Some(Default::default());
    app.refresh_assignments();
    // Fixed non-default curve and bindings like the archived desktop fixture.
    // Never open the signed-in user's profile or touch any device.
    let mut profile=app.document.clone();
    for (field,value) in [
        ("CurveMode",0),("DeadzoneLow",30),("DeadzoneHigh",1000),("Cp1X",373),("Cp1Y",266),
        ("Cp2X",733),("Cp2Y",637),("Cp1W",500),("Cp2W",500),("ButtonPressThreshold",100),
    ]{profile.set("Input",field,value);}
    for (slot,key) in [("LX_Minus",4),("LX_Plus",7),("LY_Minus",22),("LY_Plus",26)]{
        profile.set("Pad1_Axes",slot,key);
    }
    profile.set("Pad1_Triggers","LT",224);
    if mouse {
        app.mouse.visible = true;
        app.mouse.write(&mut profile);
        app.mouse_visibility = halljoy_mapping::mouse_preview::Visibility::new(true);
        profile.set("Main", "MouseToStickEnabled", 1);
    }
    app.save(profile).unwrap();
    let ctx=egui::Context::default();
    configure_context(&ctx);
    locale::faces::install_fonts(&ctx);
    let mut render=Render::default();
    let mut time=0.;
    let mut geometry = io::BufWriter::new(fs::File::create_new(dest.join("geometry.tsv")).unwrap());
    let (width,height)=(945,904);
    for (tab,name) in Tab::BASE.into_iter().map(|p|p.0)
        .zip(["Remap","Keyboard","Mouse","Tester","Global","Overlay","Profiles"])
        .chain([(Tab::Midi,"Midi")]){
        if tab==Tab::Midi{
            let mut doc=app.document.clone();
            doc.set("Midi","Enabled",1);
            doc.set("Midi","K41",61);
            app.save(doc).unwrap();
        }
        app.tab=tab;
        app.pages.clear();
        let mut surface=Surface::new(width,height);
        for pass in 0..6{
            let mut view=egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(width as f32,height as f32)/scale)),
                time:Some(time),..Default::default()};
            view.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
            let output=ctx.run(view,|ctx|{
                locale::faces::apply(ctx,app.language,&mut app.font_language);
                fonts::begin_frame(ctx);
                app.draw(ctx);
            });
            time+=0.4;
            if pass == 5 {
                assert_eq!(output.pixels_per_point, scale);
                assert_eq!(app.language, index);
                let slots = if mouse { halljoy_mapping::mouse_preview::CAPTIONS.len() } else { 0 };
                let keys = app.catalog.items[app.layout].keys.len();
                assert_eq!(app.key_regions.len(), keys + slots);
                for (i, region) in app.key_regions.iter().enumerate() {
                    let r = region.bounds;
                    assert!(r.width() > 0 && r.height() > 0);
                    let kind = if i < keys { "key" } else { "mouse" };
                    writeln!(geometry, "{name}\t{kind}\t{i}\t{}\t{}\t{}\t{}",
                        r.left, r.top, r.right, r.bottom).unwrap();
                }
                for &(item, _) in app.order() {
                    let id = egui::Id::new(("halljoy-tab", item as u8));
                    let rect = ctx.read_response(id).unwrap().rect;
                    let [l,t,r,b] = [rect.left(),rect.top(),rect.right(),rect.bottom()]
                        .map(|x| (x*scale).round() as i32);
                    assert!(r > l && b > t);
                    writeln!(geometry, "{name}\ttab\t{}\t{l}\t{t}\t{r}\t{b}", item as u8).unwrap();
                }
            }
            render.consume(&ctx,output,(pass==5).then_some(&mut surface));
        }
        surface.write(dest.join(format!("{name}.ppm")));
    }
    geometry.flush().unwrap();
}
