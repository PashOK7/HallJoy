use super::*;
use crate::qualification::{ensure, Receipt, Trace, replay::Replay};
#[derive(Clone,Copy,PartialEq)]
enum Variant{
    Stock,Extra,Nonphysical,Aliases,Unbound,One,Unknown,Remap,Partial,Conflict,Absent,Malformed,
    OtherFirmware,Padded,OtherScale,NoScale,Wrong,White,Suffix,Controller,Denied
}
use Variant::*;

fn run(board:Board,case:Variant)->io::Result<Trace>{
    let raw=board==Board::Viper;
    let product=if raw || board==Board::Na87{0x7372}else{0x7474};
    let factory=board.factory();
    let mut w=Replay::new(move |wire,q,m|{
        ensure(m==Output::Interrupt&&q.len()==63,"Witmod transport")?;
        if case==Denied{return Err(io::ErrorKind::PermissionDenied.into());}
        let mut p=vec![0;64];p[0]=1;p[1]=q[0];
        match (q[0],q[5]){
            (0x0d,0)=>{
                let identity=match case{
                    Wrong=>"M484,01,KB,FR,7187_OTHER,V1",
                    White=>"M484,01,KB,FR,GK8163WHERGB,V1.13.08",
                    Suffix=>"M484,01,KB,FR,GK8163HERGBX,V1.13.08",
                    Controller=>"M483,01,KB,FR,GK8163HERGB,V1.13.08",
                    Padded=>"M484 ,01,KB,FR,GK8163HERGB ,V2.2.6   ",
                    OtherFirmware=>"M484,01,KB,FR,GK8163HERGB,V1.13.06",
                    _ if board==Board::Na87=>"M484,01,KB,FR,GK8260HERGB,V1.13.08",
                    _ if raw=>"M484,01,KB,FR,GK8163HERGB,V1.13.08",
                    _=>"M484,01,KB,FR,7187_AUSXHERGB ,V1_13_05",
                };
                p[5]=(5+identity.len())as u8;
                p[6..6+identity.len()].copy_from_slice(identity.as_bytes());
                wire.replies.push_back(p);
            }
            (0x21,4)=>{
                if case==NoScale{return Ok(());}
                p[5..8].copy_from_slice(&[2,4,if case==OtherScale{39}else{40}]);
                wire.replies.push_back(p);
            }
            (0x10,0)=>{
                if case==Absent{return Ok(());}
                let mut extra=0;
                for row in 0..if case==Partial{3}else{6}{
                    let mark=if row==5{[255,255]}else{[0,row as u8+1]};
                    p[3..6].copy_from_slice(&[mark[0],mark[1],if case==Malformed{255}else{22}]);
                    for col in 0..22{
                        let i=row*22+col;
                        let k=factory[i];
                        p[6+col]=match case{
                            Extra if k==0&&extra<10=>{extra+=1;30}
                            Nonphysical if k==0=>255,
                            Aliases=>4,
                            Unbound=>0,
                            One=>if i==68{4}else{0},
                            Unknown if k==4=>0xf3,
                            Remap if k==4=>16,
                            _=>k
                        };
                    }
                    wire.replies.push_back(p.clone());
                    if case==Conflict{
                        p[6]^=1;
                        wire.replies.push_back(p);
                        break;
                    }
                }
            }
            (0x21,3)|(0x23,0)=>{}
            (0x21,2) if !raw=>{
                for i in 0..SLOTS{
                    // NA87 also requests positions supplied only by a complete
                    // live map. Aliases deliberately assigns every slot to A.
                    let subscribed=factory[i]!=0 || (board==Board::Na87 && case==Aliases);
                    ensure((q[6+i%COLUMNS]&(1<<(i/COLUMNS))!=0)==subscribed,"Witmod physical subscription")?;
                }
                for (col,depth) in [(2,20),(4,40),(2,0),(4,0)]{
                    p[5..10].copy_from_slice(&[3,1,3,col,depth]);
                    wire.replies.push_back(p.clone());
                }
                wire.replies.push_back(vec![]);
            }
            (0x23,1) if raw=>{
                for frame in 0..5{
                    for row in 0..6{
                        p[4..6].copy_from_slice(&[row+1,44]);
                        for (col,adc) in p[6..50].chunks_exact_mut(2).enumerate(){
                            let value:u16=match(row,col,frame){(3,2,1)=>2000,(3,4,1|2)=>1600,_=>2400};
                            adc.copy_from_slice(&value.to_be_bytes());
                        }
                        wire.replies.push_back(p.clone());
                    }
                }
                wire.replies.push_back(vec![]);
            }
            _=>return Err(io::Error::other("Witmod unsupported command")),
        }
        Ok(())
    });
    w.accept_map=true;
    let mut trace=Trace::default();
    let mut chord=None;
    let mut independent=false;
    let s=drive(&mut w,(0x0416,product),|v|{
        if v[4]>0.&&v[7]>0.{chord=Some(*v);}
        independent|=v[4]==0.&&v[7]>0.;
        trace.frame(v)
    });
    if matches!(case,Wrong|White|Suffix|Controller|Denied)||(!raw&&case==OtherScale){
        ensure(s.is_err()&&trace.frames==0&&!w.writes.iter().any(|(p,_)|matches!((p[0],p[5]),(0x21,2)|(0x23,1))),"Witmod denied subscription")?;
        return Ok(trace);
    }
    s?;
    let (preset,map)=w.staged.ok_or_else(||io::Error::other("Witmod missing layout"))?;
    ensure(preset==if raw{"ARDOR GAMING Viper ANSI"}else if board==Board::Na87{"IROK NA87 Mag ANSI"}else{"E-YOOSO HZ-94 ANSI"},"Witmod automatic layout")?;
    ensure(w.writes.last().map(|(q,_)|(q[0],q[5]))==Some(if raw{(0x23,0)}else{(0x21,3)}),"Witmod stop")?;
    let held=chord.ok_or_else(||io::Error::other("Witmod no chord"))?;
    ensure(held[16]==0.&&independent&&trace.peak==2,"Witmod double publication")?;
    if matches!(case,Unknown|Absent|Partial|Malformed|Conflict){
        ensure(map.is_empty(),"Witmod partial metadata used")?;
    }else{
        ensure(map.len()==if raw{82}else if board==Board::Na87{90}else{94}&&crate::verified_layout::representable(&map),"Witmod invalid overlay")?;
        if case==Remap{
            let remapped=crate::verified_layout::remap_depths(&held,&map);
            ensure(remapped[4]==0.&&remapped[16]==held[4]&&remapped[7]==held[7],"Witmod remap")?;
        }
    }
    Ok(trace)
}
pub(crate) fn qualify(viper:bool)->io::Result<Receipt>{
    let mut r=Receipt::default();
    let b=if viper{Board::Viper}else{Board::Hz94};
    let mut cases=vec![Stock,Extra,Nonphysical,Aliases,Unbound,One,Unknown,Remap,Partial,Conflict,Absent,Malformed];
    if viper{cases.extend([OtherFirmware,Padded,OtherScale,NoScale]);}
    for c in cases{r.sample(&run(b,c)?)?;}
    let denied:&[Variant]=if viper{&[White,Suffix,Controller,Denied]}else{&[Wrong,OtherScale,Denied]};
    for &c in denied{r.refused(run(b,c)?.frames==0,"Witmod unexpected input")?;}
    r.record("physical_channels",b.factory().iter().filter(|&&k|k!=0).count());
    r.record("proof_to_subscribe",1);
    Ok(r)
}
#[test]fn viper_qualification(){qualify(true).unwrap();}
#[test]fn hz94_qualification(){qualify(false).unwrap();}

pub(crate) fn na87()->io::Result<()>{
    for case in [Stock,Aliases,Unbound,Unknown,Remap,Absent,Partial,Conflict,Malformed]{
        run(Board::Na87,case)?.chord()?;
    }
    for case in [Wrong,Controller,OtherScale,Denied]{
        ensure(run(Board::Na87,case)?.frames==0,"NA87 foreign board subscription")?;
    }
    Ok(())
}
