//! The project map as one interactive HTML page (`cascade graph html`), the way Graphify ships graph.html: functions
//! and types as dots, calls as lines, groups of code that call each other in one color, a search box and a list of
//! the groups. The page is self-contained and works offline; nothing is fetched.

use crate::codegraph::{View, ViewNode};
use anyhow::Result;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Passes of the Louvain method; each pass merges groups into bigger ones and code graphs settle in a few.
const PASSES: usize = 12;

#[derive(Serialize)]
struct Group {
    id: usize,
    label: String,
    size: usize,
}

/// Groups of nodes that call each other more than they call the rest, found with the Louvain method (move each node
/// to the neighbouring group that raises modularity most, then merge groups into single nodes and repeat). Graphify
/// uses Leiden, Louvain's refinement; on call graphs of a few thousand nodes the two find the same modules.
pub fn communities(nodes: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut adjacency: Vec<HashMap<usize, f64>> = vec![HashMap::new(); nodes];
    for &(a, b) in edges {
        if a != b && a < nodes && b < nodes {
            *adjacency[a].entry(b).or_default() += 1.0;
            *adjacency[b].entry(a).or_default() += 1.0;
        }
    }
    // member[i] is the group of original node i; the working graph's nodes are the current groups.
    let mut member: Vec<usize> = (0..nodes).collect();
    for _ in 0..PASSES {
        let group = local_moves(&adjacency);
        let count = group.iter().max().map_or(0, |m| m + 1);
        if count == adjacency.len() {
            break;
        }
        for m in member.iter_mut() {
            *m = group[*m];
        }
        let mut merged: Vec<HashMap<usize, f64>> = vec![HashMap::new(); count];
        for (i, row) in adjacency.iter().enumerate() {
            for (&j, &w) in row {
                *merged[group[i]].entry(group[j]).or_default() += w;
            }
        }
        adjacency = merged;
    }
    // Renumber by size, biggest group first.
    let mut sizes: HashMap<usize, usize> = HashMap::new();
    for &l in &member {
        *sizes.entry(l).or_default() += 1;
    }
    let mut order: Vec<usize> = sizes.keys().copied().collect();
    order.sort_by_key(|l| (std::cmp::Reverse(sizes[l]), *l));
    let rank: HashMap<usize, usize> = order.iter().enumerate().map(|(i, &l)| (l, i)).collect();
    member.iter().map(|l| rank[l]).collect()
}

/// One Louvain level: returns each node's group, numbered from 0.
fn local_moves(adjacency: &[HashMap<usize, f64>]) -> Vec<usize> {
    let n = adjacency.len();
    let degree: Vec<f64> = adjacency.iter().map(|row| row.values().sum()).collect();
    let total: f64 = degree.iter().sum();
    let mut group: Vec<usize> = (0..n).collect();
    if total == 0.0 {
        return group;
    }
    let mut weight: Vec<f64> = degree.clone();
    for _ in 0..50 {
        let mut moved = false;
        for i in 0..n {
            let own = group[i];
            weight[own] -= degree[i];
            let mut links: HashMap<usize, f64> = HashMap::new();
            for (&j, &w) in &adjacency[i] {
                if j != i {
                    *links.entry(group[j]).or_default() += w;
                }
            }
            let gain = |g: usize, w: f64| w - weight[g] * degree[i] / total;
            let mut best = (own, gain(own, links.get(&own).copied().unwrap_or(0.0)));
            let mut candidates: Vec<(&usize, &f64)> = links.iter().collect();
            candidates.sort_by_key(|(g, _)| **g);
            for (&g, &w) in candidates {
                let value = gain(g, w);
                if value > best.1 + 1e-12 {
                    best = (g, value);
                }
            }
            weight[best.0] += degree[i];
            if best.0 != own {
                group[i] = best.0;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut number: HashMap<usize, usize> = HashMap::new();
    group
        .iter()
        .map(|g| {
            let next = number.len();
            *number.entry(*g).or_insert(next)
        })
        .collect()
}

/// A group is named after the folder most of its members live in, then its most called member.
fn group_labels(nodes: &[ViewNode], group: &[usize], edges: &[(usize, usize)]) -> Vec<Group> {
    let count = group.iter().max().map_or(0, |m| m + 1);
    let mut degree = vec![0usize; nodes.len()];
    for &(_, b) in edges {
        degree[b] += 1;
    }
    (0..count)
        .map(|id| {
            let members: Vec<&ViewNode> = nodes.iter().filter(|n| group[n.id] == id).collect();
            let mut folders: HashMap<&str, usize> = HashMap::new();
            for member in &members {
                let folder = member.path.rsplit_once('/').map_or("", |(f, _)| f);
                *folders.entry(folder).or_default() += 1;
            }
            let folder =
                folders.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|(f, _)| f).unwrap_or("");
            let top = members.iter().max_by_key(|m| degree[m.id]).map(|m| m.name.as_str()).unwrap_or("");
            let label = if folder.is_empty() { top.to_string() } else { format!("{folder} · {top}") };
            Group { id, label, size: members.len() }
        })
        .collect()
}

pub fn render(view: &View, title: &str) -> Result<String> {
    let group = communities(view.nodes.len(), &view.edges);
    let groups = group_labels(&view.nodes, &group, &view.edges);
    let data = serde_json::json!({ "nodes": view.nodes, "edges": view.edges, "group": group, "groups": groups, "truncated": view.truncated });
    // `</` would end the script element early if a symbol name contained it.
    let data = serde_json::to_string(&data)?.replace("</", "<\\/");
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    Ok(PAGE.replace("{{TITLE}}", &title).replace("{{DATA}}", &data))
}

/// Writes the page to `.cascade/graph/graph.html` (or `out`) and returns where it went.
pub fn write(workspace: &Path, out: Option<&Path>, limit: usize) -> Result<PathBuf> {
    let view = crate::codegraph::view(workspace, limit)?;
    let name = workspace
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "project".into());
    let page = render(&view, &name)?;
    let path =
        out.map(Path::to_path_buf).unwrap_or_else(|| workspace.join(".cascade").join("graph").join("graph.html"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, page)?;
    Ok(path)
}

const PAGE: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{{TITLE}} map</title>
<style>
:root{--bg:#fbfbfa;--panel:#fff;--ink:#1d1d1f;--muted:#6b6b70;--line:rgba(60,60,70,.16);--hi:#0a64d8}
@media (prefers-color-scheme:dark){:root{--bg:#131316;--panel:#1c1c20;--ink:#ececf0;--muted:#9a9aa3;--line:rgba(220,220,235,.14);--hi:#5aa2ff}}
*{box-sizing:border-box}html,body{margin:0;height:100%;background:var(--bg);color:var(--ink);font:13px/1.4 system-ui,sans-serif}
#side{position:fixed;top:0;left:0;bottom:0;width:280px;background:var(--panel);border-right:1px solid var(--line);display:flex;flex-direction:column}
#side h1{font-size:15px;margin:14px 14px 4px}#side p{margin:0 14px 10px;color:var(--muted)}
#q{margin:0 14px 10px;padding:7px 9px;border:1px solid var(--line);border-radius:7px;background:var(--bg);color:var(--ink)}
#groups{overflow:auto;flex:1;padding:0 8px 12px}.g{display:flex;gap:8px;align-items:center;padding:5px 6px;border-radius:6px;cursor:pointer}
.g:hover,.g.on{background:var(--line)}.dot{width:10px;height:10px;border-radius:50%;flex:none}.g span:last-child{margin-left:auto;color:var(--muted)}
canvas{position:fixed;top:0;left:280px;right:0;bottom:0;width:calc(100% - 280px);height:100%;cursor:grab}
#tip{position:fixed;pointer-events:none;background:var(--panel);border:1px solid var(--line);border-radius:7px;padding:6px 8px;display:none;max-width:420px}
#tip b{display:block}#tip small{color:var(--muted)}
@media (max-width:700px){#side{width:100%;height:40%;bottom:auto;border-right:0;border-bottom:1px solid var(--line)}canvas{left:0;top:40%;width:100%;height:60%}}
</style></head><body>
<div id="side"><h1>{{TITLE}}</h1><p id="stats"></p><input id="q" placeholder="Find a function or type"><div id="groups"></div></div>
<canvas id="c"></canvas><div id="tip"></div>
<script>
const D={{DATA}};
const N=D.nodes.length,cv=document.getElementById('c'),cx=cv.getContext('2d'),tip=document.getElementById('tip');
const color=g=>`hsl(${(g*137.5)%360} 62% ${matchMedia('(prefers-color-scheme: dark)').matches?62:46}%)`;
const nb=Array.from({length:N},()=>[]);D.edges.forEach(([a,b])=>{nb[a].push(b);nb[b].push(a)});
const P=D.nodes.map((n,i)=>{const a=D.group[i]*2.4,r=40+D.group[i]*6;return{x:Math.cos(a)*r+Math.random()*30,y:Math.sin(a)*r+Math.random()*30,vx:0,vy:0,r:2.5+Math.sqrt(nb[i].length)}});
let view={x:0,y:0,k:1},focus=null,group=null,heat=1;
document.getElementById('stats').textContent=`${N} functions and types, ${D.edges.length} calls, ${D.groups.length} groups${D.truncated?' (the most connected shown)':''}`;
const gl=document.getElementById('groups');
D.groups.slice(0,200).forEach(g=>{const e=document.createElement('div');e.className='g';e.innerHTML=`<span class="dot" style="background:${color(g.id)}"></span><span></span><span>${g.size}</span>`;e.children[1].textContent=g.label;e.onclick=()=>{group=group===g.id?null:g.id;document.querySelectorAll('.g').forEach(x=>x.classList.remove('on'));if(group!==null)e.classList.add('on');draw()};gl.appendChild(e)});
function size(){cv.width=cv.clientWidth*devicePixelRatio;cv.height=cv.clientHeight*devicePixelRatio;draw()}
function step(){const s=heat;for(let i=0;i<N;i++){const p=P[i];for(let j=i+1;j<N;j++){const q=P[j];let dx=p.x-q.x,dy=p.y-q.y,d=Math.max(dx*dx+dy*dy,4);if(d>90000)continue;const f=30/d;p.vx+=dx*f;p.vy+=dy*f;q.vx-=dx*f;q.vy-=dy*f}}
D.edges.forEach(([a,b])=>{const p=P[a],q=P[b],dx=q.x-p.x,dy=q.y-p.y,f=.02*(D.group[a]===D.group[b]?1:.3)/Math.sqrt(Math.max(nb[a].length,nb[b].length));p.vx+=dx*f;p.vy+=dy*f;q.vx-=dx*f;q.vy-=dy*f});
P.forEach(p=>{p.vx-=p.x*.002;p.vy-=p.y*.002;const v=Math.hypot(p.vx,p.vy);if(v>12){p.vx*=12/v;p.vy*=12/v}p.x+=p.vx*s;p.y+=p.vy*s;p.vx*=.55;p.vy*=.55});heat*=.985;fit()}
function fit(){let m=1;P.forEach(p=>{m=Math.max(m,Math.abs(p.x),Math.abs(p.y))});if(!view.user)view.k=Math.min(cv.clientWidth,cv.clientHeight)/(2.2*m)}
function lit(i){if(focus!==null)return i===focus||nb[focus].includes(i);if(group!==null)return D.group[i]===group;return true}
function draw(){const w=cv.width,h=cv.height,r=devicePixelRatio;cx.setTransform(1,0,0,1,0,0);cx.clearRect(0,0,w,h);cx.setTransform(view.k*r,0,0,view.k*r,w/2+view.x*r,h/2+view.y*r);
const css=getComputedStyle(document.documentElement);cx.lineWidth=.6/view.k;
D.edges.forEach(([a,b])=>{const on=lit(a)&&lit(b);cx.strokeStyle=on&&(focus!==null||group!==null)?css.getPropertyValue('--hi'):css.getPropertyValue('--line');if(!on&&(focus!==null||group!==null))return;cx.beginPath();cx.moveTo(P[a].x,P[a].y);cx.lineTo(P[b].x,P[b].y);cx.stroke()});
for(let i=0;i<N;i++){cx.globalAlpha=lit(i)?1:.12;cx.fillStyle=color(D.group[i]);cx.beginPath();cx.arc(P[i].x,P[i].y,P[i].r,0,7);cx.fill()}cx.globalAlpha=1;
if(view.k>1.6||focus!==null){cx.fillStyle=css.getPropertyValue('--ink');cx.font=`${11/view.k}px system-ui`;for(let i=0;i<N;i++)if(lit(i)&&(focus!==null||group!==null||view.k>1.6))cx.fillText(D.nodes[i].name,P[i].x+P[i].r+2/view.k,P[i].y+3/view.k)}}
function loop(){if(heat>.02){step();draw();requestAnimationFrame(loop)}}
function at(e){const b=cv.getBoundingClientRect(),x=(e.clientX-b.left-b.width/2-view.x)/view.k,y=(e.clientY-b.top-b.height/2-view.y)/view.k;let best=null,bd=1e9;P.forEach((p,i)=>{const d=(p.x-x)**2+(p.y-y)**2;if(d<bd&&d<(p.r+4/view.k)**2){bd=d;best=i}});return best}
let drag=null;cv.onmousedown=e=>{drag={x:e.clientX,y:e.clientY,vx:view.x,vy:view.y,moved:false}};
addEventListener('mouseup',e=>{if(drag&&!drag.moved){focus=at(e);draw()}drag=null});
cv.onmousemove=e=>{if(drag){const dx=e.clientX-drag.x,dy=e.clientY-drag.y;if(Math.abs(dx)+Math.abs(dy)>3)drag.moved=true;view.x=drag.vx+dx;view.y=drag.vy+dy;view.user=true;draw();return}
const i=at(e);if(i===null){tip.style.display='none';return}const n=D.nodes[i];tip.innerHTML='<b></b><small></small>';tip.children[0].textContent=`${n.kind} ${n.name}`;tip.children[1].textContent=`${n.path}:${n.line} · ${nb[i].length} links`;tip.style.display='block';tip.style.left=e.clientX+12+'px';tip.style.top=e.clientY+12+'px'};
cv.onwheel=e=>{e.preventDefault();const f=Math.exp(-e.deltaY*.0015);view.k=Math.min(12,Math.max(.02,view.k*f));view.user=true;draw()};
document.getElementById('q').oninput=e=>{const t=e.target.value.toLowerCase();if(!t){focus=null;draw();return}const i=D.nodes.findIndex(n=>n.name.toLowerCase().includes(t));if(i>=0){focus=i;view.x=-P[i].x*view.k;view.y=-P[i].y*view.k}draw()};
addEventListener('resize',size);size();loop();
</script></body></html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_follow_the_calls() {
        // Two four-node cliques joined by one edge make two groups.
        let edges =
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3), (4, 5), (4, 6), (4, 7), (5, 6), (5, 7), (6, 7), (3, 4)];
        let group = communities(8, &edges);
        assert!(group[..4].iter().all(|&g| g == group[0]));
        assert!(group[4..].iter().all(|&g| g == group[4]));
        assert_ne!(group[0], group[4]);
        let node = |id: usize, name: &str| ViewNode {
            id,
            name: name.into(),
            kind: "fn".into(),
            path: "src/a.rs".into(),
            line: 1,
        };
        let view = View { nodes: vec![node(0, "a</script>"), node(1, "b")], edges: vec![(0, 1)], truncated: false };
        let page = render(&view, "demo").unwrap();
        assert!(page.contains("a<\\/script>") && !page.contains("a</script>"));
    }
}
