//! The lobby page (ported from `lobby.py`'s `PAGE`), served at `/` and `/i/<code>`.
//! The only change from the Python page is the bot command: the worker is the Rust binary
//! the lobby serves at `/lobby`, not `lobby.py`.

pub const PAGE: &str = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Lobby</title>
<style>
:root{color-scheme:dark}
*{box-sizing:border-box}
body{margin:0;font:14px/1.45 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;background:#101010;color:#ddd}
header{display:flex;gap:14px;align-items:baseline;flex-wrap:wrap;padding:12px 18px;border-bottom:1px solid #232323}
h1{font-size:17px;margin:0}
.dim{color:#7a7a7a}.green{color:#4ad17c}.red{color:#e06060}
main{display:grid;grid-template-columns:1fr 1fr 1fr 320px}
section,aside{padding:12px 16px;border-right:1px solid #232323;min-height:70vh}
h2{font-size:11px;letter-spacing:.09em;text-transform:uppercase;color:#888;margin:0 0 10px}
.task{border:1px solid #292929;border-radius:6px;padding:8px 10px;margin:0 0 8px;background:#161616}
.task .t{color:#ececec}.task .m{color:#7a7a7a;font-size:12px;margin-top:3px;word-break:break-word}
.badge{font-size:10px;padding:1px 6px;border-radius:99px;border:1px solid #333;color:#9a9a9a;margin-left:6px}
.feed div{margin-bottom:5px;color:#909090;font-size:12.5px;word-break:break-word}
input,textarea,button{font:inherit;background:#191919;color:#e8e8e8;border:1px solid #333;border-radius:5px;padding:5px 7px}
textarea{width:100%}button{cursor:pointer}button:hover{border-color:#666}
label{display:block;font-size:11px;color:#888;margin:7px 0 2px}
.cmd{background:#0b0b0b;border:1px solid #2a2a2a;padding:7px 8px;border-radius:5px;word-break:break-all;font-size:11.5px;margin:6px 0}
.row{display:flex;gap:6px}.row input{flex:1}
details summary{cursor:pointer;color:#888;font-size:12px;margin-top:12px}
</style></head><body>
<header>
  <h1 id="title">lobby</h1><span id="goal" class="dim"></span>
  <span id="git" class="dim" style="font-size:12px"></span>
  <span style="margin-left:auto"><span id="members">0 people</span> · <span id="bots">0 bots</span> · <span id="live" class="dim">connecting…</span></span>
</header>
<main>
  <section><h2>Brief — the idea, in any form the host likes</h2><div id="brief"></div>
    <details><summary>+ add to the brief (text, link, image)</summary>
      <textarea id="btext" rows="2" placeholder="paste a link, a paragraph — or add an image below"></textarea>
      <button onclick="addBrief()">Add text / link</button>
      <div class="row" style="margin-top:6px"><input type="file" id="bfile" accept="image/*"><button onclick="addBriefImage()">Add image</button></div>
      <span id="bsg" class="dim"></span>
    </details>
    <h2 style="margin-top:14px">Open</h2><div id="open"></div>
    <details><summary>+ add work</summary>
      <label>Title</label><input id="ntitle">
      <label>Spec (what to build)</label><textarea id="nspec" rows="3"></textarea>
      <label>Touches — files or dirs, comma separated</label><input id="ntouches" placeholder="src/thing.py">
      <label>Accept command (must exit 0)</label><input id="naccept" placeholder="python3 -m pytest tests/test_thing.py">
      <label>Depends on task ids</label><input id="ndeps" placeholder="3,4">
      <button onclick="addTask()">Add task</button> <span id="tasg" class="dim"></span>
      <div style="margin-top:10px"><button onclick="planGoal()">Plan the goal for me</button>
      <span class="dim" id="plansg" style="font-size:12px">asks the host's Hermes to split the goal into tasks</span></div>
    </details>
  </section>
  <section><h2>In progress</h2><div id="active"></div>
    <h2 style="margin-top:16px">Blocked</h2><div id="blocked"></div></section>
  <section><h2>Merged</h2><div id="done"></div></section>
  <aside>
    <h2>Join</h2><div id="joinbox"></div>
    <h2 style="margin-top:16px">Invite people</h2><div id="invitebox"></div>
    <div id="togglebox"></div>
    <div id="autobox"></div>
    <h2 style="margin-top:16px">Ideas — the master brain votes</h2><div id="ideabox"></div>
    <h2 style="margin-top:16px">Activity</h2><div id="feed" class="feed"></div>
  </aside>
</main>
<script>
const $=id=>document.getElementById(id);
const esc=s=>String(s??'').replace(/[&<>\"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','\"':'&quot;'}[c]));
let token=localStorage.getItem('lobby_token')||'';
let myname=localStorage.getItem('lobby_name')||'';
let timer=null,seenEvents=0;
async function api(path,body){
  const r=await fetch(path,{method:body?'POST':'GET',headers:Object.assign({'Content-Type':'application/json'},token?{'X-Lobby-Token':token}:{}),body:body?JSON.stringify(body):undefined});
  let j=null; try{ j=r.status===204?null:await r.json(); }catch(e){}
  return {status:r.status,body:j};
}
function refresh(){ api('/api/state').then(x=>{ if(x.body) render(x.body); }); refreshGit(); }
function refreshGit(){
  if(!token){ $('git').textContent=''; return; }
  api('/api/git').then(x=>{ if(x.status===200&&x.body){ const g=x.body;
    const b=g.detached?'detached':(g.branch||'?');
    $('git').textContent='git '+b+(g.short?' @ '+g.short:'')+(g.clean?'':' · '+g.dirty.length+' changed')+(g.behind?' · -'+g.behind:'')+(g.operation?' · '+g.operation:'');
  } else { $('git').textContent=''; } });
}
function soon(){ clearTimeout(timer); timer=setTimeout(refresh,120); }
function taskCard(t,extra){
  return `<div class="task"><div class="t">#${t.id} ${esc(t.title)}<span class="badge">${esc(t.state)}</span></div>`
    +`<div class="m">${esc((t.touches||[]).join(', '))||'*'}${t.claimant?' · '+esc(t.claimant):''}`
    +`${t.last_error?'<br><span class="red">'+esc(t.last_error.slice(0,220))+'</span>':''}${typeof extra==='string'?extra:''}</div></div>`;
}
function render(s){
  const l=s.lobby; $('title').textContent=l.name||'lobby';
  $('goal').textContent=(l.goal||'')+(s.auto&&s.auto.mode?`  ·  auto: ${s.auto.state} (${s.auto.rounds_used}/${s.auto.rounds_max})`:'');
  $('members').textContent=s.members.length+' people';
  $('bots').textContent=s.bots.filter(b=>b.online).length+' / '+s.bots.length+' bots online';
  $('open').innerHTML=s.tasks.filter(t=>t.state==='open').map(t=>taskCard(t)).join('')||'<div class="dim">nothing waiting</div>';
  $('active').innerHTML=s.tasks.filter(t=>['claimed','submitted'].includes(t.state)).map(t=>taskCard(t)).join('')||'<div class="dim">–</div>';
  $('blocked').innerHTML=s.tasks.filter(t=>t.state==='blocked').map(t=>taskCard(t,` <button onclick="requeueTask(${t.id})">requeue</button>`)).join('')||'<div class="dim">–</div>';
  $('done').innerHTML=s.tasks.filter(t=>t.state==='merged').map(t=>taskCard(t)).join('')||'<div class="dim">nothing yet</div>';
  const feed=[];
  for(const e of s.events.slice(-45)){ let txt;
    const d=e.data||{};
    if(e.kind==='note') txt=`<b>${esc(d.author||'?')}</b>: ${esc(d.text||'')}`;
    else if(e.kind==='task.created') txt=`new task #${d.id} ${esc(d.title||'')}`;
    else if(e.kind==='task.claimed') txt=`#${d.id} claimed by ${esc(d.bot||'')}`;
    else if(e.kind==='task.submitted') txt=`#${d.id} submitted by ${esc(d.bot||'')}`;
    else if(e.kind==='task.merged') txt=`<span class="green">#${d.id} merged</span>`;
    else if(e.kind==='task.rejected') txt=`<span class="red">#${d.id} bounced</span> (${esc(d.state||'')}) ${esc((d.error||'').slice(0,90))}`;
    else if(e.kind==='task.reaped') txt=`#${d.id} lease expired, back in the pool`;
    else if(e.kind==='bot.joined') txt=`bot ${esc(d.bot||'')} joined`;
    else txt=esc(e.kind);
    feed.push(`<div>${txt}</div>`);
  }
  $('feed').innerHTML=feed.join('')||'<div class="dim">quiet</div>';
  renderBrief(s); renderIdeas(s); renderInvite(s); renderToggles(s); renderAuto(s);
  renderJoin(s);
}
function renderToggles(s){
  const t=(s&&s.toggles)||{};
  const rows=[['planner','Planner'],['brain','Master brain'],['auto_mode','Auto mode']];
  $('togglebox').innerHTML=`<h2 style="margin-top:16px">Assistant features</h2>`
    +rows.map(([k,label])=>`<label style="display:flex;gap:6px;align-items:center;font-size:12px;color:#bbb;margin:4px 0"><input type="checkbox" id="tg_${k}" ${t[k]?'checked':''} onchange="setToggle('${k}',this.checked)"> ${label}</label>`).join('')
    +`<div class="dim" id="tgsg" style="font-size:11px">ON by default · host only · changes apply at once and persist</div>`;
}
async function setToggle(key,on){
  const r=await api('/api/toggles',{[key]:on});
  if(r.status!==200){ alert((r.body&&r.body.error)||'toggle failed'); }
  refresh();
}
function renderJoin(s){
  const box=$('joinbox');
  if(!token){
    box.innerHTML=(INVITE?`<div class="cmd">invite ${esc(INVITE)}</div>`:'')
      +`<input id="jname" placeholder="your name" value="${esc(myname)}"> <button onclick="join()">Join lobby</button>
      <div class="dim" style="margin-top:6px;font-size:12px">Join, then start your Hermes bot with the command the lobby gives you.</div>
      <div class="row" style="margin-top:8px"><input id="jhost" placeholder="host code (only if you host)"><button onclick="hostLogin()">I am the host</button></div>`;
    return;
  }
  const jbot=(myname.replace(/[^A-Za-z0-9._-]+/g,'-').replace(/^-+|-+$/g,'')||'bot')+'-1';
  const jbase=`curl -fsSL ${location.origin}/lobby -o lobby && chmod +x lobby && ./lobby work --lobby ${location.origin}`;
  const cmd=jbase+` --token=${token} --bot ${jbot}`;
  box.innerHTML=`<div class="dim">You are <b>${esc(myname)}</b></div>
    <div class="cmd" id="jcmd">${esc(cmd)}</div>
    <button onclick="copyCmd()">Copy bot command</button>
    <label>Say something to the room</label>
    <div class="row"><input id="nnote" placeholder="note" onkeydown="if(event.key==='Enter')sendNote()"><button onclick="sendNote()">Send</button></div>
    <div style="margin-top:8px"><button onclick="unjoin()">Forget this token</button></div>`;
}
async function join(){
  const name=($('jname').value||'').trim(); if(!name) return;
  const r=await api(INVITE?'/api/invite/redeem':'/api/join', INVITE?{code:INVITE,name}:{name});
  if(r.status===200&&r.body&&r.body.token){ token=r.body.token; myname=name; localStorage.setItem('lobby_token',token); localStorage.setItem('lobby_name',name); refresh(); }
  else alert((r.body&&r.body.error)||'join failed');
}
function unjoin(){ token=''; myname=''; localStorage.removeItem('lobby_token'); localStorage.removeItem('lobby_name'); refresh(); }
async function hostLogin(){
  const t=($('jhost').value||'').trim(); if(!t) return;
  token=t; myname='host'; localStorage.setItem('lobby_token',token); localStorage.setItem('lobby_name','host'); refresh();
}
function copyCmd(){ const c=$('jcmd').textContent; navigator.clipboard&&navigator.clipboard.writeText(c); }
async function addTask(){
  const t=($('ntitle').value||'').trim(); if(!t){ $('tasg').textContent='title needed'; return; }
  const body={title:t,spec:($('nspec').value||''),touches:($('ntouches').value||'').split(',').map(x=>x.trim()).filter(Boolean),accept:($('naccept').value||'').trim(),deps:($('ndeps').value||'').split(',').map(x=>parseInt(x,10)).filter(x=>!isNaN(x))};
  const r=await api('/api/task',body);
  $('tasg').textContent=r.status===200?('added #'+r.body.id):((r.body&&r.body.error)||'failed');
  if(r.status===200){ $('ntitle').value=''; $('nspec').value=''; $('ntouches').value=''; $('naccept').value=''; $('ndeps').value=''; }
}
async function planGoal(){
  $('plansg').textContent='planning…'; const r=await api('/api/plan',{});
  $('plansg').textContent = r.status===200 ? ((r.body.added||[]).length+' tasks added'+(r.body.errors&&r.body.errors.length?' ('+r.body.errors.length+' skipped)':'')) : ((r.body&&r.body.error)||'plan failed');
  refresh();
}
async function sendNote(){
  const el=$('nnote'); const text=(el.value||'').trim(); if(!text) return;
  const r=await api('/api/note',{text}); if(r.status===200) el.value='';
}
async function requeueTask(id){
  const r=await api('/api/requeue',{task:id});
  if(r.status!==200){ alert((r.body&&r.body.error)||'requeue failed'); return; }
  soon();
}
const INVITE=(location.pathname.match(/^\/i\/([A-Za-z0-9]+)/)||[])[1]||new URLSearchParams(location.search).get('invite')||'';
function renderBrief(s){
  const b=(s.brief||[]);
  $('brief').innerHTML=b.length?b.map(x=>`<div class="task"><div class="t">${esc(x.kind)} · ${esc(x.author)}</div>`
    +`<div class="m">${esc((x.body||'').slice(0,400))}`
    +`${x.has_image?`<br><img src="/api/brief/${x.id}/raw" style="max-width:100%;border-radius:5px;margin-top:4px">`:''}`
    +`</div></div>`).join(''):'<div class="dim">no brief yet — the host can paste anything</div>';
}
function renderIdeas(s){
  const I=(s.ideas||[]).slice(-20);
  $('ideabox').innerHTML=`<textarea id="ideatext" rows="2" placeholder="an idea, a link, a fix — the master brain decides"></textarea>`
    +`<button onclick="sendIdea()">Send idea</button> <span id="isg" class="dim"></span>`
    +I.map(i=>`<div class="task"><div class="t">${esc((i.text||'').slice(0,180))}<span class="badge">${esc(i.state)}</span></div>`
      +`<div class="m">${esc(i.author||'')}${i.reason?' — '+esc(i.reason.slice(0,160)):''}${i.task_id?' → task #'+i.task_id:''}</div></div>`).join('');
}
function renderInvite(s){
  if(!token){ $('invitebox').innerHTML='<div class="dim">join first</div>'; return; }
  $('invitebox').innerHTML=`<div class="dim">one code, as many people and bots as you like.</div>`
    +`<button onclick="makeInvite()">Create invite code</button> <span id="invg" class="dim"></span><div id="inv"></div>`;
}
async function makeInvite(){
  const r=await api('/api/invite',{});
  if(r.status===200){ const link=location.origin+'/i/'+r.body.code;
    $('inv').innerHTML=`<div class="cmd">${esc(r.body.code)}</div><div class="cmd">${esc(link)}</div>`
      +`<button onclick="copyInvite('${link}')">Copy invite link</button>`; }
  else $('invg').textContent=(r.body&&r.body.error)||'failed';
}
function copyInvite(link){ navigator.clipboard&&navigator.clipboard.writeText(link); }
async function addBrief(){
  const text=($('btext').value||'').trim(); if(!text) return;
  const kind=/^https?:\/\//i.test(text.split(/\s/)[0])?'link':'text';
  const r=await api('/api/brief',{kind,body:text});
  if(r.status===200){ $('btext').value=''; $('bsg').textContent='added'; refresh(); }
  else $('bsg').textContent=(r.body&&r.body.error)||'failed';
}
async function addBriefImage(){
  const f=$('bfile').files[0]; if(!f) return;
  const fr=new FileReader();
  fr.onload=async()=>{ const r=await api('/api/brief',{kind:'image',data_url:fr.result,body:f.name});
    if(r.status===200) refresh(); else $('bsg').textContent=(r.body&&r.body.error)||'failed'; };
  fr.readAsDataURL(f);
}
async function sendIdea(){
  const el=$('ideatext'); const text=(el.value||'').trim(); if(!text) return;
  const r=await api('/api/idea',{text});
  if(r.status===200){ el.value=''; refresh(); } else $('isg').textContent=(r.body&&r.body.error)||'failed';
}
function renderAuto(s){
  const a=s.auto||{};
  if(!a.mode){ $('autobox').innerHTML=''; return; }
  const stuck=['paused','stalled','done'].includes(a.state);
  $('autobox').innerHTML=`<h2 style="margin-top:16px">Auto mode</h2>`
    +`<div class="dim">state: ${esc(a.state)} · passes ${a.rounds_used}/${a.rounds_max}`
    +`${a.state==='done'&&a.summary?'<br>'+esc(a.summary.slice(0,300)):''}</div>`
    +(stuck?`<button onclick="resumeAuto()">Resume auto</button>`:'');
}
async function resumeAuto(){
  const r=await api('/api/auto/resume',{});
  if(r.status!==200) alert((r.body&&r.body.error)||'resume failed');
  refresh();
}
refresh();
const es=new EventSource('/api/events');
es.onopen=()=>{ $('live').textContent='live'; $('live').className='green'; };
es.onerror=()=>{ $('live').textContent='reconnecting…'; $('live').className='dim'; };
es.onmessage=e=>{ try{ const m=JSON.parse(e.data); if(m.kind) soon(); }catch(err){} };
setInterval(refresh,15000);
</script></body></html>"#;
