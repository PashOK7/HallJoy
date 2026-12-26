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
  const calls=[], draws=[], timers=[];
  const clears=[];
  const ctx={setTransform(){}, beginPath(){},rect(){},clip(){},clearRect(...r){clears.push(r);}, save(){}, translate(){}, scale(){}, restore(){}};
  const sandbox={
    document:{getElementById:()=>({getContext:()=>ctx, style:{}})},
    window:{devicePixelRatio:1}, innerWidth:1280, innerHeight:720,
    location:{search:query}, URLSearchParams, ReadableStream, AbortController, performance:{now:()=>now},
    addEventListener(){}, requestAnimationFrame(fn){frame=fn;},
    setTimeout(fn,delay){const t={fn,at:now+delay};timers.push(t);return t;},
    clearTimeout(id){const i=timers.indexOf(id);if(i>=0)timers.splice(i,1);},
    fetch(url,{signal}={}){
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
                       rawMode=false,ms=3,status=200,broken=false,smooth=false,n=1,taps=false,tap,active=true,stream=false}={}){
    assert.equal(calls.length,1, 'one HTTP request must already be waiting');
    const headers={'X-HallJoy-Scene':scene,'X-HallJoy-Revision':revision,
      'Content-Type':compact?'application/octet-stream':'application/json'};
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
  return {time, frame(t){time(t);frame(t);},calls,draws,send,clears};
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
  async function open(smooth=false){
    const f=fixture(page);
    await f.send({stream:true,taps:true,revision:number,smooth});
    f.frame(0);
    assert.equal(f.calls[0].url,'/stream?after='+number+'&scene='+number);
    let stream;
    const body=new ReadableStream({start(controller){stream=controller;}});
    f.calls[0].signal.addEventListener('abort',()=>stream.error(new Error('aborted')));
    f.calls.shift().resolve({ok:true,headers:{get:k=>k==='X-HallJoy-Stream'?'1':'application/octet-stream'},body});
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
    const metrics=new URL(f.calls[0].url,'http://localhost').searchParams;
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
