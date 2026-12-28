// Run with Node.js. Use the actual Browser Source script, a deterministic
// refresh clock and a deferred HTTP response. No browser, OBS or real keys.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const assert = require('node:assert/strict');

const file = path.resolve(__dirname, '../../src/HallJoyApp/catalog/input_overlay.html');
const page = fs.readFileSync(file, 'utf8');
const number = '18446744073709551614';
const flush = () => new Promise(resolve => setImmediate(resolve));
function fixture(html, query='') {
  let now=0, frame;
  const calls=[], draws=[], timers=[], reports=[];
  const clears=[];
  const ctx={setTransform(){}, beginPath(){},rect(){},clip(){},clearRect(...r){clears.push(r);}, save(){}, translate(){}, scale(){}, restore(){}};
  const sandbox={
    document:{getElementById:()=>({getContext:()=>ctx, style:{}})},
    window:{devicePixelRatio:1}, innerWidth:1280, innerHeight:720,
    location:{search:query}, URLSearchParams, ReadableStream, AbortController, performance:{now:()=>now},
    addEventListener(){}, requestAnimationFrame(fn){
      assert(!frame,'multiple callbacks queued for the same refresh');
      frame=fn;
    },
    setTimeout(fn,delay){const t={fn,at:now+delay};timers.push(t);return t;},
    clearTimeout(id){const i=timers.indexOf(id);if(i>=0)timers.splice(i,1);},
    fetch(url,{signal}={}){
      if(url.startsWith('/client_perf?')){reports.push(url);return Promise.resolve({ok:true});}
      return new Promise((resolve,reject)=>{
        const request={url,resolve,at:now,signal};
        calls.push(request);
        signal?.addEventListener('abort',()=>{
          const i=calls.indexOf(request);
          if(i>=0)calls.splice(i,1);
          reject(new Error('request timeout'));
        },{once:true});
      });
    },
    painted(k,value){draws.push({at:now,value,label:k.label});}
  };
  vm.runInNewContext(html.split('<script>')[1].split('</script>')[0]+'\ndrawKey=painted;',sandbox);
  function time(t){
    assert(t>=now);
    now=t;
    for(const timer of timers.splice(0)){
      if(timer.at<=t)timer.fn(); else timers.push(timer);
    }
  }
  async function send({revision='0',scene=number,label='Space',raw=0,out=0,compact=false,
                       rawMode=false,ms=3,status=200,broken=false,smooth=false,n=1,taps=false,tap,active=true,stream=false,delta=false}={}){
    assert.equal(calls.length,1, 'one HTTP request must already be waiting');
    const headers={'X-HallJoy-Scene':scene,'X-HallJoy-Revision':revision,
      'Content-Type':compact?'application/octet-stream':'application/json'};
    if(delta)headers['X-HallJoy-Delta']='1';
    if(stream)headers['X-HallJoy-Stream']='1';
    if(taps)headers['X-HallJoy-Taps']='1';
    headers['X-HallJoy-Active']=active?'1':'0';
    const data=new DataView(new ArrayBuffer(broken?2:4*n+(tap?6:0)));
    if(tap)tap.forEach((v,i)=>data.setUint16(4*n+i*2,v,true));
    data.setUint16(0,raw,true);
    if(!broken)data.setUint16(2,out,true);
    calls.shift().resolve({status,ok:status===200,headers:{get:k=>headers[k]},
      json:async()=>({keys:Array.from({length:n},(_,i)=>({hid:44+i,x:46*(i%20),y:46*Math.floor(i/20),
        w:n===1?180:40,h:40,label:i?String(i):label,raw,out})),
          effects:{smoothing:smooth},strengths:{smoothing:15},settings:{refreshMs:ms,useRawDepth:rawMode}}),
      arrayBuffer:async()=>data.buffer});
    await flush();
  }
  return {time, frame(t){time(t);const fn=frame;frame=undefined;fn?.(t);},
    pending:()=>!!frame,calls,draws,send,clears,reports};
}

async function edge(html,hz,old){
  const step=1000/hz;
  const f=fixture(html);
  f.frame(0);
  await f.send();
  f.frame(step);
  if(old)await f.send();
  f.time(step*1.25);
  if(!old) {
    assert.equal(f.calls[0].url,'/live?after=0&scene='+number);
    await f.send({revision:number,raw:1000,out:800,compact:true});
    f.time(step*1.25+3.1);
    assert.equal(f.calls[0].url,'/live?after='+number+'&scene='+number);
  }
  f.frame(2*step);
  if(old) {
    assert.equal(f.draws.at(-1).value,0);
    await f.send({raw:1000,out:800});
    f.frame(3*step);
  }
  const pressed=f.draws.at(-1);
  assert.equal(pressed.value,0.8);
  assert.equal(pressed.at,(old?3:2)*step);
  if(!old){
    f.time(2.5*step);
    await f.send({compact:true,revision:'2'});
    f.frame(3*step);
    assert.equal(f.draws.at(-1).value,0);
    assert.equal(f.calls.length,1);
    f.frame(4*step);
    assert.equal(f.draws.length,3,'no repaint when settled');
    assert(!f.pending(),'settled long-poll client sleeps between events');
    await f.send({scene:'3',revision:'3',label:'New',raw:750,out:250,rawMode:true});
    f.frame(5*step);
    assert.deepEqual(f.draws.at(-1),{at:5*step,value:0.75,label:'New'});
  }
  return pressed.at-1.25*step;
}

async function checkStream(){
  const packet=(kind,raw=0,out=0,tap=[])=>{
    const len=kind>1?1:5+2*tap.length;
    const bytes=Buffer.alloc(len+4);
    bytes.writeUInt32LE(len);bytes[4]=kind;
    if(kind<2){
      bytes.writeUInt16LE(raw,5);bytes.writeUInt16LE(out,7);
      tap.forEach((v,i)=>bytes.writeUInt16LE(v,9+2*i));
    }
    return bytes;
  };
  async function open(smooth=false,n=1){
    const f=fixture(page);
    await f.send({stream:true,taps:true,revision:number,smooth,delta:n>1,n});
    f.frame(0);
    assert.equal(f.calls[0].url,'/stream?after='+number+'&scene='+number+(n>1?'&delta=1':''));
    let stream;
    const body=new ReadableStream({start(controller){stream=controller;}});
    f.calls[0].signal.addEventListener('abort',()=>stream.error(new Error('aborted')));
    f.calls.shift().resolve({ok:true,headers:{get:k=>k==='Content-Type'?'application/octet-stream':'1'},body});
    await flush();
    return {f,stream};
  }
  for(const hz of [30,60,144,240]){
    const {f,stream}=await open();
    const step=1000/hz;
    f.time(step*.8);
    for(const byte of Buffer.concat([packet(3),packet(1,980,810)])){
      stream.enqueue(Uint8Array.of(byte));
    }
    await flush();
    f.frame(step);
    assert.equal(f.draws.at(-1).value,.81);
    stream.enqueue(Buffer.concat([packet(1,800,400),packet(1,120,40),packet(1)]));
    await flush();
    f.frame(step*2);
    assert.equal(f.draws.at(-1).value,0);
    stream.enqueue(packet(1,0,0,[0,700,400]));
    await flush();
    f.frame(step*3);
    assert.equal(f.draws.at(-1).value,.4);
    f.frame(step*4);
    assert.equal(f.draws.at(-1).value,0);
    stream.enqueue(Buffer.concat([packet(1,900,700),packet(0)]));
    await flush();
    f.frame(step*5);
    assert.equal(f.draws.at(-1).value,0,'no residual press after disconnect');
    assert.equal(f.calls.length,0,'one receive for the whole burst');
    stream.enqueue(packet(2));
    await flush();
    assert.equal(f.calls[0].url,'/state');
    await f.send({scene:'1',label:'Replaced',raw:750,out:350});
    f.frame(step*6);
    assert.equal(f.draws.at(-1).label,'Replaced');
    assert.equal(f.draws.at(-1).value,.35);
  }
  {
    const {f,stream}=await open();
    f.time(10);
    stream.enqueue(packet(1,900,700));
    await flush();
    f.time(29);
    stream.enqueue(packet(1,990,750));
    await flush();
    f.frame(30);
    f.frame(5010);
    const metrics=new URL(f.reports[0],'http://localhost').searchParams;
    assert.equal(metrics.get('paint_peak_us'),'1000');
    assert.equal(metrics.get('first_peak_us'),'20000');
    assert.equal(metrics.get('coalesced'),'1');
  }
  {
    const {f,stream}=await open();
    stream.enqueue(packet(1,1000,900));
    await flush();
    f.frame(10);
    for(const t of [1000,2000,3000]){
      f.time(t);
      stream.enqueue(packet(3));
      await flush();
      f.frame(t);
      assert.equal(f.calls.length,0,'heartbeat keeps a healthy connection');
      assert.equal(f.draws.at(-1).value,.9,'a steady hold never expires');
    }
    f.time(5601);
    await flush();
    assert.equal(f.calls[0].url,'/state','silent body is aborted after missed heartbeats');
    await f.send({stream:true,taps:true,revision:'2',out:900,raw:1000});
    f.frame(5602);
    assert.equal(f.draws.at(-1).value,.9,'successful handover preserves a hold');
  }
  {
    const {f,stream}=await open(true);
    f.frame(8);
    assert(!f.pending(),'a quiet stream has no animation loop');
    for(let i=1;i<=5;i++){
      f.time(1000*i);
      stream.enqueue(packet(3));await flush();
      assert(!f.pending(),'heartbeat must not wake the renderer');
    }
    assert.equal(f.reports.length,1,'last active interval still reported at rest');
    assert.equal(new URL(f.reports[0],'http://localhost').searchParams.get('frame_gap_us'),'0');
    stream.enqueue(packet(1,1000,1000));await flush();
    assert(f.pending());
    f.frame(5008);
    const expected=1-Math.pow(.15*.82,8/16.6667);
    assert(Math.abs(f.draws.at(-1).value-expected)<1e-6,'use one measured refresh after idle');
    for(let i=1;i<=14;i++)f.frame(5008+8*i);
    assert(!f.pending(),'smoothing terminates and sleeps');
    assert.equal(f.draws.at(-1).value,1);
    stream.enqueue(packet(1));await flush();
    f.frame(5300);
    assert(f.draws.at(-1).value<.5,'release starts on the next frame');
  }
  {
    const {f,stream}=await open();
    f.time(4);
    stream.enqueue(packet(2));
    await flush();
    await f.send({stream:true,taps:true,revision:'2'});
    let next;
    const body=new ReadableStream({start(controller){next=controller;}});
    f.calls.shift().resolve({ok:true,headers:{get:k=>k==='Content-Type'?'application/octet-stream':'1'},body});
    await flush();
    next.enqueue(packet(1,0,0,[0,700,400]));
    await flush();
    f.frame(16);
    assert.equal(f.draws.at(-1).value,.4,'tap arriving before a same-layout refresh survives');
    f.frame(32);
    assert.equal(f.draws.at(-1).value,0);
    f.time(34);
    next.enqueue(packet(1,0,0,[0,950,900]));await flush();
    f.time(130);
    next.enqueue(packet(1,0,0,[0,300,250]));await flush();
    f.frame(133);
    assert.equal(f.draws.at(-1).value,.25,'expired peak cannot mask a new lighter tap');
    f.frame(150);
    assert.equal(f.draws.at(-1).value,0);
  }
  function delta(changes,taps=[]){
    const len=3+6*(changes.length+taps.length);
    const bytes=Buffer.alloc(4+len);
    bytes.writeUInt32LE(len);bytes[4]=4;
    bytes.writeUInt16LE(changes.length,5);
    [...changes,...taps].forEach((row,i)=>row.forEach((v,j)=>bytes.writeUInt16LE(v,7+i*6+j*2)));
    return bytes;
  }
  {
    const {f,stream}=await open(false,8);
    const values=()=>Array.from({length:8},(_,i)=>f.draws.findLast(x=>x.label===(i?String(i):'Space'))?.value);
    const first=delta([[0,500,450],[5,1000,900]]);
    f.time(1);
    // Nonzero byte offset, split count, complete and split records, then a
    // heartbeat, two deltas and an inter-frame tap in one read.
    for(const byte of first)stream.enqueue(Uint8Array.of(byte));
    await flush();f.frame(4);
    assert.deepEqual(values(),[.45,0,0,0,0,.9,0,0]);
    const batch=Buffer.concat([packet(3),delta([[1,800,600]]),delta([[1,0,0],[5,950,850]],[[6,550,480]])]);
    f.time(5);
    stream.enqueue(Buffer.concat([Buffer.alloc(13),batch]).subarray(13));await flush();
    f.frame(8);
    assert.deepEqual(values(),[.45,.6,0,0,0,.85,.48,0]);
    f.frame(12);
    assert.deepEqual(values(),[.45,0,0,0,0,.85,0,0]);
    const absolute=Buffer.alloc(5+8*4);
    absolute.writeUInt32LE(33);
    absolute[4]=1;
    absolute.writeUInt16LE(410,5+7*4);
    absolute.writeUInt16LE(330,7+7*4);
    stream.enqueue(absolute);await flush();
    f.frame(16);
    assert.deepEqual(values(),[0,0,0,0,0,0,0,.33]);
    stream.enqueue(delta([],[[2,500,420]]));await flush();
    f.frame(20);
    assert.deepEqual(values(),[0,0,.42,0,0,0,0,.33]);
    absolute.fill(0,4);
    stream.enqueue(absolute);await flush();f.frame(24);
    assert.deepEqual(values(),Array(8).fill(0));
    stream.enqueue(delta([[0,70,50]]));await flush();
    assert.equal(f.calls[0].url,'/state','inactive streams must resume with an absolute state');
    f.time(5010);
    const metrics=new URL(f.reports[0],'http://localhost').searchParams;
    assert.equal(metrics.get('delta_packets'),'4');
    assert.equal(metrics.get('state_packets'),'2');
    assert.equal(metrics.get('stream_errors'),'1');
    assert.equal(metrics.get('batch_peak'),'2');
  }
  for(const broken of [
    delta([[1,800,500],[1,600,500]]),delta([[0,1001,500]]),delta([[0,800,700]],[[9,100,30]]),
    delta([[8,80,40]]), Buffer.from([3,0,0,0,4,3,0]),Buffer.from([1,0,0,0,4]),
  ]){
    const {f,stream}=await open(false,8);
    stream.enqueue(broken);await flush();f.frame(10);
    assert.equal(f.calls[0].url,'/state','invalid delta requires a fresh snapshot');
    assert.equal(f.draws.length,8,'invalid frame never partially applies');
  }
  for(const invalid of [null,Buffer.from([0,0,0,0]),Buffer.from([255,255,255,255]),
                         Buffer.from([1,0,0,0,9]),packet(1,0,0,[1,500,500])]){
    const {f,stream}=await open();
    if(invalid)stream.enqueue(invalid); else stream.close();
    await flush();
    assert.equal(f.calls[0].url,'/state','never replay the stream opening cursor');
    await f.send({stream:true,taps:true,raw:500,out:450,revision:'2'});
    f.frame(10);
    assert.equal(f.draws.at(-1).value,.45);
  }
  {
    const {f,stream}=await open(true);
    stream.enqueue(packet(1,1000,1000));
    await flush();
    f.frame(16);
    assert(f.draws.at(-1).value>.8);
    stream.enqueue(packet(0));
    await flush();
    f.frame(32);
    assert.equal(f.draws.at(-1).value,0,'pause bypasses smoothing');
    stream.enqueue(packet(1,1000,900));
    await flush();
    f.frame(48);
    stream.enqueue(packet(1).subarray(0,6));
    stream.close();
    await flush();
    assert.equal(f.calls[0].url,'/state');
    await f.send({status:503});
    f.frame(49);
    assert.equal(f.draws.at(-1).value,0,'lost host clears even a smoothed key');
    f.frame(60);
    await f.send({stream:true,taps:true,revision:'9',out:450,raw:500});
    f.frame(64);
    assert.equal(f.draws.at(-1).value,.45);
    assert.equal(f.calls[0].url,'/live?after=9&scene='+number+'&taps=1');
    f.time(1060);
    await f.send({stream:true,taps:true,revision:'10',compact:true});
    assert.equal(f.calls[0].url,'/stream?after=10&scene='+number,'automatic stream recovery');
    f.time(2270);
    await flush();
    assert.equal(f.calls[0].url,'/state','stalled stream connection is aborted');
  }
  {
    const f=fixture(page);
    await f.send({raw:1000,out:800,smooth:true});
    f.frame(5);
    await f.send({scene:'1',smooth:true});
    f.frame(10);
    assert.equal(f.draws.at(-1).value,0,'same geometry, different scene');
    await f.send({scene:'1',compact:true,out:900,raw:950});
    f.frame(26);
    assert(f.draws.at(-1).value>.7);
    const pending=f.calls[0];
    f.time(2630);
    await flush();
    assert.equal(pending.signal.aborted,true);
    f.frame(2631);
    assert.equal(f.draws.at(-1).value,0,'stalled long poll releases');
    f.frame(2650);
    assert.equal(f.calls[0].url,'/state');
    await f.send({status:401});
    assert.equal(f.calls[0].url,'/');
    f.time(3860);
    await flush();
    f.frame(3900);
    assert.equal(f.calls[0].url,'/state','cookie refresh also has a deadline');
  }
  console.log('overlay stream: split packets, latest state, taps, disconnect, resync, bounded fallback PASS');
}

(async()=>{
  await checkStream();
  for(const hz of [30,60,144,240]){
    const after=await edge(page,hz,false);
    if(process.argv[2]){
      const before=await edge(fs.readFileSync(process.argv[2],'utf8'),hz,true);
      console.log(hz+' Hz, simulated key to draw '+before.toFixed(2)+' -> '+after.toFixed(2)+' ms');
    }
  }
  const f=fixture(page);
  await f.send({ms:60,smooth:true});
  f.frame(17);f.frame(34);f.frame(59);
  assert.equal(f.calls.length,0);
  f.time(60);
  await f.send({revision:'1',raw:1000,out:1000,compact:true});
  f.frame(76);
  assert(f.draws.at(-1).value>0.8 && f.draws.at(-1).value<1);
  for(let i=1;i<20;i++) f.frame(76+17*i);
  assert.equal(f.draws.at(-1).value,1);
  assert.equal(f.calls.length,1);
  await f.send({compact:true,broken:true});
  f.frame(410);
  assert.equal(f.calls.length,0);
  f.frame(465);
  assert.equal(f.calls[0].url,'/state');
  await f.send({status:401});
  assert.equal(f.calls[0].url,'/');
  await f.send();
  f.frame(960);
  assert.equal(f.calls[0].url,'/state');
  await f.send({revision:null,scene:null});
  f.frame(980);
  assert.equal(f.calls[0].url,'/state','older host retains frame polling');
  const brief=fixture(page);
  await brief.send({taps:true});
  brief.frame(4);
  assert.match(brief.calls[0].url,/&taps=1$/);
  await brief.send({taps:true,compact:true,tap:[0,700,400]});
  brief.frame(16);
  assert.equal(brief.draws.at(-1).value,.4);
  brief.frame(32);
  assert.equal(brief.draws.at(-1).value,0);
  await brief.send({taps:true,compact:true,raw:500,out:300});
  brief.time(36);
  await brief.send({taps:true,compact:true});
  brief.frame(48);
  assert.equal(brief.draws.at(-1).value,.3,'tap between paints');
  brief.frame(65);
  assert.equal(brief.draws.at(-1).value,0);
  await brief.send({taps:true,compact:true,raw:900,out:750});
  brief.time(69);
  await brief.send({taps:true,compact:true,active:false});
  brief.frame(78);
  assert.equal(brief.draws.at(-1).value,0,'no tap after source loss');
  // Probe real atlas packing, rebasing and per-scene ownership with a
  // numeric image factory. The idle blits must not need either factory.
  const images=[];
  function makeCard(){
    const pixels=new Map();
    let position;
    return {pixels,getContext:()=>({save(){},restore(){},setTransform(){},
      beginPath(){},clip(){},rect(x,y){position=x+':'+y;},
      drawImage(img){pixels.set(position,img.id);}})};
  }
  const sandbox={document:{createElement:makeCard,getElementById:()=>({getContext:()=>( {
    save(){},restore(){},setTransform(){},
    drawImage(img,x,y){images.push(img.pixels?img.pixels.get(x+':'+y):img.id);}
  })})},location:{search:''},URLSearchParams,performance:{now:()=>0},addEventListener(){},assert};
  vm.runInNewContext(page.split('<script>')[1].split('resize();poll(performance.now());')[0]+`
    let builds=0;
    getSprite=()=>({id:++builds,width:136,height:136});
    getLabelSprite=()=>({id:++builds,width:60,height:60});
    const paint=k=>drawKey(k,k.depth,{}, {}, {}, {});
    const k={x:1,y:2,w:40,depth:0};
    prepareScene({keys:[k]}, {}, {});
    assert(k._stamp&&k._stamp.card===k._text.card);
    paint(k);paint(k);k.depth=.5;paint(k);k.depth=0;paint(k);
    const next={x:1,y:2,w:40,depth:0};
    prepareScene({keys:[next]}, {}, {});
    paint(next);
    assert.notEqual(k._stamp.card,next._stamp.card);
    const cache=new PixelCache(3,10);
    cache.put(1,{width:2,height:2});
    cache.put(2,{width:2,height:2});
    assert(cache.get(1));
    cache.put(3,{width:2,height:2});
    assert(!cache.get(2));
    cache.put(4,{width:11,height:1});
    assert(!cache.get(4));assert.equal(cache.pixels,8);
    cache.clear();assert.equal(cache.pixels,0);`,sandbox);
  assert.deepEqual(images,[1,2,1,2,3,4,1,2,5,6]);
  const many=fixture(page);
  await many.send({n:100});
  many.frame(5);
  assert.equal(many.draws.length,100);
  await many.send({n:100,compact:true,revision:'2',raw:750,out:400});
  many.frame(20);
  const updated=many.draws.length-100;
  assert(updated>0&&updated<30,'only damaged keys should be redrawn: '+updated);
  assert(many.clears.at(-1)[2]<1280);
  const paused=many.draws.length;
  many.frame(40);
  assert.equal(many.draws.length,paused);
  await many.send({n:100,compact:true,revision:'3'});
  many.frame(60);
  assert.equal(many.draws.length,paused+updated);
  console.log('overlay 100 keys, one corner changed: '+updated+' drawn');
  const stress=fixture(page,'?synthetic=1');
  await stress.send();
  stress.frame(10);stress.frame(50);
  assert.equal(stress.calls.length,0);
  console.log('OVERLAY_LATENCY=PASS');
})().catch(err=>{console.error(err);process.exitCode=1;});
