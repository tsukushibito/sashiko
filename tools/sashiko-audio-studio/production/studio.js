"use strict";
const $ = id => document.getElementById(id);
const project = JSON.parse($("session").textContent);
const playlist = [...project.songs,project.fx];
const palette = ["#ba6130","#c99831","#34716e","#61937a","#83a448","#3988ac","#685d9f","#c87579","#9f6175"];
const player = new Player();
const pressed = (button,on)=>button.setAttribute("aria-pressed",String(on));
const pad = n=>String(n).padStart(2,"0");
const clock = (s,fine=false)=>pad(Math.floor(s/60))+":"+pad(Math.floor(s%60))+
  (fine ? "."+pad(Math.floor(s*100+.000001)%100) : "");
const memoKey = "sashiko-notes-"+project.title;
let notes = {};
try {
  notes = JSON.parse(localStorage.getItem(memoKey)) || {};
} catch {}
const memos = ()=>notes[player.song.file] || [];
let writingAt = null;

function make(parent,tag,text) {
  const element = document.createElement(tag);
  element.textContent = text;
  parent.appendChild(element);
  return element;
}
async function run(action) {
  const generation = player.generation;
  $("feedback").textContent = "";
  try {
    await action();
  } catch (error) {
    if (generation === player.generation) {
      player.stop();
      $("feedback").textContent = "再生できませんでした。"+error.message;
    }
  }
  draw();
}

function setRange(input) {
  const value = input.value / input.max;
  input.style.setProperty("--fill",value*100+"%");
  input.title = Math.round(value*100)+"%";
}
function trackRows() {
  const rows = $("tracks");
  rows.replaceChildren();
  const presets = $("presets");
  presets.replaceChildren();
  const music = !!player.tracks.length;
  rows.classList.toggle("library",!music);
  $("mixTitle").textContent = music ? "ミキサー" : "効果音　"+Object.keys(project.fx.clips).length;
  $("reset").textContent = music ? "リセット" : "連続試聴";
  if (!music) {
    const clips = Object.values(project.fx.clips);
    for (const clip of clips) {
      const play = make(rows,"button",clip.title);
      make(play,"span",(clip.stats.frames/48000).toFixed(1)+" s");
      play.title = clip.id;
      pressed(play,clip===player.song);
      play.onclick = ()=>{
        const scroll = rows.scrollTop;
        openClip(clip);
        rows.scrollTop = scroll;
        run(()=>player.toggle());
      };
    }
    return;
  }
  function update(preset) {
    for (const button of presets.children) pressed(button,button.textContent===preset);
    for (const t of player.tracks) {
      t.row.classList.toggle("dim",!player.audible(t));
      pressed(t.soloButton,t.solo);
      pressed(t.muteButton,t.mute);
      t.level.value = t.gain*100;
      setRange(t.level);
    }
    run(()=>player.mix());
  }
  for (const t of player.tracks) {
    const el = t.row = make(rows,"div","");
    el.className = "track";
    el.style.setProperty("--hue",t.color);
    const link = make(el,"a",t.label);
    link.href = t.file;
    link.download = "";
    link.title = t.stem+" / FLAC ↓";
    t.level = make(el,"input","");
    t.level.type = "range";
    t.level.max = 100;
    t.level.value = 100;
    t.level.setAttribute("aria-label",t.label+" 音量");
    setRange(t.level);
    t.level.oninput = ()=>{ t.gain = t.level.value/100; update(); };
    for (const key of ["mute","solo"]) {
      const btn = t[key+"Button"] = make(el,"button",key==="mute"?"M":"S");
      btn.title = t.label+(key==="mute"?" 消音":" ソロ");
      btn.setAttribute("aria-label",btn.title);
      pressed(btn,false);
      btn.onclick = ()=>{
        t[key] = !t[key];
        if (key==="solo" && t.solo) t.mute = false;
        update();
      };
    }
  }
  function setScene(name,gains) {
    for (const t of player.tracks) {
      t.gain = gains[t.stem] ?? 1;
      t.solo = t.mute = false;
    }
    update(name);
  }
  for (const [name,gains] of Object.entries(player.song.presets)) {
    const button = make(presets,"button",name);
    pressed(button,Object.values(gains).every(g=>g===1));
    button.onclick = ()=>setScene(name,gains);
  }
  $("reset").onclick = ()=>setScene(presets.firstChild?.textContent,{});
}

function openClip(song) {
  player.open(song);
  const music = !!song.tracks;
  const index = music ? playlist.indexOf(song) : playlist.length-1;
  Array.from($("playlist").children).forEach((btn,i)=>btn.setAttribute("aria-current",String(i===index)));
  landscape(index);
  $("feedback").textContent = "";
  $("title").textContent = song.title;
  $("memo").value = "";
  writingAt = null;
  $("chapter").textContent = pad(index+1)+"　"+playlist[index].role;
  $("meta").textContent = music ? song.bpm+" BPM　 ·　 "+song.beats+"/4　 ·　 "+song.bars+" 小節"
    : song.id===project.fx.id ? "SOUND REEL　 /　 "+Object.keys(song.clips).length+" FILES" : song.id;
  $("wave").setAttribute("aria-valuemax",player.length);
  $("total").textContent = clock(player.length,player.length<8);
  $("flac").href = song.file;
  $("pick").textContent = "比較用の音源を選ぶ";
  $("ref").value = "";
  $("region").hidden = $("notation").hidden = !music;
  $("seek").hidden = !music && !song.cues;
  $("section").replaceChildren();
  pressed($("loop"),false);
  if (music) {
    $("midi").href = song.id+".mid";
    $("xml").href = song.id+".musicxml";
    for (const id of ["from","to"]) {
      $(id).min = 1;
      $(id).max = song.bars;
      $(id).value = id==="from" ? 1 : song.bars;
    }
    for (const [bar,label] of Object.entries(song.sections)) {
      make($("section"),"option",pad(bar)+"　"+label).value = (bar-1)*player.bar;
    }
    const keys = song.tracks.flatMap(t=>t.notes.map(n=>n[2]));
    player.low = Math.min(...keys)-1;
    player.high = Math.max(...keys)+1;
  } else {
    for (const [time,name] of song.cues || []) {
      make($("section"),"option",clock(time,true)+"　"+song.clips[name].title).value = time;
    }
    $("reset").onclick = ()=>{
      openClip(project.fx);
      run(()=>player.toggle());
    };
  }
  $("section").hidden = !$("section").options.length;
  $("stats").replaceChildren();
  for (const [key,label] of [["lufs","LUFS"],["peak4x","dB 4×"],["rms","dB RMS"]]) {
    const value = make($("stats"),"div","");
    make(value,"b",song.stats[key]?.toFixed(1) || "–");
    make(value,"span",label);
  }
  trackRows();
  drawNotes();
  draw();
}

function drawNotes() {
  const list = $("notes");
  list.replaceChildren();
  for (const [i,note] of memos().entries()) {
    const row = make(list,"li","");
    make(row,"button",clock(note.time,true)).onclick = ()=>move(note.time);
    make(row,"span",note.text);
    const remove = make(row,"button","×");
    remove.setAttribute("aria-label","メモを削除");
    remove.onclick = ()=>{
      memos().splice(i,1);
      storeNotes();
    };
  }
}
function storeNotes() {
  try {
    localStorage.setItem(memoKey,JSON.stringify(notes));
  } catch {
    $("feedback").textContent = "この環境ではメモを保持できません。JSON で保存してください。";
  }
  drawNotes();
  draw();
}
function move(seconds) {
  if (player.repeat && (seconds<player.lo || seconds>=player.hi)) player.setLoop(false);
  player.seek(seconds);
}
function draw() {
  const t = player.position();
  if (player.playing && !player.repeat && t>=player.length) player.stop();
  $("play").setAttribute("aria-label",player.playing ? "一時停止" : "再生");
  $("playIcon").setAttribute("d",player.playing ? "M5 3h5v18H5zm9 0h5v18h-5z" : "M6 3v18l15-9z");
  $("time").textContent = clock(t,player.length<8);
  $("stamp").textContent = clock(writingAt ?? t,true);
  $("wave").setAttribute("aria-valuenow",t.toFixed(3));
  $("bar").textContent = player.song.bars ? Math.min(player.song.bars,Math.floor(t/player.bar)+1)+" 小節" : "";
  if (document.activeElement !== $("section")) {
    const options = $("section").options;
    for (let i=options.length-1;i>=0;i--) {
      if (Number(options[i].value)<=t) {
        $("section").selectedIndex = i;
        break;
      }
    }
  }
  waveform(t);
  if (player.song.tracks) piano(t);
  spectrum();
}
function refresh(t) {
  if (player.playing && t-lastFrame>=33) {
    draw();
    lastFrame = t;
  }
  requestAnimationFrame(refresh);
}
let lastFrame = 0;
$("play").onclick = ()=>run(()=>player.toggle());
$("first").onclick = ()=>move(0);
$("loop").onclick = ()=>player.setLoop(!player.repeat);
$("volume").oninput = ()=>{ setRange($("volume")); player.volume(); };
$("section").onchange = ()=>{ move(Number($("section").value)); $("section").blur(); };
for (const id of ["from","to"]) {
  $(id).onchange = ()=>{
    const limit = value=>Math.max(1,Math.min(player.song.bars,Math.round(Number(value))));
    let from = limit($("from").value), to = limit($("to").value);
    if (from>to) {
      if (id==="from") to = from;
      else from = to;
    }
    $("from").value = from;
    $("to").value = to;
    player.lo = (from-1)*player.bar;
    player.hi = Math.min(player.length,to*player.bar);
    player.setLoop(true);
  };
}
$("wave").onclick = e=>move(e.offsetX/$("wave").clientWidth*player.length);
$("roll").onclick = e=>{
  const [start,count] = windowOfBars(player.position());
  move((start+Math.max(0,(e.offsetX-29)/($("roll").clientWidth-29))*count)*player.bar);
};
$("help").onclick = ()=>$("guide").showModal();
$("a").onclick = ()=>player.compare(false);
$("b").onclick = ()=>player.compare(true);
$("pick").onclick = ()=>$("ref").click();
$("ref").onchange = ()=>{
  const file = $("ref").files[0];
  if (file) run(()=>player.importReference(file));
};
$("memo").oninput = ()=>{
  writingAt = $("memo").value ? (writingAt ?? player.position()) : null;
  draw();
};
$("comment").onsubmit = event=>{
  event.preventDefault();
  const text = $("memo").value.trim();
  if (!text) return;
  const rows = notes[player.song.file] ||= [];
  rows.push({time:writingAt ?? player.position(),text});
  rows.sort((a,b)=>a.time-b.time);
  $("memo").value = "";
  writingAt = null;
  storeNotes();
};
$("export").onclick = ()=>{
  const link = document.createElement("a");
  link.download = project.title+"-試聴メモ.json";
  link.href = URL.createObjectURL(new Blob([JSON.stringify(notes,null,2)],{type:"application/json"}));
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
};
document.addEventListener("keydown",e=>{
  if ($("guide").open || e.altKey || e.ctrlKey || e.metaKey || /INPUT|SELECT/.test(e.target.tagName)) return;
  if (e.code==="Space" && e.target.tagName!=="BUTTON") $("play").click();
  else if (e.code==="ArrowLeft") move(player.position()-player.bar);
  else if (e.code==="ArrowRight") move(player.position()+player.bar);
  else return;
  e.preventDefault();
});
document.title = project.title+"　音楽制作室";
document.querySelector("h1").textContent = project.title;
for (const [i,song] of playlist.entries()) {
  const button = make($("playlist"),"button","");
  make(button,"span",pad(i+1));
  button.append(song.title);
  button.onclick = ()=>openClip(song);
}
openClip(playlist[0]);
window.addEventListener("resize",()=>{sizeSun(); draw();});
requestAnimationFrame(refresh);
