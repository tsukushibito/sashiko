// Small, fixed illustrations and plots. The actual audio stays on the audio clock.
function landscape(index) {
  const [sky,horizon,light,...ridges] = [
    ["#9dbdb1","#ffe4ac","#fff5cf","#dbc79e","#94aba0","#638d82","#396963","#1c4646"],
    ["#866e89","#fcba86","#ffe3be","#bc8576","#966773","#604f67","#383d51","#232e3e"],
    ["#86a9c7","#facc9b","#ffedbb","#c0a8a3","#8997a6","#666f84","#3e5769","#203b49"],
    ["#aabcb9","#f1ddba","#fff2bd","#b0b2a6","#91a196","#638480","#3d605e","#213f42"]
  ][index%4];
  let seed = 1414+23*index;
  const rnd = () => (seed = seed*16807%2147483647)/2147483647;
  let svg = '<defs><linearGradient id="sky" x2="0" y2="1" gradientUnits="objectBoundingBox">'
    + '<stop stop-color="'+sky+'"/><stop offset=".68" stop-color="'+horizon+'"/></linearGradient>'
    + '<radialGradient id="haze"><stop stop-color="'+light+'" stop-opacity=".62"/><stop offset="1" stop-color="'+light+'" stop-opacity="0"/></radialGradient>'
    + '<filter id="grain"><feTurbulence type="fractalNoise" baseFrequency=".53" numOctaves="3" stitchTiles="stitch"/></filter></defs>'
    + '<rect width="920" height="180" fill="url(#sky)"/><ellipse cx="673" cy="64" rx="210" ry="145" fill="url(#haze)"/>'
    + '<ellipse id="sun" cx="673" cy="64" rx="31" ry="31" fill="'+light+'"/>';
  for (let i=0;i<20;i++) {
    const x = rnd()*1030;
    const y = rnd()*79+15;
    svg += '<path fill="'+light+'" opacity=".29" d="M'+x+' '+y+'q-55 -6 -'+(70+125*rnd())+' 3z"/>';
  }
  ridges.forEach((fill,n)=>{
    let path = 'M0 180';
    const phase = 1.5*n+rnd();
    for (let x=0;x<=920;x+=2) {
      const delta = Math.abs(x-646+n*28);
      const elevation = delta*.27 + Math.sin(x/48+phase)*12 + Math.sin(x/21+phase)*5;
      const y = Math.round(100+23*n-elevation-2*rnd()-Math.sin(x/8+phase)*2);
      path += 'L'+x+' '+y;
      if (n>=2 && rnd() < .44 && x>330) {
        const h = Math.round((rnd()*.9+.1)*(n===4?27:n*3));
        path += 'l-2 1 1 -'+(h/2)+' 1 -'+(h/2)+' 2 '+h;
      }
    }
    svg += '<path fill="'+fill+'" d="'+path+' L920 180Z"/>';
  });
  for (const [x,y,s] of [[543,40,1],[567,33,.69],[520,29,.54],[588,25,.5]]) {
    svg += '<path d="M-10 -3Q-5 -4 0 1Q4 -5 10 -5Q4 -3 0 3Q-5 -2 -10 -3" transform="translate('+x+' '+y+')scale('+s+')" fill="'+ridges[4]+'"/>';
  }
  $("valley").innerHTML = svg+'<rect width="920" height="180" opacity=".13" filter="url(#grain)"/>';
  sizeSun();
}

function sizeSun() {
  const {width,height} = $("valley").getBoundingClientRect();
  const r = Math.min(width*.057,height*.17);
  $("sun").setAttribute("rx",r*920/width);
  $("sun").setAttribute("ry",r*180/height);
}

function canvas(name) {
  const el = $(name);
  const w = el.clientWidth, h = el.clientHeight;
  const scale = window.devicePixelRatio;
  if (el.width !== Math.round(w*scale) || el.height !== Math.round(h*scale)) {
    el.width = Math.round(w*scale);
    el.height = Math.round(h*scale);
  }
  const ctx = el.getContext("2d");
  ctx.setTransform(scale,0,0,scale,0,0);
  ctx.clearRect(0,0,w,h);
  ctx.font = "11px Consolas, monospace";
  return [ctx,w,h];
}
function cursor(ctx,x,h) {
  ctx.fillStyle = "#c34a2e";
  ctx.fillRect(x,0,1.6,h);
  ctx.beginPath();
  ctx.moveTo(x-4,0);
  ctx.lineTo(x+4,0);
  ctx.lineTo(x,6);
  ctx.fill();
}
function waveform(pos) {
  const [ctx,w,h] = canvas("wave");
  const {length,repeat,song,lo,hi} = player;
  const current = w*pos/length;
  const mid = h*.4;
  if (repeat) {
    ctx.fillStyle = "#f9e7d8";
    ctx.fillRect(lo/length*w,0,(hi-lo)/length*w,h-16);
  }
  const count = Math.min(Math.floor(w/2.2),song.wave.length);
  for (let i=0;i<count;i++) {
    const x = w*i/count;
    const start = Math.floor(i*song.wave.length/count);
    const end = Math.floor((i+1)*song.wave.length/count);
    let gain = 0;
    for (let j=start;j<end;j++) gain = Math.max(gain,song.wave[j]);
    const a = Math.max(1,mid*Math.pow(gain/255,.66));
    ctx.fillStyle = x < current ? "#15645a" : "#85aaa1";
    ctx.fillRect(x,mid-a,Math.max(1,w/count-.6),a*2);
  }
  ctx.fillStyle = "#607370";
  const divisions = w<440 ? 4 : 6;
  for (let i=0;i<=divisions;i++) {
    ctx.textAlign = i===0 ? "start" : i===divisions ? "end" : "center";
    ctx.fillText(clock(i*length/divisions,length<8),i*w/divisions,h-1);
  }
  for (const note of memos()) {
    ctx.fillStyle = "#b68529";
    ctx.fillRect(note.time/length*w,0,3,8);
  }
  cursor(ctx,current,h-15);
}
function windowOfBars(pos) {
  const visible = Math.min(player.song.bars,$("roll").clientWidth>460 ? 8 : 4);
  const first = Math.min(player.song.bars-visible,Math.floor(pos/player.bar/visible)*visible);
  return [first,visible];
}
function piano(pos) {
  const [ctx,w,h] = canvas("roll");
  const [first,bars] = windowOfBars(pos);
  const {beats,ppq} = player.song;
  const beat = (w-29)/(bars*beats);
  const top = player.high;
  const dy = (h-17)/(top-player.low+1);
  ctx.textAlign = "start";
  for (let key=top; key>=player.low;key--) {
    const y = 17+(top-key)*dy;
    if (key%12===0) {
      ctx.fillStyle = "#e3e9e5";
      ctx.fillRect(29,y+dy,w-29,1);
      ctx.fillStyle = "#617873";
      ctx.fillText("C"+(Math.floor(key/12)-1),0,Math.min(h-1,y+dy+2));
    } else if ([1,3,6,8,10].includes(key%12)) {
      ctx.fillStyle = "#f6f6f1";
      ctx.fillRect(29,y,w-29,dy);
    }
  }
  for (let i=0;i<bars*beats;i++) {
    const x = 29+i*beat;
    if (i%beats===0) {
      ctx.fillStyle = "#617873";
      ctx.fillText(first+1+i/beats,x+3,10);
    }
    ctx.fillStyle = i%beats===0 ? "#c9d8d3" : "#e8ede8";
    ctx.fillRect(x,15,1,h-15);
  }
  for (const track of player.tracks) {
    ctx.fillStyle = track.color;
    const active = player.audible(track);
    for (const [tick,duration,key,velocity] of track.notes) {
      const x = 29+beat*(tick/ppq-first*beats);
      const end = x+beat*duration/ppq;
      if (end<=29 || x>=w) continue;
      ctx.globalAlpha = active ? .62+velocity/320 : .09;
      ctx.fillRect(Math.max(29,x),17+(top-key)*dy,Math.max(1,end-Math.max(29,x)-1),Math.max(2,dy-.45));
    }
  }
  ctx.globalAlpha = 1;
  cursor(ctx,29+(pos/player.bar-first)*beats*beat,h);
}
function spectrum() {
  const [ctx,w,h] = canvas("spectrum");
  const {bands,analyser,playing} = player;
  if (playing) analyser.getByteFrequencyData(bands);
  const count = 40;
  const step = w/count;
  const index = n=>Math.ceil(30*(18000/30)**(n/count)*4096/48000);
  for (let i=0; i<count; i++) {
    let level = 0;
    if (playing) {
      for (let b=index(i); b<Math.max(index(i)+1,index(i+1)); b++) level = Math.max(level,bands[b]);
    }
    const value = 2+level*(h-20)/255;
    ctx.fillStyle = level>236?"#c34a2e":"#72a498";
    ctx.fillRect(i*step,h-19-value,step-1.5,value);
  }
  ctx.fillStyle = "#637873";
  for (const [hz,label] of [[30,"30 Hz"],[150,"150"],[1000,"1k"],[5000,"5k"],[18000,"18k"]]) {
    ctx.textAlign = hz===30 ? "start" : hz===18000 ? "end" : "center";
    ctx.fillText(label,w*Math.log(hz/30)/Math.log(600),h-5);
  }
}
