//! Self-contained, zero-external-dependency Bary Web HTML showcase exporter (`< 40 KB`).
//!
//! Embeds the canonical `bary.scene.v1` Scene IR JSON directly inside a single HTML5 file
//! alongside a real **WebGPU Cook-Torrance GGX PBR + Blender 5.3.1 25-Stop AgX Punchy +
//! Multi-Light + Full KHR PBR** interactive 3D viewport (with automatic Canvas3D AgX fallback)
//! and a live Scene Tree / Material / BarySceneIR inspector.

use crate::IoError;
use crate::bary_ir::export_scene_to_bary_ir;
use bary_scene::Scene;

/// Standalone WebGPU Cook-Torrance GGX + Blender 5.3.1 25-Stop AgX Punchy + Multi-Light
/// + Full KHR PBR + Line-List Grid/Wireframe WGSL shader embedded into exported HTML files.
pub const BARY_WEB_PBR_WGSL: &str = r#"struct Lgt{posR:vec4f,colIn:vec4f,dirOut:vec4f};
struct U{vp:mat4x4f,eye:vec4f,ldir:vec4f,lcol:vec4f,env:vec4f,bg:vec4f,lights: array<Lgt, 8>};
@group(0) @binding(0) var<uniform> u:U;
struct VSOut{@builtin(position) pos:vec4f,@location(0) wp:vec3f,@location(1) wn:vec3f,@location(2) col:vec4f,@location(3) ems:vec4f,@location(4) mr:vec4f,@location(5) cc:vec4f,@location(6) sh:vec4f,@location(7) vol:vec4f};
@vertex fn vs(@location(0) p:vec3f,@location(1) n:vec3f,@location(2) c:vec4f,@location(3) e:vec4f,@location(4) mr:vec4f,@location(5) cc:vec4f,@location(6) sh:vec4f,@location(7) vol:vec4f)->VSOut{var o:VSOut;o.pos=u.vp*vec4f(p,1.0);o.wp=p;o.wn=n;o.col=c;o.ems=e;o.mr=mr;o.cc=cc;o.sh=sh;o.vol=vol;return o;}
struct LOut{@builtin(position) pos:vec4f,@location(0) col:vec4f};
@vertex fn vsL(@location(0) p:vec3f,@location(1) c:vec4f)->LOut{var o:LOut;o.pos=u.vp*vec4f(p,1.0);o.col=c;return o;}
@fragment fn fsL(i:LOut)->@location(0) vec4f{return i.col;}
fn agxCurve(x:f32)->f32{var t=array<f32,23>(0.0,0.00814,0.01773,0.02914,0.04354,0.0609,0.07903,0.10555,0.13984,0.18287,0.23837,0.31058,0.40412,0.51161,0.61686,0.70833,0.78577,0.84625,0.89479,0.9362,0.96856,0.9979,1.0);let s=clamp(x*32.0,0.0,22.0);let i0=min(u32(s),21u);return mix(t[i0],t[i0+1u],s-f32(i0));}
fn agxPunchy(c:vec3f)->vec3f{let mIn=mat3x3f(vec3f(0.6285,0.1105,0.0885),vec3f(0.2785,0.7785,0.1880),vec3f(0.0930,0.1110,0.7235));let mOut=mat3x3f(vec3f(1.6095,-0.1755,-0.1560),vec3f(-0.4510,1.2025,-0.2915),vec3f(-0.1585,-0.0270,1.4475));var v=max(mIn*max(c,vec3f(1e-6)),vec3f(1e-6));var x=clamp((log2(v)+12.47393)/25.0,vec3f(0.0),vec3f(1.0));let sh=clamp((vec3f(0.393)-x)/0.393,vec3f(0.0),vec3f(1.0));x=pow(clamp(x-1.7115*pow(sh,vec3f(2.195))*x,vec3f(0.0),vec3f(1.0)),vec3f(1.0937));let y=pow(vec3f(agxCurve(x.r),agxCurve(x.g),agxCurve(x.b)),vec3f(2.4));return clamp(mOut*y,vec3f(0.0),vec3f(1.0));}
fn lin2srgb(c:vec3f)->vec3f{let v=clamp(c,vec3f(0.0),vec3f(1.0));return select(1.055*pow(v,vec3f(1.0/2.4))-0.055,12.92*v,v<=vec3f(0.0031308));}
fn envDome(R:vec3f,r:f32)->vec3f{let h=clamp(R.y*0.5+0.5,0.0,1.0);let gnd=max(u.bg.rgb*0.7,vec3f(0.06,0.07,0.09));let sky=mix(vec3f(0.42,0.50,0.62),vec3f(0.75,0.86,1.0),h);let sb=pow(max(R.y,0.0),mix(14.0,1.5,r))*mix(1.15,0.25,r);return mix(gnd,sky,smoothstep(0.15,0.85,h))+vec3f(sb);}
fn evalPbr(N:vec3f,V:vec3f,L:vec3f,lc:vec3f,base:vec3f,met:f32,r:f32,F0:vec3f,F90:f32,cc:f32,ccR:f32,shC:vec3f,shR:f32,ms:vec3f)->vec3f{
let ndl=max(dot(N,L),0.0);if(ndl<=0.0){return vec3f(0.0);}
let H=normalize(V+L);let ndh=max(dot(N,H),0.0);let vdh=max(dot(V,H),0.0);let ndv=max(dot(N,V),1e-4);
let a=r*r;let a2=max(a*a,1e-5);let d=ndh*ndh*(a2-1.0)+1.0;let D=a2/(3.14159265*d*d);
let gv=ndl*sqrt(ndv*ndv*(1.0-a2)+a2);let gl=ndv*sqrt(ndl*ndl*(1.0-a2)+a2);let Vis=0.5/max(gv+gl,1e-5);
let omv=clamp(1.0-vdh,0.0,1.0);let omv5=omv*omv*omv*omv*omv;let F=F0+(vec3f(F90)-F0)*omv5;
let spec=D*Vis*F*ms;let diff=(1.0-F)*(1.0-met)*base*0.31830989;
var atten=1.0;var coat=vec3f(0.0);
if(cc>0.001){let ca=max(ccR*ccR,0.002);let ca2=ca*ca;let cd=ndh*ndh*(ca2-1.0)+1.0;let cD=ca2/(3.14159265*cd*cd);let cV=0.25/max(vdh*vdh,0.01);let cF=0.04+0.96*omv5;coat=vec3f(cc*cD*cV*cF);atten*=1.0-cc*cF;}
var sheen=vec3f(0.0);let shM=max(shC.r,max(shC.g,shC.b));
if(shM>0.001){let invR=1.0/max(shR*shR,0.04);let s2=max(1.0-ndh*ndh,1e-4);let shD=(2.0+invR)*pow(s2,invR*0.5)*0.15915494;sheen=shC*shD*(0.25/max(ndl+ndv-ndl*ndv,0.1));atten*=1.0-shM*0.15;}
return((diff+spec)*atten+coat+sheen)*lc*ndl;}
@fragment fn fs(i:VSOut,@builtin(front_facing) ff:bool)->@location(0) vec4f{
let packed=u32(i.cc.w+0.5);let flags=packed&3u;let nodeIdx=(packed>>2u)&4095u;let disp = f32(packed >> 14u) * 0.04;
if(!ff&&(flags&2u)==0u){discard;}if(i.cc.z>=0.0&&i.col.a<i.cc.z){discard;}
let N=select(-normalize(i.wn),normalize(i.wn),ff);let V=normalize(u.eye.xyz-i.wp);let ndv=max(dot(N,V),1e-4);let omn=clamp(1.0-ndv,0.0,1.0);
let selId=u32(u.bg.w+0.5);let selGlow=select(vec3f(0.0),vec3f(0.18,0.52,0.98)*(0.22+0.65*pow(omn,2.2)),selId>0u&&nodeIdx==selId);
if((flags&1u)!=0u){return vec4f(lin2srgb(agxPunchy((i.col.rgb+i.ems.xyz+selGlow)*u.env.y)),i.col.a);}
let met=clamp(i.mr.x,0.0,1.0);let r=clamp(i.mr.y,0.045,1.0);let ior=max(i.mr.z,0.0);let tr=clamp(i.mr.w,0.0,1.0);
let r0=(ior-1.0)/max(ior+1.0,1e-4);let dF0=select(0.0,r0*r0,ior>0.001)*i.ems.w;let F0=mix(vec3f(dF0),i.col.rgb,met);let F90=mix(i.ems.w,1.0,met);
let ms=vec3f(1.0)+F0*(1.0/max(1.0-r*0.45,0.4)-1.0);let base=i.col.rgb*(1.0-tr*(1.0-met));
var col=evalPbr(N,V,normalize(u.ldir.xyz),u.lcol.rgb*u.lcol.w,base,met,r,F0,F90,i.cc.x,i.cc.y,i.sh.xyz,i.sh.w,ms);
let lcCount=min(u32(u.eye.w+0.5),8u);
for(var li=0u;li<lcCount;li=li+1u){let lg=u.lights[li];let toL=lg.posR.xyz-i.wp;let dist=length(toL);let L=toL/max(dist,1e-4);let ratio=dist/max(lg.posR.w,1e-3);let r2=ratio*ratio;let w1=clamp(1.0-r2*r2,0.0,1.0);var att=(w1*w1)/(dist*dist+0.01);if(lg.colIn.w>-1.5){let cd=dot(-L,normalize(lg.dirOut.xyz));att*=smoothstep(lg.dirOut.w,max(lg.colIn.w,lg.dirOut.w+1e-4),cd);}if(att>1e-4){col+=evalPbr(N,V,L,lg.colIn.xyz*att,base,met,r,F0,F90,i.cc.x,i.cc.y,i.sh.xyz,i.sh.w,ms);}}
let R=reflect(-V,N);let omn5=omn*omn*omn*omn*omn;let Fv=F0+(max(vec3f(1.0-r),F0)-F0)*omn5;
let envS=envDome(R,r)*(0.35+u.env.x*1.45);let envD=envDome(N,0.92)*(0.25+u.env.x*1.25);
var ibl=envD*base*(1.0-Fv)*(1.0-met)+envS*Fv*ms;
if(i.cc.x>0.001){let cFv=0.04+0.96*omn5;ibl=ibl*(1.0-i.cc.x*cFv)+envDome(R,i.cc.y)*(0.35+u.env.x*1.45)*i.cc.x*cFv;}
var outA=i.col.a;
if(tr>0.01){let eta=1.0/max(ior,1.0);let refr=refract(-V,N,eta);let tDir=select(R,normalize(refr),dot(refr,refr)>1e-4);let fGl=dF0+(1.0-dF0)*omn5;var volAtt=vec3f(1.0);if(i.vol.w>1e-4){let ac=clamp(i.vol.rgb,vec3f(1e-4),vec3f(1.0));volAtt=exp(log(ac)*min(i.vol.w/max(ndv,0.35),24.0));}var envT=envDome(tDir,r*0.7);if(disp>0.001){let hs=(max(ior,1.0)-1.0)*0.025*disp;let rR=refract(-V,N,1.0/max(1.001,ior-hs));let rB=refract(-V,N,1.0/max(1.001,ior+hs));let dR=select(R,normalize(rR),dot(rR,rR)>1e-4);let dB=select(R,normalize(rB),dot(rB,rB)>1e-4);envT=vec3f(envDome(dR,r*0.7).r,envT.g,envDome(dB,r*0.7).b);}ibl+=envT*i.col.rgb*volAtt*tr*(1.0-fGl)*(0.55+u.env.x);outA=clamp(fGl+(1.0-tr)*(1.0-fGl),0.14,1.0);}
col+=ibl+i.ems.xyz+selGlow;return vec4f(lin2srgb(agxPunchy(col*u.env.y)),outA);}"#;

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Escape `<`, `>`, `&`, and JS line separators inside `<script>` JSON payloads.
fn escape_script_json(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

const HTML_HEAD_PREFIX: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>"#;

const HTML_HEAD_SUFFIX: &str = r#" — Bary Web Showcase</title>
<style>
:root{--bg:#0d1117;--panel:#161b22;--border:#2b313a;--text:#e6edf3;--muted:#8b949e;--accent:#58a6ff}
*{box-sizing:border-box;margin:0;padding:0}
body{font:13px/1.45 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;background:var(--bg);color:var(--text);height:100vh;display:flex;flex-direction:column;overflow:hidden}
header{display:flex;align-items:center;justify-content:space-between;padding:8px 14px;background:var(--panel);border-bottom:1px solid var(--border);gap:10px}
header h1{font-size:14px;font-weight:600;display:flex;align-items:center;gap:8px}
.badge{font:11px/1 ui-monospace,monospace;padding:3px 7px;border-radius:999px;background:#1f2d3d;color:var(--accent);border:1px solid #2b4566}
.ctrls{display:flex;gap:6px;flex-wrap:wrap}
button{background:#21262d;color:var(--text);border:1px solid var(--border);border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer}
button:hover,button.on{border-color:var(--accent);color:var(--accent)}
main{flex:1;display:grid;grid-template-columns:1fr 320px;min-height:0}
#vp{position:relative;overflow:hidden;background:#0a0d12}
canvas{width:100%;height:100%;display:block;cursor:grab;touch-action:none}
canvas:active{cursor:grabbing}
.hud{position:absolute;left:12px;bottom:10px;font:11px/1.4 ui-monospace,monospace;color:var(--muted);background:rgba(13,17,23,.76);padding:6px 9px;border-radius:6px;border:1px solid var(--border);pointer-events:none}
aside{background:var(--panel);border-left:1px solid var(--border);display:flex;flex-direction:column;min-height:0}
.tabs{display:flex;border-bottom:1px solid var(--border)}
.tabs button{flex:1;border:0;border-radius:0;background:transparent;padding:8px}
.tabs button.on{border-bottom:2px solid var(--accent)}
.pane{flex:1;overflow:auto;padding:10px}
.stats{display:grid;grid-template-columns:repeat(4,1fr);gap:6px;margin-bottom:10px}
.stat{background:var(--bg);border:1px solid var(--border);border-radius:6px;padding:6px;text-align:center}
.stat b{display:block;font-size:14px;color:var(--accent)}
.stat span{font-size:10px;color:var(--muted)}
.node{padding:6px 8px;border-radius:6px;border:1px solid transparent;cursor:pointer;display:flex;align-items:center;justify-content:space-between;margin-bottom:4px;background:rgba(255,255,255,.02)}
.node:hover{border-color:var(--border)}
.node.sel{border-color:var(--accent);background:rgba(88,166,255,.1)}
.sw{width:10px;height:10px;border-radius:3px;display:inline-block;margin-right:6px;border:1px solid rgba(255,255,255,.25)}
.detail{margin-top:10px;padding:8px;background:var(--bg);border:1px solid var(--border);border-radius:6px;font:11px/1.5 ui-monospace,monospace;white-space:pre-wrap;word-break:break-word}
pre#irView{font:11px/1.4 ui-monospace,monospace;white-space:pre-wrap;word-break:break-word;color:#c9d1d9}
@media(max-width:780px){main{grid-template-columns:1fr;grid-template-rows:55% 45%}aside{border-left:0;border-top:1px solid var(--border)}}
</style>
</head>
<body>
<header>
  <h1>"#;

const HTML_BODY_MID: &str = r#" <span class="badge">bary.scene.v1</span> <span class="badge" id="modeBadge">Init</span></h1>
  <div class="ctrls">
    <button id="btnAnim" class="on" style="display:none">Pause</button>
    <button id="btnOrbit">Auto-Orbit</button>
    <button id="btnWire">Wireframe</button>
    <button id="btnGrid" class="on">Grid</button>
    <button id="btnReset">Reset View</button>
    <button id="btnDl">Download .bary.json</button>
  </div>
</header>
<main>
  <section id="vp">
    <canvas id="cv"></canvas>
    <div class="hud" id="hud">Drag: Orbit · Right/Shift-Drag: Pan · Wheel: Zoom · Click sidebar node</div>
  </section>
  <aside>
    <div class="tabs">
      <button id="tTree" class="on">Scene Tree</button>
      <button id="tJson">BarySceneIR JSON</button>
    </div>
    <div class="pane" id="pTree">
      <div class="stats" id="stats"></div>
      <div id="nodes"></div>
      <div class="detail" id="detail">Select a node to inspect transform, bounds, and PBR material.</div>
    </div>
    <div class="pane" id="pJson" style="display:none"><pre id="irView"></pre></div>
  </aside>
</main>
<script id="bary-scene-ir" type="application/json">"#;

const SCRIPT_PREFIX: &str = r#"</script>
<script>
(()=>{
const IR=JSON.parse(document.getElementById('bary-scene-ir').textContent);
const cv=document.getElementById('cv'),modeBadge=document.getElementById('modeBadge');
const matMap=Object.fromEntries(IR.materials.map(m=>[m.id,m]));
const nodeMap=Object.fromEntries(IR.nodes.map(n=>[n.id,n]));
const nodeIdxMap=Object.fromEntries(IR.nodes.map((n,i)=>[n.id,i+1]));
const activeCam=IR.cameras.find(c=>c.active)||IR.cameras[0]||{position:[6,4.5,7.5],target:[0,.8,0],up:[0,1,0],fovDeg:45,near:.05,far:200};
let wire=false,showGrid=true,autoOrbit=false,selId=null;
const vSub=(a,b)=>[a[0]-b[0],a[1]-b[1],a[2]-b[2]];
const vCross=(a,b)=>[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
const vDot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
const vNorm=a=>{const l=Math.hypot(a[0],a[1],a[2])||1;return[a[0]/l,a[1]/l,a[2]/l]};
const mulM=(a,b)=>{const o=new Float32Array(16);for(let c=0;c<4;c++){const b0=b[c*4],b1=b[c*4+1],b2=b[c*4+2],b3=b[c*4+3];o[c*4]=a[0]*b0+a[4]*b1+a[8]*b2+a[12]*b3;o[c*4+1]=a[1]*b0+a[5]*b1+a[9]*b2+a[13]*b3;o[c*4+2]=a[2]*b0+a[6]*b1+a[10]*b2+a[14]*b3;o[c*4+3]=a[3]*b0+a[7]*b1+a[11]*b2+a[15]*b3;}return o;};
const trsMat=(p,q,s)=>{const ql=Math.hypot(q[0],q[1],q[2],q[3])||1,x=q[0]/ql,y=q[1]/ql,z=q[2]/ql,w=q[3]/ql,x2=x+x,y2=y+y,z2=z+z,xx=x*x2,xy=x*y2,xz=x*z2,yy=y*y2,yz=y*z2,zz=z*z2,wx=w*x2,wy=w*y2,wz=w*z2;return new Float32Array([(1-(yy+zz))*s[0],(xy+wz)*s[0],(xz-wy)*s[0],0,(xy-wz)*s[1],(1-(xx+zz))*s[1],(yz+wx)*s[1],0,(xz+wy)*s[2],(yz-wx)*s[2],(1-(xx+yy))*s[2],0,p[0],p[1],p[2],1]);};
const lookAt=(eye,t,up)=>{const f=vNorm(vSub(t,eye)),s=vNorm(vCross(f,up)),u=vCross(s,f);return new Float32Array([s[0],u[0],-f[0],0,s[1],u[1],-f[1],0,s[2],u[2],-f[2],0,-vDot(s,eye),-vDot(u,eye),vDot(f,eye),1]);};
const persp=(fov,asp,nr,fr,sx=0,sy=0)=>{const a=Math.max(asp,1e-4),f=1/Math.tan(fov*Math.PI/360),nf=1/(nr-fr),o=new Float32Array(16);o[0]=f/a;o[5]=f;o[10]=fr*nf;o[11]=-1;o[14]=fr*nr*nf;if(Math.abs(sx)>1e-6||Math.abs(sy)>1e-6){o[8]+=a>=1?2*sx:2*sx/a;o[9]+=a>=1?2*sy*a:2*sy;}return o;};
const xfPt=(m,v)=>[m[0]*v[0]+m[4]*v[1]+m[8]*v[2]+m[12],m[1]*v[0]+m[5]*v[1]+m[9]*v[2]+m[13],m[2]*v[0]+m[6]*v[1]+m[10]*v[2]+m[14]];
const xfDir=(m,v)=>vNorm([m[0]*v[0]+m[4]*v[1]+m[8]*v[2],m[1]*v[0]+m[5]*v[1]+m[9]*v[2],m[2]*v[0]+m[6]*v[1]+m[10]*v[2]]);
const wmCache=new Map();
const worldMat=(id,seen=new Set())=>{if(wmCache.has(id))return wmCache.get(id);if(seen.has(id))return new Float32Array([1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]);seen.add(id);const n=nodeMap[id],lm=trsMat(n.position,n.rotationQuat,n.scale);const wm=n.parentId&&nodeMap[n.parentId]?mulM(worldMat(n.parentId,seen),lm):lm;wmCache.set(id,wm);return wm;};
function buildMesh(n){
  const g=n.geometry||{},p=g.params||{},b0=g.boundsMin||[-.5,-.5,-.5],b1=g.boundsMax||[.5,.5,.5];
  const dx=Math.max(.02,b1[0]-b0[0]),dy=Math.max(.02,b1[1]-b0[1]),dz=Math.max(.02,b1[2]-b0[2]);
  const pos=[],norm=[],idx=[];
  const quad=(c,nr)=>{const b=pos.length;for(const v of c){pos.push(v);norm.push(nr);}idx.push(b,b+1,b+2,b,b+2,b+3);};
  if(g.kind==='meshInline'&&Array.isArray(p.positions)&&p.positions.length>=9){
    const vc=Math.floor(p.positions.length/3),hasN=Array.isArray(p.normals)&&p.normals.length>=vc*3;
    const rawI=Array.isArray(p.indices)&&p.indices.length>=3?p.indices:Array.from({length:vc},(_,i)=>i);
    if(hasN){for(let i=0;i<vc;i++){pos.push([p.positions[i*3],p.positions[i*3+1],p.positions[i*3+2]]);norm.push([p.normals[i*3],p.normals[i*3+1],p.normals[i*3+2]]);}for(const k of rawI)idx.push(k);}
    else{for(let i=0;i+2<rawI.length;i+=3){const g3=k=>[p.positions[k*3],p.positions[k*3+1],p.positions[k*3+2]];const a=g3(rawI[i]),b=g3(rawI[i+1]),c=g3(rawI[i+2]),fn=vNorm(vCross(vSub(b,a),vSub(c,a))),base=pos.length;pos.push(a,b,c);norm.push(fn,fn,fn);idx.push(base,base+1,base+2);}}
  }else if(g.kind==='sphere'){
    const r=p.radius??dx/2,ws=18,hs=12;
    for(let y=0;y<=hs;y++){const th=y*Math.PI/hs,st=Math.sin(th),ct=Math.cos(th);for(let x=0;x<=ws;x++){const ph=x*2*Math.PI/ws,nx=-Math.cos(ph)*st,ny=ct,nz=Math.sin(ph)*st;pos.push([nx*r,ny*r,nz*r]);norm.push([nx,ny,nz]);}}
    const row=ws+1;for(let y=0;y<hs;y++)for(let x=0;x<ws;x++){const a=y*row+x,b=a+1,c=a+row,d=c+1;if(y)idx.push(a,c,b);if(y<hs-1)idx.push(b,c,d);}
  }else if(g.kind==='cylinder'){
    const rt=p.radiusTop??p.radius??dx/2,rb=p.radiusBottom??p.radius??dx/2,hh=(p.height??dy)/2,seg=20,sl=(rb-rt)/Math.max(hh*2,1e-4);
    for(let y=0;y<=1;y++){const r=y?rb:rt,py=y?-hh:hh;for(let i=0;i<=seg;i++){const a=i*2*Math.PI/seg,s=Math.sin(a),c=Math.cos(a);pos.push([r*s,py,r*c]);norm.push(vNorm([s,sl,c]));}}
    const st=seg+1;for(let i=0;i<seg;i++)idx.push(i,i+st,i+1,i+st,i+st+1,i+1);
    const cap=(top,r)=>{if(r<=1e-5)return;const ci=pos.length,py=top?hh:-hh,ny=top?1:-1;pos.push([0,py,0]);norm.push([0,ny,0]);const rs=ci+1;for(let i=0;i<=seg;i++){const a=i*2*Math.PI/seg;pos.push([r*Math.sin(a),py,r*Math.cos(a)]);norm.push([0,ny,0]);}for(let i=0;i<seg;i++)idx.push(ci,top?rs+i:rs+i+1,top?rs+i+1:rs+i);};
    cap(true,rt);cap(false,rb);
  }else if(g.kind==='torus'){
    const R=p.majorRadius??p.radius??.65,t=p.minorRadius??p.tube??.22,rs=12,ts=24;
    for(let j=0;j<=rs;j++){const v=j*2*Math.PI/rs,cv=Math.cos(v),sv=Math.sin(v);for(let i=0;i<=ts;i++){const u=i*2*Math.PI/ts,cu=Math.cos(u),su=Math.sin(u);pos.push([(R+t*cv)*cu,t*sv,(R+t*cv)*su]);norm.push([cv*cu,sv,cv*su]);}}
    const row=ts+1;for(let j=0;j<rs;j++)for(let i=0;i<ts;i++){const a=j*row+i,b=a+row,c=b+1,d=a+1;idx.push(a,b,d,b,c,d);}
  }else if(g.kind==='plane'){
    const hx=(p.width??dx)/2,hz=(p.depth??p.height??dz)/2;quad([[-hx,0,hz],[hx,0,hz],[hx,0,-hz],[-hx,0,-hz]],[0,1,0]);
  }else{
    const sz=Array.isArray(p.size)?p.size:[p.width??dx,p.height??dy,p.depth??dz],hx=sz[0]/2,hy=sz[1]/2,hz=sz[2]/2;
    quad([[-hx,-hy,hz],[hx,-hy,hz],[hx,hy,hz],[-hx,hy,hz]],[0,0,1]);quad([[hx,-hy,-hz],[-hx,-hy,-hz],[-hx,hy,-hz],[hx,hy,-hz]],[0,0,-1]);
    quad([[hx,-hy,hz],[hx,-hy,-hz],[hx,hy,-hz],[hx,hy,hz]],[1,0,0]);quad([[-hx,-hy,-hz],[-hx,-hy,hz],[-hx,hy,hz],[-hx,hy,-hz]],[-1,0,0]);
    quad([[-hx,hy,hz],[hx,hy,hz],[hx,hy,-hz],[-hx,hy,-hz]],[0,1,0]);quad([[-hx,-hy,-hz],[hx,-hy,-hz],[hx,-hy,hz],[-hx,-hy,hz]],[0,-1,0]);
  }
  return{pos,norm,idx};
}
const drawables=[];
for(const n of IR.nodes){
  if(!n.visible||!n.geometry)continue;
  const wm=worldMat(n.id),mesh=buildMesh(n),mat=matMap[n.materialId]||{baseColor:[.75,.77,.8,1],metallic:.15,roughness:.5,emissive:[0,0,0],emissiveStrength:1};
  drawables.push({node:n,nodeIdx:nodeIdxMap[n.id],mat,lp:mesh.pos,ln:mesh.norm,wp:mesh.pos.map(v=>xfPt(wm,v)),wn:mesh.norm.map(v=>xfDir(wm,v)),idx:mesh.idx});
}
const animClip=Array.isArray(IR.animations)&&IR.animations.length>0?IR.animations[0]:null,animSt={play:!!animClip,t:0};
const btnAnim=document.getElementById('btnAnim');
if(animClip&&btnAnim){btnAnim.style.display='';btnAnim.onclick=()=>{animSt.play=!animSt.play;btnAnim.textContent=animSt.play?'Pause':'Play';btnAnim.classList.toggle('on',animSt.play);};}
const evalChan=(ch,t)=>{
  const ts=ch.times,vs=ch.values,st=ch.path==='rotation'?4:3,n=ts.length;
  if(!n)return null;if(n===1||t<=ts[0])return vs.slice(0,st);if(t>=ts[n-1])return vs.slice((n-1)*st,n*st);
  let lo=0,hi=n-1;while(lo+1<hi){const m=(lo+hi)>>1;if(ts[m]<=t)lo=m;else hi=m;}
  if(ch.interpolation==='step')return vs.slice(lo*st,(lo+1)*st);
  let u=Math.max(0,Math.min(1,(t-ts[lo])/Math.max(ts[hi]-ts[lo],1e-6)));
  if(ch.interpolation==='cubic')u=u*u*(3-2*u);
  const a=lo*st,b=hi*st;
  if(st===4){
    let ax=vs[a],ay=vs[a+1],az=vs[a+2],aw=vs[a+3],bx=vs[b],by=vs[b+1],bz=vs[b+2],bw=vs[b+3],d=ax*bx+ay*by+az*bz+aw*bw;
    if(d<0){d=-d;bx=-bx;by=-by;bz=-bz;bw=-bw;}
    let s0=1-u,s1=u;if(d<.9995){const th=Math.acos(Math.min(1,d)),sn=Math.sin(th);s0=Math.sin((1-u)*th)/sn;s1=Math.sin(u*th)/sn;}
    const rx=ax*s0+bx*s1,ry=ay*s0+by*s1,rz=az*s0+bz*s1,rw=aw*s0+bw*s1,rl=Math.hypot(rx,ry,rz,rw)||1;return[rx/rl,ry/rl,rz/rl,rw/rl];
  }
  return[vs[a]+(vs[b]-vs[a])*u,vs[a+1]+(vs[b+1]-vs[a+1])*u,vs[a+2]+(vs[b+2]-vs[a+2])*u];
};
const stepAnim=dt=>{
  if(!animClip||!animSt.play)return false;
  const dur=Math.max(animClip.duration||0,1e-4);animSt.t+=dt;
  const st=animClip.loop===false?Math.min(animSt.t,dur):(animSt.t%dur);
  for(const ch of animClip.channels){const n=nodeMap[ch.nodeId];if(!n)continue;const v=evalChan(ch,st);if(!v)continue;if(ch.path==='translation')n.position=v;else if(ch.path==='rotation')n.rotationQuat=v;else if(ch.path==='scale')n.scale=v;}
  wmCache.clear();
  for(const d of drawables){const wm=worldMat(d.node.id);for(let i=0;i<d.lp.length;i++){d.wp[i]=xfPt(wm,d.lp[i]);d.wn[i]=xfDir(wm,d.ln[i]);}}
  return true;
};
const cam={tgt:[...activeCam.target],yaw:0,pitch:.35,dist:8};
const resetCam=()=>{cam.tgt=[...activeCam.target];const d=vSub(activeCam.position,activeCam.target);cam.dist=Math.max(.5,Math.hypot(d[0],d[1],d[2])||8);cam.yaw=Math.atan2(d[0],d[2]);cam.pitch=Math.asin(Math.max(-.98,Math.min(.98,d[1]/cam.dist)));};
resetCam();
const getEye=()=>{const cp=Math.cos(cam.pitch);return[cam.tgt[0]+cam.dist*cp*Math.sin(cam.yaw),cam.tgt[1]+cam.dist*Math.sin(cam.pitch),cam.tgt[2]+cam.dist*cp*Math.cos(cam.yaw)];};
const dirL=IR.lights.find(l=>l.kind==='directional')||{direction:[-.45,-.8,-.4],color:[1,.98,.95],intensity:2.6};
const keyDir=vNorm([-(dirL.direction||[-.4,-.8,-.4])[0],-(dirL.direction||[-.4,-.8,-.4])[1],-(dirL.direction||[-.4,-.8,-.4])[2]]);
const localLights=IR.lights.filter(l=>l.kind==='point'||l.kind==='spot').slice(0,8).map(l=>{
  const c=l.color||[1,1,1],it=l.intensity??1,sp=l.kind==='spot',inD=l.innerConeDeg??22,outD=Math.max(inD+.5,l.outerConeDeg??38);
  return{pos:l.position||[0,3,0],range:l.range>0?l.range:25,ci:[c[0]*it,c[1]*it,c[2]*it],dir:vNorm(l.direction||[0,-1,0]),inCos:sp?Math.cos(inD*Math.PI/180):-2,outCos:sp?Math.cos(outD*Math.PI/180):-2};
});
const bg=IR.environment.background||[.06,.08,.11],amb=IR.environment.ambientIntensity??.35,exp=IR.environment.exposure??1;
const resize=()=>{const dpr=Math.min(window.devicePixelRatio||1,2),w=Math.max(1,Math.floor(cv.clientWidth*dpr)),h=Math.max(1,Math.floor(cv.clientHeight*dpr));if(cv.width!==w||cv.height!==h){cv.width=w;cv.height=h;}};
let drag=null;
cv.onpointerdown=e=>{cv.setPointerCapture(e.pointerId);drag={x:e.clientX,y:e.clientY,pan:e.button===2||e.shiftKey};};
cv.onpointermove=e=>{if(!drag)return;const dx=e.clientX-drag.x,dy=e.clientY-drag.y;drag.x=e.clientX;drag.y=e.clientY;if(drag.pan){const sc=cam.dist*.002,rx=Math.cos(cam.yaw),rz=-Math.sin(cam.yaw);cam.tgt[0]-=dx*rx*sc;cam.tgt[2]-=dx*rz*sc;cam.tgt[1]+=dy*sc;}else{cam.yaw-=dx*.007;cam.pitch=Math.max(-1.48,Math.min(1.48,cam.pitch+dy*.007));}};
cv.onpointerup=()=>{drag=null;};
cv.oncontextmenu=e=>e.preventDefault();
cv.onwheel=e=>{e.preventDefault();cam.dist=Math.max(.8,Math.min(120,cam.dist*(1+e.deltaY*.001)));};
cv.ondblclick=resetCam;
const WGSL=`"#;

const SCRIPT_SUFFIX: &str = r#"`;
async function tryWebGPU(){
  if(!navigator.gpu)return false;
  const ad=await navigator.gpu.requestAdapter();if(!ad)return false;
  const dev=await ad.requestDevice(),ctx=cv.getContext('webgpu');if(!ctx)return false;
  const fmt=navigator.gpu.getPreferredCanvasFormat();ctx.configure({device:dev,format:fmt,alphaMode:'opaque'});
  const gV=[];
  for(let i=-8;i<=8;i++){const c=i===0?.24:.1;gV.push(i,0,-8,.6,.75,.95,c,i,0,8,.6,.75,.95,c,-8,0,i,.6,.75,.95,c,8,0,i,.6,.75,.95,c);}
  const buildV=()=>{
    const opV=[],trV=[],wV=[];
    for(const d of drawables){
      const m=d.mat,bc=m.baseColor||[.8,.8,.8,1],em=m.emissive||[0,0,0],es=m.emissiveStrength??1;
      const shAmt=m.sheen??0,shC=m.sheenColor||(shAmt>0?[shAmt,shAmt,shAmt]:[0,0,0]);
      const ac=m.attenuationColor||[1,1,1],th=m.thicknessFactor??0,ad=m.attenuationDistance??0,optD=th>0&&ad>0?th/ad:0;
      const dispQ=Math.min(511,Math.round(Math.max(0,m.dispersion??0)*25));
      const pk=(dispQ<<14)|((d.nodeIdx&4095)<<2)|(m.unlit?1:0)|(m.doubleSided?2:0);
      const dst=(m.alphaMode==='blend'||(m.transmission??0)>.01||bc[3]<.999)?trV:opV;
      const cut=m.alphaMode==='mask'?(m.alphaCutoff??.5):-1;
      for(let i=0;i+2<d.idx.length;i+=3){
        const ids=[d.idx[i],d.idx[i+1],d.idx[i+2]];
        for(const vi of ids){
          const p=d.wp[vi],nr=d.wn[vi];
          dst.push(p[0],p[1],p[2],nr[0],nr[1],nr[2],bc[0],bc[1],bc[2],bc[3],em[0]*es,em[1]*es,em[2]*es,m.specularFactor??1,m.metallic??.15,Math.max(.045,m.roughness??.5),m.ior??1.5,m.transmission??0,m.clearcoat??0,Math.max(.04,m.clearcoatRoughness??.08),cut,pk,shC[0],shC[1],shC[2],Math.max(.08,m.sheenRoughness??.5),ac[0],ac[1],ac[2],optD);
        }
        const p0=d.wp[ids[0]],p1=d.wp[ids[1]],p2=d.wp[ids[2]];
        wV.push(p0[0],p0[1],p0[2],.35,.65,1,.65,p1[0],p1[1],p1[2],.35,.65,1,.65,p1[0],p1[1],p1[2],.35,.65,1,.65,p2[0],p2[1],p2[2],.35,.65,1,.65,p2[0],p2[1],p2[2],.35,.65,1,.65,p0[0],p0[1],p0[2],.35,.65,1,.65);
      }
    }
    return{opV,trV,wV};
  };
  const v0=buildV();
  const mk=(a,st)=>{const f=new Float32Array(a),b=dev.createBuffer({size:Math.max(st*4,f.byteLength),usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST});if(f.byteLength)dev.queue.writeBuffer(b,0,f);return{b,n:a.length/st};};
  const opM=mk(v0.opV,30),trM=mk(v0.trV,30),wM=mk(v0.wV,7),gM=mk(gV,7);
  const uB=dev.createBuffer({size:528,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST});
  const mod=dev.createShaderModule({code:WGSL});
  const vL=[{arrayStride:120,attributes:[{shaderLocation:0,offset:0,format:'float32x3'},{shaderLocation:1,offset:12,format:'float32x3'},{shaderLocation:2,offset:24,format:'float32x4'},{shaderLocation:3,offset:40,format:'float32x4'},{shaderLocation:4,offset:56,format:'float32x4'},{shaderLocation:5,offset:72,format:'float32x4'},{shaderLocation:6,offset:88,format:'float32x4'},{shaderLocation:7,offset:104,format:'float32x4'}]}];
  const lL=[{arrayStride:28,attributes:[{shaderLocation:0,offset:0,format:'float32x3'},{shaderLocation:1,offset:12,format:'float32x4'}]}];
  const blend={color:{srcFactor:'src-alpha',dstFactor:'one-minus-src-alpha',operation:'add'},alpha:{srcFactor:'one',dstFactor:'one-minus-src-alpha',operation:'add'}};
  const opP=dev.createRenderPipeline({layout:'auto',vertex:{module:mod,entryPoint:'vs',buffers:vL},fragment:{module:mod,entryPoint:'fs',targets:[{format:fmt}]},primitive:{topology:'triangle-list',cullMode:'none'},depthStencil:{format:'depth24plus',depthWriteEnabled:true,depthCompare:'less'}});
  const trP=dev.createRenderPipeline({layout:'auto',vertex:{module:mod,entryPoint:'vs',buffers:vL},fragment:{module:mod,entryPoint:'fs',targets:[{format:fmt,blend}]},primitive:{topology:'triangle-list',cullMode:'none'},depthStencil:{format:'depth24plus',depthWriteEnabled:false,depthCompare:'less'}});
  const lnP=dev.createRenderPipeline({layout:'auto',vertex:{module:mod,entryPoint:'vsL',buffers:lL},fragment:{module:mod,entryPoint:'fsL',targets:[{format:fmt,blend}]},primitive:{topology:'line-list'},depthStencil:{format:'depth24plus',depthWriteEnabled:false,depthCompare:'less-equal'}});
  const mkBG=p=>dev.createBindGroup({layout:p.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:uB}}]});
  const opBG=mkBG(opP),trBG=mkBG(trP),lnBG=mkBG(lnP);
  let dT=null,lastTs=performance.now();
  modeBadge.textContent='WebGPU GGX·AgX';
  function frame(now){
    const dt=Math.min(.05,(now-lastTs)/1000);lastTs=now;
    if(autoOrbit)cam.yaw+=dt*.45;
    if(stepAnim(dt)){const nv=buildV();if(nv.opV.length)dev.queue.writeBuffer(opM.b,0,new Float32Array(nv.opV));if(nv.trV.length)dev.queue.writeBuffer(trM.b,0,new Float32Array(nv.trV));if(nv.wV.length)dev.queue.writeBuffer(wM.b,0,new Float32Array(nv.wV));}
    resize();
    if(!dT||dT.width!==cv.width||dT.height!==cv.height){dT?.destroy();dT=dev.createTexture({size:[cv.width,cv.height],format:'depth24plus',usage:GPUTextureUsage.RENDER_ATTACHMENT});}
    const eye=getEye(),vp=mulM(persp(activeCam.fovDeg||45,cv.width/cv.height,activeCam.near||.05,activeCam.far||200,activeCam.shiftX||0,activeCam.shiftY||0),lookAt(eye,cam.tgt,activeCam.up||[0,1,0]));
    const u=new Float32Array(132);u.set(vp,0);u.set([eye[0],eye[1],eye[2],localLights.length],16);u.set([keyDir[0],keyDir[1],keyDir[2],0],20);u.set([dirL.color[0],dirL.color[1],dirL.color[2],dirL.intensity],24);u.set([amb,exp,0,0],28);u.set([bg[0],bg[1],bg[2],selId?nodeIdxMap[selId]:0],32);
    for(let li=0;li<localLights.length;li++){const lg=localLights[li],o=36+li*12;u.set([lg.pos[0],lg.pos[1],lg.pos[2],lg.range],o);u.set([lg.ci[0],lg.ci[1],lg.ci[2],lg.inCos],o+4);u.set([lg.dir[0],lg.dir[1],lg.dir[2],lg.outCos],o+8);}
    dev.queue.writeBuffer(uB,0,u);
    const enc=dev.createCommandEncoder(),pass=enc.beginRenderPass({colorAttachments:[{view:ctx.getCurrentTexture().createView(),clearValue:{r:bg[0],g:bg[1],b:bg[2],a:1},loadOp:'clear',storeOp:'store'}],depthStencilAttachment:{view:dT.createView(),depthClearValue:1,depthLoadOp:'clear',depthStoreOp:'store'}});
    if(showGrid&&gM.n){pass.setPipeline(lnP);pass.setBindGroup(0,lnBG);pass.setVertexBuffer(0,gM.b);pass.draw(gM.n);}
    if(!wire){
      if(opM.n){pass.setPipeline(opP);pass.setBindGroup(0,opBG);pass.setVertexBuffer(0,opM.b);pass.draw(opM.n);}
      if(trM.n){pass.setPipeline(trP);pass.setBindGroup(0,trBG);pass.setVertexBuffer(0,trM.b);pass.draw(trM.n);}
    }else if(wM.n){pass.setPipeline(lnP);pass.setBindGroup(0,lnBG);pass.setVertexBuffer(0,wM.b);pass.draw(wM.n);}
    pass.end();dev.queue.submit([enc.finish()]);
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);return true;
}
function startCanvas2D(){
  modeBadge.textContent='Canvas3D Fallback';
  const ctx=cv.getContext('2d');
  const srgb=v=>{const c=Math.min(1,Math.max(0,v));return Math.round(Math.min(1,Math.max(0,c<=.0031308?12.92*c:1.055*Math.pow(c,1/2.4)-.055))*255);};
  const tone=v=>{const x=Math.max(0,v*exp),l=Math.min(1,Math.max(0,(Math.log2(Math.max(x,1e-6))+12.47393)/25)),m=Math.pow(l,1.0937);return srgb(m*m*(3-2*m));};
  const bgHex=`rgb(${srgb(bg[0])},${srgb(bg[1])},${srgb(bg[2])})`;
  let lastTs=performance.now();
  function frame(now){
    const dt=Math.min(.05,(now-lastTs)/1000);lastTs=now;if(autoOrbit)cam.yaw+=dt*.45;stepAnim(dt);
    resize();const W=cv.width,H=cv.height;ctx.fillStyle=bgHex;ctx.fillRect(0,0,W,H);
    const eye=getEye(),vp=mulM(persp(activeCam.fovDeg||45,W/H,activeCam.near||.05,activeCam.far||200,activeCam.shiftX||0,activeCam.shiftY||0),lookAt(eye,cam.tgt,activeCam.up||[0,1,0]));
    const proj=p=>{const w=vp[3]*p[0]+vp[7]*p[1]+vp[11]*p[2]+vp[15];if(w<=.05)return null;return[((vp[0]*p[0]+vp[4]*p[1]+vp[8]*p[2]+vp[12])/w*.5+.5)*W,(.5-(vp[1]*p[0]+vp[5]*p[1]+vp[9]*p[2]+vp[13])/w*.5)*H,(vp[2]*p[0]+vp[6]*p[1]+vp[10]*p[2]+vp[14])/w];};
    if(showGrid){ctx.strokeStyle='rgba(255,255,255,.1)';ctx.lineWidth=1;ctx.beginPath();for(let i=-8;i<=8;i++){const a=proj([i,0,-8]),b=proj([i,0,8]),c=proj([-8,0,i]),d=proj([8,0,i]);if(a&&b){ctx.moveTo(a[0],a[1]);ctx.lineTo(b[0],b[1]);}if(c&&d){ctx.moveTo(c[0],c[1]);ctx.lineTo(d[0],d[1]);}}ctx.stroke();}
    const tris=[];
    for(const d of drawables){
      const m=d.mat,bc=m.baseColor||[.8,.8,.8,1];if(m.alphaMode==='mask'&&bc[3]<(m.alphaCutoff??.5))continue;
      const em=m.emissive||[0,0,0],es=m.emissiveStrength??1,isSel=d.node.id===selId;
      for(let i=0;i+2<d.idx.length;i+=3){
        const p0=d.wp[d.idx[i]],p1=d.wp[d.idx[i+1]],p2=d.wp[d.idx[i+2]],s0=proj(p0),s1=proj(p1),s2=proj(p2);if(!s0||!s1||!s2)continue;
        const area=(s1[0]-s0[0])*(s2[1]-s0[1])-(s1[1]-s0[1])*(s2[0]-s0[0]);if(area>=0&&!m.doubleSided)continue;
        let r=bc[0]+em[0]*es,g=bc[1]+em[1]*es,b=bc[2]+em[2]*es;
        if(!m.unlit){
          let fn=vNorm(vCross(vSub(p1,p0),vSub(p2,p0)));if(area>=0)fn=[-fn[0],-fn[1],-fn[2]];
          const ndl=Math.max(0,vDot(fn,keyDir));let lr=amb+ndl*dirL.color[0]*dirL.intensity*.45,lg=amb+ndl*dirL.color[1]*dirL.intensity*.45,lb=amb+ndl*dirL.color[2]*dirL.intensity*.45;
          const cx=(p0[0]+p1[0]+p2[0])/3,cy=(p0[1]+p1[1]+p2[1])/3,cz=(p0[2]+p1[2]+p2[2])/3;
          for(const lt of localLights){const dx=lt.pos[0]-cx,dy=lt.pos[1]-cy,dz=lt.pos[2]-cz,dist=Math.hypot(dx,dy,dz)||1e-4;if(lt.inCos>-1.5&&-(dx*lt.dir[0]+dy*lt.dir[1]+dz*lt.dir[2])/dist<lt.outCos)continue;const lnd=Math.max(0,(fn[0]*dx+fn[1]*dy+fn[2]*dz)/dist),att=Math.pow(Math.max(0,1-Math.pow(dist/lt.range,4)),2)/(dist*dist+.01);lr+=lnd*lt.ci[0]*att*.45;lg+=lnd*lt.ci[1]*att*.45;lb+=lnd*lt.ci[2]*att*.45;}
          r=bc[0]*lr+em[0]*es;g=bc[1]*lg+em[1]*es;b=bc[2]*lb+em[2]*es;
        }
        if(isSel){r+=.18;g+=.35;b+=.65;}
        const alpha=(m.transmission??0)>.01?Math.max(.22,1-m.transmission*.72):bc[3];
        if((m.transmission??0)>.01&&m.thicknessFactor>0&&m.attenuationDistance>0&&m.attenuationColor){const od=Math.min(m.thicknessFactor/m.attenuationDistance,24);r*=Math.exp(Math.log(Math.max(1e-4,m.attenuationColor[0]))*od);g*=Math.exp(Math.log(Math.max(1e-4,m.attenuationColor[1]))*od);b*=Math.exp(Math.log(Math.max(1e-4,m.attenuationColor[2]))*od);}
        const col=alpha<.99?`rgba(${tone(r)},${tone(g)},${tone(b)},${alpha.toFixed(2)})`:`rgb(${tone(r)},${tone(g)},${tone(b)})`;
        tris.push({z:(s0[2]+s1[2]+s2[2])/3,s0,s1,s2,col,sel:isSel});
      }
    }
    tris.sort((a,b)=>b.z-a.z);
    for(const t of tris){ctx.beginPath();ctx.moveTo(t.s0[0],t.s0[1]);ctx.lineTo(t.s1[0],t.s1[1]);ctx.lineTo(t.s2[0],t.s2[1]);ctx.closePath();if(!wire){ctx.fillStyle=t.col;ctx.fill();}ctx.strokeStyle=t.sel?'rgba(88,166,255,.85)':wire?'rgba(88,166,255,.55)':'rgba(0,0,0,.1)';ctx.lineWidth=t.sel?1.2:.5;ctx.stroke();}
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}
document.getElementById('btnOrbit').onclick=e=>{autoOrbit=!autoOrbit;e.target.classList.toggle('on',autoOrbit);};
document.getElementById('btnWire').onclick=e=>{wire=!wire;e.target.classList.toggle('on',wire);};
document.getElementById('btnGrid').onclick=e=>{showGrid=!showGrid;e.target.classList.toggle('on',showGrid);};
document.getElementById('btnReset').onclick=resetCam;
document.getElementById('btnDl').onclick=()=>{const a=document.createElement('a');a.href=URL.createObjectURL(new Blob([JSON.stringify(IR,null,2)],{type:'application/json'}));a.download=(IR.meta.name||'scene')+'.bary.json';a.click();};
document.getElementById('stats').innerHTML=[['Nodes',IR.nodes.length],['Materials',IR.materials.length],['Lights',IR.lights.length],['Cameras',IR.cameras.length]].map(([k,v])=>`<div class="stat"><b>${v}</b><span>${k}</span></div>`).join('');
document.getElementById('irView').textContent=JSON.stringify(IR,null,2);
const nodesEl=document.getElementById('nodes'),detEl=document.getElementById('detail');
function selectNode(id){
  selId=selId===id?null:id;
  for(const el of nodesEl.children)el.classList.toggle('sel',el.dataset.id===selId);
  const n=selId?nodeMap[selId]:null,m=n&&matMap[n.materialId];
  detEl.textContent=n?JSON.stringify({id:n.id,name:n.name,parentId:n.parentId,position:n.position,scale:n.scale,grounded:n.grounded,geometry:n.geometry?.kind,bounds:[n.geometry?.boundsMin,n.geometry?.boundsMax],material:m?{name:m.name,metallic:m.metallic,roughness:m.roughness,clearcoat:m.clearcoat,transmission:m.transmission,dispersion:m.dispersion,attenuationColor:m.attenuationColor,attenuationDistance:m.attenuationDistance,unlit:m.unlit}:null,tags:n.tags},null,2):'Select a node to inspect transform, bounds, and PBR material.';
}
IR.nodes.forEach(n=>{
  const d=document.createElement('div');d.className='node';d.dataset.id=n.id;
  const m=matMap[n.materialId],c=m?m.baseColor:[.7,.7,.7,1];
  const left=document.createElement('span'),sw=document.createElement('i'),kind=document.createElement('span');
  sw.className='sw';sw.style.background=`rgb(${Math.round(c[0]*255)},${Math.round(c[1]*255)},${Math.round(c[2]*255)})`;
  left.append(sw,document.createTextNode(n.name));
  kind.style.cssText='color:var(--muted);font-size:11px';kind.textContent=n.geometry?.kind||'group';
  d.append(left,kind);d.onclick=()=>selectNode(n.id);nodesEl.appendChild(d);
});
document.getElementById('tTree').onclick=()=>{document.getElementById('pTree').style.display='block';document.getElementById('pJson').style.display='none';document.getElementById('tTree').classList.add('on');document.getElementById('tJson').classList.remove('on');};
document.getElementById('tJson').onclick=()=>{document.getElementById('pTree').style.display='none';document.getElementById('pJson').style.display='block';document.getElementById('tJson').classList.add('on');document.getElementById('tTree').classList.remove('on');};
tryWebGPU().then(ok=>{if(!ok)startCanvas2D();}).catch(startCanvas2D);
})();
</script>
</body>
</html>
"#;

/// Export a `Scene` into a zero-dependency, `< 40 KB` self-contained interactive HTML page
/// embedding canonical `bary.scene.v1` JSON, a WebGPU Cook-Torrance GGX + Blender 5.3.1
/// AgX Punchy multi-light KHR PBR viewport (with Canvas3D fallback), and live Scene IR inspector.
pub fn export_scene_to_bary_web_html(scene: &Scene, title: &str) -> Result<String, IoError> {
    let ir = export_scene_to_bary_ir(scene);
    let compact_json = ir.to_compact_json()?;
    let safe_json = escape_script_json(&compact_json);
    let safe_title = escape_html(if title.is_empty() { &scene.name } else { title });

    let cap = HTML_HEAD_PREFIX.len()
        + safe_title.len() * 2
        + HTML_HEAD_SUFFIX.len()
        + HTML_BODY_MID.len()
        + safe_json.len()
        + SCRIPT_PREFIX.len()
        + BARY_WEB_PBR_WGSL.len()
        + SCRIPT_SUFFIX.len();
    let mut html = String::with_capacity(cap);
    html.push_str(HTML_HEAD_PREFIX);
    html.push_str(&safe_title);
    html.push_str(HTML_HEAD_SUFFIX);
    html.push_str(&safe_title);
    html.push_str(HTML_BODY_MID);
    html.push_str(&safe_json);
    html.push_str(SCRIPT_PREFIX);
    html.push_str(BARY_WEB_PBR_WGSL);
    html.push_str(SCRIPT_SUFFIX);

    Ok(html)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::Transform;
    use bary_scene::{InterpolationMode, Keyframe, MaterialId, PbrMaterial, TrackTarget};

    #[test]
    fn bary_web_html_dispersion_live_animation_and_webgpu_depth_usage() {
        let mut scene = Scene::new_empty("DispersionAnimWeb");
        let mut diamond = PbrMaterial::default_clay(MaterialId(0), "DiamondPrism");
        diamond.base_color = [0.99, 0.99, 1.0, 1.0];
        diamond.roughness = 0.04;
        diamond.ior = 2.417;
        diamond.transmission = 0.98;
        diamond.dispersion = 0.055;
        let mid = scene.add_material(diamond);
        let eid = scene.create_primitive_entity(
            "DiamondGem",
            PrimitiveSpec::IcoSphere { radius: 0.6, subdivisions: 2 },
            Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        scene.animation.duration = 3.0;
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 3.0, value: [0.0, 180.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );

        let html = export_scene_to_bary_web_html(&scene, "Dispersion Showcase").expect("export html");
        assert!(html.contains("GPUTextureUsage.RENDER_ATTACHMENT"));
        assert!(!html.contains("GPUBufferUsage.RENDER_ATTACHMENT"));
        assert!(html.contains("let disp = f32(packed >> 14u) * 0.04;"));
        assert!(html.contains("id=\"btnAnim\""));
        assert!(html.contains("stepAnim("));
        assert!(html.contains("\"dispersion\""));
        assert!(html.contains("\"animations\""));
        assert!(html.contains("activeCam.shiftX"));
        assert!(html.len() < 40_000, "standalone HTML grew past 40 KB: {} B", html.len());
    }
}
