//! Self-contained, zero-external-dependency Bary Web HTML showcase exporter (`< 40 KB`).
//!
//! Embeds the canonical `bary.scene.v1` Scene IR JSON directly inside a single HTML5 file
//! alongside an interactive 3D orbit viewport and live Scene IR hierarchy/material inspector.

use crate::IoError;
use crate::bary_ir::export_scene_to_bary_ir;
use bary_scene::Scene;

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escape `</` inside `<script>` JSON payloads so arbitrary names cannot close the script tag.
fn escape_script_json(json: &str) -> String {
    json.replace("</", "<\\/")
}

/// Export a `Scene` into a zero-dependency, `< 40 KB` self-contained interactive HTML page
/// embedding canonical `bary.scene.v1` JSON, interactive 3D preview, and live Scene IR inspector.
pub fn export_scene_to_bary_web_html(scene: &Scene, title: &str) -> Result<String, IoError> {
    let ir = export_scene_to_bary_ir(scene);
    let compact_json = ir.to_compact_json()?;
    let safe_json = escape_script_json(&compact_json);
    let safe_title = escape_html(if title.is_empty() { &scene.name } else { title });

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>{safe_title} — Bary Web Showcase</title>
<style>
:root{{--bg:#0d1117;--panel:#161b22;--border:#2b313a;--text:#e6edf3;--muted:#8b949e;--accent:#58a6ff}}
*{{box-sizing:border-box;margin:0;padding:0}}
body{{font:13px/1.45 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;background:var(--bg);color:var(--text);height:100vh;display:flex;flex-direction:column;overflow:hidden}}
header{{display:flex;align-items:center;justify-content:space-between;padding:8px 14px;background:var(--panel);border-bottom:1px solid var(--border);gap:10px}}
header h1{{font-size:14px;font-weight:600;display:flex;align-items:center;gap:8px}}
.badge{{font:11px/1 ui-monospace,monospace;padding:3px 7px;border-radius:999px;background:#1f2d3d;color:var(--accent);border:1px solid #2b4566}}
.ctrls{{display:flex;gap:6px;flex-wrap:wrap}}
button{{background:#21262d;color:var(--text);border:1px solid var(--border);border-radius:6px;padding:4px 10px;font-size:12px;cursor:pointer}}
button:hover,button.on{{border-color:var(--accent);color:var(--accent)}}
main{{flex:1;display:grid;grid-template-columns:1fr 320px;min-height:0}}
#vp{{position:relative;overflow:hidden;background:#0a0d12}}
canvas{{width:100%;height:100%;display:block;cursor:grab}}
canvas:active{{cursor:grabbing}}
.hud{{position:absolute;left:12px;bottom:10px;font:11px/1.4 ui-monospace,monospace;color:var(--muted);background:rgba(13,17,23,.72);padding:6px 9px;border-radius:6px;border:1px solid var(--border);pointer-events:none}}
aside{{background:var(--panel);border-left:1px solid var(--border);display:flex;flex-direction:column;min-height:0}}
.tabs{{display:flex;border-bottom:1px solid var(--border)}}
.tabs button{{flex:1;border:0;border-radius:0;background:transparent;padding:8px}}
.tabs button.on{{border-bottom:2px solid var(--accent)}}
.pane{{flex:1;overflow:auto;padding:10px}}
.stats{{display:grid;grid-template-columns:repeat(4,1fr);gap:6px;margin-bottom:10px}}
.stat{{background:var(--bg);border:1px solid var(--border);border-radius:6px;padding:6px;text-align:center}}
.stat b{{display:block;font-size:14px;color:var(--accent)}}
.stat span{{font-size:10px;color:var(--muted)}}
.node{{padding:6px 8px;border-radius:6px;border:1px solid transparent;cursor:pointer;display:flex;align-items:center;justify-content:space-between;margin-bottom:4px;background:rgba(255,255,255,.02)}}
.node:hover{{border-color:var(--border)}}
.node.sel{{border-color:var(--accent);background:rgba(88,166,255,.1)}}
.sw{{width:10px;height:10px;border-radius:3px;display:inline-block;margin-right:6px;border:1px solid rgba(255,255,255,.25)}}
.detail{{margin-top:10px;padding:8px;background:var(--bg);border:1px solid var(--border);border-radius:6px;font:11px/1.5 ui-monospace,monospace;white-space:pre-wrap;word-break:break-word}}
pre#irView{{font:11px/1.4 ui-monospace,monospace;white-space:pre-wrap;word-break:break-word;color:#c9d1d9}}
@media(max-width:780px){{main{{grid-template-columns:1fr;grid-template-rows:55% 45%}}aside{{border-left:0;border-top:1px solid var(--border)}}}}
</style>
</head>
<body>
<header>
  <h1>{safe_title} <span class="badge">bary.scene.v1</span></h1>
  <div class="ctrls">
    <button id="btnWire">Wireframe</button>
    <button id="btnGrid" class="on">Grid</button>
    <button id="btnReset">Reset View</button>
    <button id="btnDl">Download .bary.json</button>
  </div>
</header>
<main>
  <section id="vp">
    <canvas id="cv"></canvas>
    <div class="hud" id="hud">Drag: Orbit · Wheel: Zoom · Click sidebar node to inspect</div>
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
<script id="bary-scene-ir" type="application/json">{safe_json}</script>
<script>
(()=>{{
const IR=JSON.parse(document.getElementById('bary-scene-ir').textContent);
const cv=document.getElementById('cv'),ctx=cv.getContext('2d');
const matMap=Object.fromEntries(IR.materials.map(m=>[m.id,m]));
const nodeMap=Object.fromEntries(IR.nodes.map(n=>[n.id,n]));
const activeCam=IR.cameras.find(c=>c.active)||IR.cameras[0]||{{position:[6,4.5,7.5],target:[0,.8,0],fovDeg:45}};
let wire=false,showGrid=true,selId=null;
const initOff=[activeCam.position[0]-activeCam.target[0],activeCam.position[1]-activeCam.target[1],activeCam.position[2]-activeCam.target[2]];
let tgt=[...activeCam.target],dist=Math.hypot(...initOff)||8;
let yaw=Math.atan2(initOff[2],initOff[0]),pitch=Math.asin(Math.max(-.98,Math.min(.98,initOff[1]/dist)));

const vSub=(a,b)=>[a[0]-b[0],a[1]-b[1],a[2]-b[2]],vCross=(a,b)=>[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
const vDot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2],vNorm=a=>{{const l=Math.hypot(...a)||1;return[a[0]/l,a[1]/l,a[2]/l]}};

function trsMat(p,q,s){{
  const[x,y,z,w]=q,x2=x+x,y2=y+y,z2=z+z,xx=x*x2,xy=x*y2,xz=x*z2,yy=y*y2,yz=y*z2,zz=z*z2,wx=w*x2,wy=w*y2,wz=w*z2;
  return[
    (1-(yy+zz))*s[0],(xy+wz)*s[0],(xz-wy)*s[0],0,
    (xy-wz)*s[1],(1-(xx+zz))*s[1],(yz+wx)*s[1],0,
    (xz+wy)*s[2],(yz-wx)*s[2],(1-(xx+yy))*s[2],0,
    p[0],p[1],p[2],1
  ];
}}
function mulM(a,b){{
  const o=new Array(16);
  for(let c=0;c<4;c++)for(let r=0;r<4;r++)o[c*4+r]=a[r]*b[c*4]+a[4+r]*b[c*4+1]+a[8+r]*b[c*4+2]+a[12+r]*b[c*4+3];
  return o;
}}
function xfPt(m,v){{return[m[0]*v[0]+m[4]*v[1]+m[8]*v[2]+m[12],m[1]*v[0]+m[5]*v[1]+m[9]*v[2]+m[13],m[2]*v[0]+m[6]*v[1]+m[10]*v[2]+m[14]]}}
function worldMat(n){{
  const chain=[];let cur=n,seen=new Set();
  while(cur&&!seen.has(cur.id)){{seen.add(cur.id);chain.push(trsMat(cur.position,cur.rotationQuat,cur.scale));cur=cur.parentId?nodeMap[cur.parentId]:null;}}
  let m=[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1];
  for(let i=chain.length-1;i>=0;i--)m=mulM(m,chain[i]);
  return m;
}}

function boxMesh(sx,sy,sz){{
  const x=sx/2,y=sy/2,z=sz/2,V=[[-x,-y,z],[x,-y,z],[x,y,z],[-x,y,z],[-x,-y,-z],[x,-y,-z],[x,y,-z],[-x,y,-z]];
  const F=[[0,1,2,3],[5,4,7,6],[1,5,6,2],[4,0,3,7],[3,2,6,7],[4,5,1,0]],T=[];
  for(const[a,b,c,d]of F){{T.push([V[a],V[b],V[c]],[V[a],V[c],V[d]])}}return T;
}}
function sphereMesh(r,s=14,k=9){{
  const T=[];
  for(let i=0;i<k;i++){{const p0=i*Math.PI/k,p1=(i+1)*Math.PI/k;for(let j=0;j<s;j++){{
    const t0=j*2*Math.PI/s,t1=(j+1)*2*Math.PI/s;
    const pt=(p,t)=>[r*Math.sin(p)*Math.cos(t),r*Math.cos(p),r*Math.sin(p)*Math.sin(t)];
    const a=pt(p0,t0),b=pt(p0,t1),c=pt(p1,t0),d=pt(p1,t1);
    if(i>0)T.push([a,b,c]);if(i<k-1)T.push([b,d,c]);
  }}}}return T;
}}
function cylMesh(r,h,s=16){{
  const T=[],y=h/2;
  for(let i=0;i<s;i++){{
    const a0=i*2*Math.PI/s,a1=(i+1)*2*Math.PI/s;
    const b0=[r*Math.cos(a0),-y,r*Math.sin(a0)],b1=[r*Math.cos(a1),-y,r*Math.sin(a1)];
    const t0=[b0[0],y,b0[2]],t1=[b1[0],y,b1[2]];
    T.push([b0,t0,b1],[t0,t1,b1],[[0,y,0],t1,t0],[[0,-y,0],b0,b1]);
  }}return T;
}}
function torusMesh(R,r,ms=20,ns=10){{
  const T=[];
  const pt=(u,v)=>{{const ct=Math.cos(u),st=Math.sin(u),cp=Math.cos(v),sp=Math.sin(v);return[(R+r*cp)*ct,r*sp,(R+r*cp)*st]}};
  for(let i=0;i<ms;i++){{const u0=i*2*Math.PI/ms,u1=(i+1)*2*Math.PI/ms;for(let j=0;j<ns;j++){{
    const v0=j*2*Math.PI/ns,v1=(j+1)*2*Math.PI/ns;
    const a=pt(u0,v0),b=pt(u1,v0),c=pt(u1,v1),d=pt(u0,v1);
    T.push([a,d,b],[b,d,c]);
  }}}}return T;
}}
function nodeTris(n){{
  const g=n.geometry||{{}},p=g.params||{{}},b0=g.boundsMin||[-.5,-.5,-.5],b1=g.boundsMax||[.5,.5,.5];
  const dx=Math.max(.02,b1[0]-b0[0]),dy=Math.max(.02,b1[1]-b0[1]),dz=Math.max(.02,b1[2]-b0[2]);
  if(g.kind==='sphere')return sphereMesh(p.radius||dx/2);
  if(g.kind==='cylinder')return cylMesh(p.radius||dx/2,p.height||dy);
  if(g.kind==='torus')return torusMesh(p.majorRadius||.6,p.minorRadius||.2);
  if(g.kind==='plane'){{const w=(p.width||dx)/2,d=(p.depth||dz)/2;return[[[-w,0,-d],[-w,0,d],[w,0,d]],[[-w,0,-d],[w,0,d],[w,0,-d]]]}}
  if(g.kind==='meshInline'&&p.positions&&p.indices){{
    const T=[],pos=p.positions,idx=p.indices;
    for(let i=0;i+2<idx.length;i+=3){{const g3=k=>[pos[k*3],pos[k*3+1],pos[k*3+2]];T.push([g3(idx[i]),g3(idx[i+1]),g3(idx[i+2])]);}}
    return T;
  }}
  const sz=p.size||[p.width||dx,p.height||dy,p.depth||dz];
  return boxMesh(sz[0],sz[1],sz[2]);
}}
const meshes=IR.nodes.map(n=>({{node:n,mat:worldMat(n),tris:nodeTris(n)}}));
const keyDir=vNorm((IR.lights.find(l=>l.kind==='directional')||{{direction:[-.5,-.8,-.3]}}).direction.map(v=>-v));

function draw(){{
  const dpr=window.devicePixelRatio||1,w=cv.clientWidth,h=cv.clientHeight;
  if(cv.width!==w*dpr||cv.height!==h*dpr){{cv.width=w*dpr;cv.height=h*dpr;}}
  ctx.setTransform(dpr,0,0,dpr,0,0);
  const bg=IR.environment.background||[.08,.1,.14];
  const grd=ctx.createLinearGradient(0,0,0,h);
  grd.addColorStop(0,`rgb(${{Math.round(bg[0]*95)}},${{Math.round(bg[1]*105)}},${{Math.round(bg[2]*125)}})`);
  grd.addColorStop(1,`rgb(${{Math.round(bg[0]*35)}},${{Math.round(bg[1]*40)}},${{Math.round(bg[2]*50)}})`);
  ctx.fillStyle=grd;ctx.fillRect(0,0,w,h);

  const eye=[tgt[0]+dist*Math.cos(pitch)*Math.cos(yaw),tgt[1]+dist*Math.sin(pitch),tgt[2]+dist*Math.cos(pitch)*Math.sin(yaw)];
  const fwd=vNorm(vSub(tgt,eye)),right=vNorm(vCross(fwd,[0,1,0])),up=vCross(right,fwd);
  const fl=h/(2*Math.tan((activeCam.fovDeg||45)*Math.PI/360));
  const proj=p=>{{const d=vSub(p,eye),z=vDot(d,fwd);if(z<.05)return null;return[w/2+vDot(d,right)*fl/z,h/2-vDot(d,up)*fl/z,z]}};

  if(showGrid){{
    ctx.strokeStyle='rgba(255,255,255,.08)';ctx.lineWidth=1;ctx.beginPath();
    for(let i=-8;i<=8;i++){{
      const a=proj([i,0,-8]),b=proj([i,0,8]),c=proj([-8,0,i]),d=proj([8,0,i]);
      if(a&&b){{ctx.moveTo(a[0],a[1]);ctx.lineTo(b[0],b[1]);}}
      if(c&&d){{ctx.moveTo(c[0],c[1]);ctx.lineTo(d[0],d[1]);}}
    }}ctx.stroke();
  }}

  const polys=[];
  for(const item of meshes){{
    if(!item.node.visible)continue;
    const mat=matMap[item.node.materialId]||{{baseColor:[.75,.77,.8,1],metallic:0,emissive:[0,0,0],emissiveStrength:0}};
    const isSel=item.node.id===selId;
    for(const t of item.tris){{
      const w0=xfPt(item.mat,t[0]),w1=xfPt(item.mat,t[1]),w2=xfPt(item.mat,t[2]);
      const p0=proj(w0),p1=proj(w1),p2=proj(w2);if(!p0||!p1||!p2)continue;
      const n=vNorm(vCross(vSub(w1,w0),vSub(w2,w0)));
      const nl=Math.max(0,vDot(n,keyDir))*0.78+(IR.environment.ambientIntensity||.4)*0.45;
      const bc=mat.baseColor||[.75,.75,.75,1],em=mat.emissive||[0,0,0],es=mat.emissiveStrength||0;
      const r=Math.min(255,Math.round((bc[0]*nl+em[0]*es*(isSel?1.2:1)+(isSel?.18:0))*255));
      const g=Math.min(255,Math.round((bc[1]*nl+em[1]*es+(isSel?.26:0))*255));
      const b=Math.min(255,Math.round((bc[2]*nl+em[2]*es+(isSel?.38:0))*255));
      polys.push({{z:(p0[2]+p1[2]+p2[2])/3,p0,p1,p2,fill:`rgb(${{r}},${{g}},${{b}})`,sel:isSel}});
    }}
  }}
  polys.sort((a,b)=>b.z-a.z);
  for(const f of polys){{
    ctx.beginPath();ctx.moveTo(f.p0[0],f.p0[1]);ctx.lineTo(f.p1[0],f.p1[1]);ctx.lineTo(f.p2[0],f.p2[1]);ctx.closePath();
    if(!wire){{ctx.fillStyle=f.fill;ctx.fill();}}
    ctx.strokeStyle=f.sel?'rgba(88,166,255,.85)':wire?'rgba(88,166,255,.55)':'rgba(0,0,0,.12)';
    ctx.lineWidth=f.sel?1.2:.6;ctx.stroke();
  }}
}}

let drag=false,lx=0,ly=0;
cv.onpointerdown=e=>{{drag=true;lx=e.clientX;ly=e.clientY;cv.setPointerCapture(e.pointerId)}};
cv.onpointerup=()=>drag=false;
cv.onpointermove=e=>{{if(!drag)return;yaw+=(e.clientX-lx)*.008;pitch=Math.max(-1.48,Math.min(1.48,pitch+(e.clientY-ly)*.008));lx=e.clientX;ly=e.clientY;draw()}};
cv.onwheel=e=>{{e.preventDefault();dist=Math.max(1.2,Math.min(80,dist*(e.deltaY>0?1.1:.91)));draw()}};
window.onresize=draw;

document.getElementById('btnWire').onclick=e=>{{wire=!wire;e.target.classList.toggle('on',wire);draw()}};
document.getElementById('btnGrid').onclick=e=>{{showGrid=!showGrid;e.target.classList.toggle('on',showGrid);draw()}};
document.getElementById('btnReset').onclick=()=>{{tgt=[...activeCam.target];dist=Math.hypot(...initOff)||8;yaw=Math.atan2(initOff[2],initOff[0]);pitch=Math.asin(Math.max(-.98,Math.min(.98,initOff[1]/dist)));draw()}};
document.getElementById('btnDl').onclick=()=>{{
  const blob=new Blob([JSON.stringify(IR,null,2)],{{type:'application/json'}});
  const a=document.createElement('a');a.href=URL.createObjectURL(blob);a.download=(IR.meta.name||'scene')+'.bary.json';a.click();
}};

document.getElementById('stats').innerHTML=[['Nodes',IR.nodes.length],['Materials',IR.materials.length],['Lights',IR.lights.length],['Cameras',IR.cameras.length]].map(([k,v])=>`<div class="stat"><b>${{v}}</b><span>${{k}}</span></div>`).join('');
document.getElementById('irView').textContent=JSON.stringify(IR,null,2);
const nodesEl=document.getElementById('nodes'),detEl=document.getElementById('detail');
function selectNode(id){{
  selId=id;
  for(const el of nodesEl.children)el.classList.toggle('sel',el.dataset.id===id);
  const n=nodeMap[id],m=n&&matMap[n.materialId];
  detEl.textContent=n?JSON.stringify({{id:n.id,name:n.name,parentId:n.parentId,position:n.position,scale:n.scale,grounded:n.grounded,geometry:n.geometry.kind,bounds:[n.geometry.boundsMin,n.geometry.boundsMax],material:m?{{name:m.name,metallic:m.metallic,roughness:m.roughness}}:null,tags:n.tags}},null,2):'';
  draw();
}}
IR.nodes.forEach(n=>{{
  const d=document.createElement('div');d.className='node';d.dataset.id=n.id;
  const m=matMap[n.materialId],c=m?m.baseColor:[.7,.7,.7,1];
  const rgb=`rgb(${{Math.round(c[0]*255)}},${{Math.round(c[1]*255)}},${{Math.round(c[2]*255)}})`;
  d.innerHTML=`<span><i class="sw" style="background:${{rgb}}"></i>${{n.name}}</span><span style="color:var(--muted);font-size:11px">${{n.geometry.kind}}</span>`;
  d.onclick=()=>selectNode(n.id);nodesEl.appendChild(d);
}});
document.getElementById('tTree').onclick=()=>{{document.getElementById('pTree').style.display='block';document.getElementById('pJson').style.display='none';document.getElementById('tTree').classList.add('on');document.getElementById('tJson').classList.remove('on')}};
document.getElementById('tJson').onclick=()=>{{document.getElementById('pTree').style.display='none';document.getElementById('pJson').style.display='block';document.getElementById('tJson').classList.add('on');document.getElementById('tTree').classList.remove('on')}};
draw();
}})();
</script>
</body>
</html>
"#
    );

    Ok(html)
}
