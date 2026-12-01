// SPDX-License-Identifier: GPL-3.0-only
// SPDX-FileCopyrightText: 2026 Noctyros
// Browser I/O only. ROM and save buffers never leave this origin's IndexedDB.
const actions=[];
let db,chain=Promise.resolve(),generation=0;
let finishReady;const ready=new Promise(resolve=>finishReady=resolve);
let audio,gain,cursor=0,muted=false;
const sources=new Set();
const fail=e=>actions.push(["error",String(e?.message||e)]);
export const take_action=()=>actions.shift()||[];
export const lifecycle_generation=()=>generation;
const audioMetrics={audioSamples:0,audioUnderruns:0,audioDrops:0,audioPeak:0};
export function viewport_metrics(width,height,ppp){window.RetroHatchViewport={width,height,ppp};window.RetroHatchControls={};}
export function control_rect(name,x,y,width,height){(window.RetroHatchControls ||= {})[name]={x,y,width,height};}
export function diagnostics(ticks,instructions,segments,pc,keys){window.RetroHatchMetrics={ticks,instructions,segments,pc,keys,...audioMetrics};}
function request(r){return new Promise((yes,no)=>{r.onsuccess=()=>yes(r.result);r.onerror=()=>no(r.error);});}
function completed(tx){return new Promise((yes,no)=>{tx.oncomplete=yes;tx.onabort=tx.onerror=()=>no(tx.error||Error("Storage transaction failed"));});}
export function persist(rom,state,profile,identity){
    const record={rom:rom.slice(),state:state.slice(),profile,identity};
    chain=chain.catch(()=>{}).then(async()=>{
        if(!db)throw Error("Local storage is unavailable. Export your save instead.");
        const tx=db.transaction(["devices","settings"],"readwrite"),done=completed(tx);
        tx.objectStore("devices").put(record,identity);
        tx.objectStore("settings").put(identity,"active");
        await done;actions.push(["ok","Progress saved in this browser"]);
    }).catch(fail);
}
function picker(accept,callback,limit){
    const input=document.createElement("input");input.type="file";input.accept=accept;
    input.onchange=async()=>{try{const f=input.files[0];if(!f)return;if(f.size>limit)throw Error("File is too large for this prototype");await callback(new Uint8Array(await f.arrayBuffer()));}catch(e){fail(e);}};
    input.click();
}
async function imported(bytes,profile){
    try{
        await chain;
        const hash=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes))).map(v=>v.toString(16).padStart(2,"0")).join("");
        const id=(profile==="p2"?"tamagotchi-p2":profile==="p1"?"tamagotchi-p1":profile)+"-"+hash;
        const old=db?await request(db.transaction("devices").objectStore("devices").get(id)):null;
        actions.push(["rom",bytes,old?.state||new Uint8Array(),profile]);
    }catch(e){fail(e);}
}
export function choose_rom(){picker(".bin,.rom,application/octet-stream",async bytes=>{
    await ready;
    const known=window.RetroHatchIdentify?.(bytes);
    if(known){await imported(bytes,known);return;}
    const hash=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes))).map(v=>v.toString(16).padStart(2,"0")).join("");
    const keys=db?await request(db.transaction("devices").objectStore("devices").getAllKeys()):[];
    const remembered=keys.filter(k=>k.endsWith("-"+hash));
    if(remembered.length===1){await imported(bytes,remembered[0].slice(0,-65));return;}
    const dialog=document.getElementById("model-dialog"),form=dialog.querySelector("form");dialog.showModal();
    form.onsubmit=e=>{e.preventDefault();dialog.close();if(e.submitter?.value==="import")imported(bytes,form.elements.model.value);};
},12288);}
export function choose_save(){picker(".rhstate,application/octet-stream",b=>actions.push(["save",b]),2*1024*1024+64);}
export function export_save(data,name){
    const url=URL.createObjectURL(new Blob([data.slice()],{type:"application/octet-stream"}));
    const a=document.createElement("a");a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),30000);actions.push(["ok","Save exported"]);
}
export function unlock_audio(){try{
    if(!audio){const Audio=window.AudioContext||window.webkitAudioContext;if(!Audio)return;audio=new Audio();gain=audio.createGain();gain.gain.value=muted?0:1;gain.connect(audio.destination);}
    if(audio.state==="suspended")audio.resume().catch(fail);
}catch(e){fail(e);}}
export function set_muted(v){muted=v;if(gain)gain.gain.value=v?0:1;}
export function stop_audio(){for(const s of sources){try{s.stop();}catch{}}sources.clear();cursor=0;}
export function play_samples(pcm){
    if(!pcm.length||!audio||audio.state!=="running"||document.hidden)return;
    const now=audio.currentTime;if(cursor&&cursor<now)audioMetrics.audioUnderruns++;
    if(cursor>now+0.25){audioMetrics.audioDrops+=pcm.length;return;}cursor=Math.max(cursor,now+0.025);
    const b=audio.createBuffer(1,pcm.length,44100),data=b.getChannelData(0);for(let i=0;i<pcm.length;i++){data[i]=pcm[i]/32768;audioMetrics.audioPeak=Math.max(audioMetrics.audioPeak,Math.abs(pcm[i]));}
    const s=audio.createBufferSource();s.buffer=b;s.connect(gain);s.onended=()=>sources.delete(s);sources.add(s);s.start(cursor);
    cursor+=pcm.length/44100;audioMetrics.audioSamples+=pcm.length;
}
function lifecycle(){generation++;stop_audio();actions.push(["checkpoint"]);window.RetroHatchCapture?.();}
document.addEventListener("visibilitychange",lifecycle);window.addEventListener("pagehide",lifecycle);
window.addEventListener("pageshow",lifecycle);document.addEventListener("freeze",lifecycle);
document.addEventListener("pointerdown",unlock_audio,{passive:true});document.addEventListener("keydown",unlock_audio,{passive:true});
window.RetroHatchPlatform={async boot(){try{
    if(navigator.locks){
        await new Promise((yes,no)=>navigator.locks.request("RetroHatchWeb-session",{ifAvailable:true},lock=>{
            if(!lock){no(Error("RetroHatch is already open in another tab. Close it before loading saved progress here."));return;}
            yes();return new Promise(()=>{});
        }).catch(no));
    }
    const opening=indexedDB.open("RetroHatchWeb",1);opening.onupgradeneeded=()=>{opening.result.createObjectStore("devices");opening.result.createObjectStore("settings");};
    db=await request(opening);db.onversionchange=()=>{db.close();db=null;fail("Storage changed in another tab. Reload this page.");};
    const identity=await request(db.transaction("settings").objectStore("settings").get("active"));
    if(identity){const r=await request(db.transaction("devices").objectStore("devices").get(identity));if(!r)throw Error("Saved ROM is missing. Import the original ROM again.");actions.push(["restore",r.rom,r.state,r.profile]);}
}catch(e){fail(e);}finally{finishReady();}}};
