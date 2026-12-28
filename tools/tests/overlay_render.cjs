// Optional headless numerical regression check. Node 22 + Playwright.
// Uses an isolated HallJoy test pipe. No hardware, profiles or screen capture.
// Run from the repository root. See docs/development/INPUT_OVERLAY_NOTES.md.
'use strict';
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {once}=require('node:events');
const {existsSync,readFileSync}=require('node:fs');
const {createServer}=require('node:net');
const {resolve}=require('node:path');
const {chromium}=require('playwright');

const args=process.argv.slice(2);
const workload=args.includes('--workload');
const exe=resolve(args.find(arg=>arg!=='--workload')||'build/obj/ReleaseCandidate/x64/HallJoy.exe');
const installed='C:/Program Files/Google/Chrome/Application/chrome.exe';
const executablePath=process.env.HALLJOY_CHROMIUM||
  (process.platform==='win32'&&existsSync(installed)?installed:undefined);
const html=readFileSync(resolve(__dirname,'../../src/HallJoyApp/catalog/input_overlay.html'),'utf8');
const script=html.split('<script>')[1].split('</script>')[0];

function distribution(samples){
  samples.sort((a,b)=>a-b);
  const q=p=>Number(samples[Math.floor((samples.length-1)*p)].toFixed(2));
  return {p50:q(.5),p95:q(.95),max:q(1),mean:Number((samples.reduce((a,b)=>a+b)/samples.length).toFixed(2))};
}

// The clock includes the JS -> Node binding and the isolated stdin pipe.
// These are submission or forced readback times, never scanout latency.
async function latency(readback){
  const wait=ms=>new Promise(r=>setTimeout(r,ms));
  const result=[];
  const oldRender=render,oldChange=changedAt,oldDraw=drawKey;
  let wake=null,active=null,frames=0;
  changedAt=function(t){
    if(active)active.arrived=t;
    oldChange(t);
  };
  drawKey=function(k,v,...args){
    if(active&&k.hid===44&&k.raw===active.raw)active.value=v;
    oldDraw(k,v,...args);
  };
  render=function(...args){
    frames++;
    oldRender(...args);
    if(active?.value===undefined)return;
    const submitted=performance.now();
    if(readback)ctx.getImageData(0,0,1,1);
    result.push({...active,submitted,end:performance.now()});
    active=null;
    wake();
  };
  try{
    // Start the idle check after initial layout and trailing calibration.
    const limit=performance.now()+3000;
    while(paintQueued||dirty){
      if(performance.now()>limit)throw new Error('initial page did not settle');
      await wait(25);
    }
    const start=frames;
    await wait(250);
    const idle=frames-start;
    for(let i=0;i<72;i++){
      await wait(22+(i*19%33));
      await new Promise((ok,fail)=>{
        const timeout=setTimeout(()=>fail(new Error('missing Space event '+i)),3000);
        wake=()=>{clearTimeout(timeout);ok();};
        const down=i%2===0;
        active={raw:down?1000:0,t:performance.now()};
        window.simulateSpace(down).catch(fail);
      });
    }
    return {idle,keys:latest.keys.length,events:result.slice(8)};
  }finally{drawKey=oldDraw;changedAt=oldChange;render=oldRender;}
}

// Compare the same live script with its damage regions enabled and disabled,
// reading RGBA bytes via identical Canvas2D settings. Force software
// rendering so browser/GPU driver antialiasing cannot mask a stale pixel.
function exercise({source,scene,style,work}){
  scene.effects.smoothing=false;
  if(style==='bare')for(const k in scene.effects)scene.effects[k]=false;
  if(style==='iso'){
    for(const k in scene.strengths)scene.strengths[k]=100;
    scene.fillDirection='bottom-up';
    scene.labelStyle.size=23;scene.labelStyle.shadow=100;
    scene.accent={r:255,g:27,b:120};
    const enter=scene.keys.find(k=>k.hid===40);
    Object.assign(enter,{notchW:26,notchY:40,y:enter.y-46,h:86});
    scene.keys=scene.keys.filter(k=>k.hid!==49);
  }
  if(style==='custom'){
    scene.keys=scene.keys.slice(0,12);
    scene.keys.forEach((k,i)=>Object.assign(k,{x:24*(i%6),y:24*Math.floor(i/6),w:22,h:20}));
    scene.keys[5].x=294;
  }
  function harness(force){
    const c=document.createElement('canvas');
    const doc={getElementById:()=>c,createElement:name=>document.createElement(name)};
    const sim=new Function('document','requestAnimationFrame','fetch','addEventListener','setTimeout','s','force',source+
      '\nlatest=s;liveCursor="hold";neutral=false;polling=true;'+
      'if(force)clipDamage=()=>null;'+
      'return {ctx,canvas,render,applyCompact,keys:s.keys,mark:()=>{dirty=true;}}');
    const ignore=()=>{};
    const app=sim(doc,ignore,()=>new Promise(()=>{}),ignore,ignore,structuredClone(scene),force);
    if(work)return app;
    return values=>{
      for(let i=0;i<app.keys.length;i++)app.keys[i].raw=app.keys[i].out=values[i]||0;
      app.mark();
      app.render();
      return app.ctx.getImageData(0,0,app.canvas.width,app.canvas.height).data;
    };
  }
  if(work){
    // Identical depth waveforms every run. Force completion of queued work
    // without measuring network scheduling or full-canvas pixel copies.
    const app=harness(false);
    const indices=work.keys.map(h=>app.keys.findIndex(k=>k.hid===h));
    if(indices.includes(-1))throw new Error('test layout changed');
    const packet=new DataView(new ArrayBuffer(app.keys.length*4));
    const flush=()=>app.ctx.getImageData(0,0,1,1);
    app.render();flush();
    function frame(j){
      for(const [i,index] of indices.entries()){
        const v=work.binary?j%2*1000:Math.round((1+Math.sin(j*.125+(i+1)*1.478))*500);
        packet.setUint16(index*4,v,true);packet.setUint16(index*4+2,v,true);
      }
      const start=performance.now();
      app.applyCompact(packet,true,true,start);
      app.render();flush();
      return performance.now()-start;
    }
    const cycle=()=>Array.from({length:80},(_,i)=>frame(i));
    cycle();
    return cycle();
  }
  const full=harness(true),partial=harness(false);
  let count=0,start;
  function step(input={},release=false){
    const values=scene.keys.map((k,i)=>input[i]??input['h'+k.hid]??0);
    const a=full(values),b=partial(values);
    if(!count)start=a;
    let visible=false;
    for(let i=0;i<a.length;i++){
      if(a[i]!==b[i])throw new Error(style+' partial mismatch frame '+count+' byte '+i);
      if(a[i]!==start[i])visible=true;
    }
    if(release&&visible)throw new Error(style+' release left a changed pixel');
    if(!release&&values.some(v=>v>500)&&!visible)throw new Error(style+' no pressed pixels');
    count++;
  }
  step();
  step({h26:35,2:15});
  step({h26:813,2:344,10:920,h40:820});
  step({h44:1000,7:1000});
  step({h26:231,h7:753,h225:554,h44:765,1:872});
  step({h26:2,h7:1000,h225:58,h44:623,1:431,4:220});
  step(Object.fromEntries(Array.from({length:25},(_,i)=>[i*2,(i*151)%1000])));
  step({},true);
  return count;
}

async function verify(port,host,software){
  const args=software?['--disable-gpu','--disable-accelerated-2d-canvas']:[];
  const browser=await chromium.launch({executablePath,headless:true,args});
  try{
    const viewport={width:1600,height:800};
    const page=await browser.newPage({viewport});
    const errors=[],streams=[],reports=[];
    const report=r=>r.url().includes('/client_perf?')&&
      Number(new URL(r.url()).searchParams.get('delta_packets'))>0;
    page.on('response',r=>{if(report(r))reports.push(r);});
    page.on('pageerror',err=>errors.push(err.message));
    page.on('request',req=>{
      if(req.url().includes('/stream?'))streams.push(req.url().endsWith('&delta=1'));
    });
    await page.exposeFunction('simulateSpace',down=>{host.stdin.write(down?'1':'0');});
    const response=await page.goto('http://127.0.0.1:'+port+'/',{waitUntil:'domcontentloaded'});
    assert((await response.text())===html,'EXE does not embed the current renderer');
    await page.waitForFunction(()=>typeof latest!=='undefined'&&latest?.keys&&perfFrames>0);
    const {events,idle,keys}=await page.evaluate(latency,software);
    // Wait for the page's actual timer so a rejected or truncated query
    // cannot pass merely because each side accepts its own test fixture.
    const receipt=reports[0]||await page.waitForResponse(report,{timeout:10000});
    assert.equal(receipt.status(),204);
    const metrics=new URL(receipt.url()).searchParams;
    assert.equal(metrics.get('stream_errors'),'0');
    assert.equal(metrics.get('stream_timeouts'),'0');
    assert(Number(metrics.get('batch_peak'))>=1);
    assert.deepEqual(errors,[]);
    assert.deepEqual(streams,[true]);
    assert.equal(idle,0,'idle page must stop requesting animation frames');
    assert.equal(events.length,64);
    assert(events.every(e=>e.arrived>=e.t&&(e.raw?e.value>0:e.value<1)));
    console.log(JSON.stringify({version:browser.version(),viewport,software,idle,keys,
      events:events.length,telemetry:receipt.status(),receiveMs:distribution(events.map(e=>e.arrived-e.t)),
      submitMs:distribution(events.map(e=>e.submitted-e.t)),
      ...(software?{readbackMs:distribution(events.map(e=>e.end-e.t))}:{})}));
    if(software||workload){
      const scene=await page.evaluate(async()=>(await fetch('/state',{cache:'no-store'})).json());
      await page.close();
      if(workload){
        for(const work of [{keys:[26]},{keys:[44]},{keys:[26,4,22,7]},{keys:[26,44,225,79,88]},{keys:[44],binary:true}]){
          const test=await browser.newPage({viewport,deviceScaleFactor:1,offline:true});
          const times=await test.evaluate(exercise,{source:script,scene,work});
          await test.close();
          assert.equal(times.length,80);
          console.log(JSON.stringify({software,work,frames:times.length,rasterMs:distribution(times)}));
        }
      }
      if(!software)return;
      let count=0;
      for(const [width,height,deviceScaleFactor] of [[1120,550,1],[888,510,1.25],[960,540,2]]){
        for(const style of ['default','iso','bare','custom']){
          const test=await browser.newPage({viewport:{width,height},deviceScaleFactor,offline:true});
          count+=await test.evaluate(exercise,{source:script,scene,style});
          await test.close();
        }
      }
      console.log('OVERLAY_DAMAGE=PASS frames='+count);
    }
  }finally{await browser.close();}
}
async function main(){
  const reservation=createServer().listen(0,'127.0.0.1');
  await once(reservation,'listening');
  const port=reservation.address().port;
  await new Promise(r=>reservation.close(r));
  const host=spawn(exe,['--halljoy-test-rust-overlay-server',String(port)],
    {windowsHide:true,stdio:['pipe','ignore','inherit']});
  const exit=once(host,'exit');
  exit.catch(()=>{});
  try{
    if(!host.pid)await exit;
    await verify(port,host,true);
    await verify(port,host,false);
  }finally{
    host.stdin.end();
    const timeout=setTimeout(()=>host.kill(),6000);
    try{const [code]=await exit;assert.equal(code,0);}
    finally{clearTimeout(timeout);}
  }
  console.log('OVERLAY_RENDER=PASS');
}
main().catch(e=>{console.error(e);process.exitCode=1;});
