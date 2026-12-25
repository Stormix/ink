// Folds of ink and the Ink cursor, drawn with WebGL 2. Three soft sheets drift slowly and lean
// towards the pointer. The cursor is a solid object: it turns to face the pointer, and you can spin it.
const NOISE = `
uint h3(ivec3 p){uvec3 q=uvec3(p)*uvec3(1597334673u,3812015801u,2798796415u);uint n=(q.x^q.y^q.z)*1597334673u;n^=n>>15;return n*2246822519u;}
vec3 g3(ivec3 p){uint n=h3(p);return vec3(n&1023u,(n>>10)&1023u,(n>>20)&1023u)/511.5-1.;}
float noise(vec3 p){ivec3 i=ivec3(floor(p));vec3 f=fract(p),u=f*f*f*(f*(f*6.-15.)+10.);
#define G(x,y,z) dot(g3(i+ivec3(x,y,z)),f-vec3(x,y,z))
return mix(mix(mix(G(0,0,0),G(1,0,0),u.x),mix(G(0,1,0),G(1,1,0),u.x),u.y),mix(mix(G(0,0,1),G(1,0,1),u.x),mix(G(0,1,1),G(1,1,1),u.x),u.y),u.z);}
`;
const VERT = `#version 300 es
precision highp float;precision highp int;
in vec2 a;uniform vec4 sheet;uniform vec2 shape;uniform float time;uniform mat4 view;uniform vec3 mouse;uniform vec2 shift;
out vec2 uv;out vec3 pos;out vec3 nor;
${NOISE}
vec3 P(float u,float v){
  // slow swings that never add up to more than the composition allows
  float s=sheet.w,t=time,A=.42*sin(t*.23+s),B=.40*sin(t*.17+s*2.),D=.34*sin(t*.19+s*3.),E=.30*sin(t*.13+s);
  A-=.42*sin(s);B-=.40*sin(s*2.);D-=.34*sin(s*3.);E-=.30*sin(s);
  float x=(u-.5)*16.;
  float cy=sheet.y+shape.x*(sin(u*4.2+s+A)*.9+sin(u*8.3+s*2.1-B)*.22),cz=sheet.z+sin(u*5.1+s*1.7+D)*.9;
  float a=1.2*sin(u*5.4+s*1.3+E)+.55,w=shape.y*(.55+.45*sin(u*3.1+s+.6));
  float r=.20*sin(v*5.5+u*9.+s-t*.35)+.11*sin(v*11.-u*14.+s*3.+t*.28)+.42*noise(vec3(u*4.+s,v*1.1,s+t*.09));
  vec3 p=vec3(x+.5*sin(v*2.+u*6.),cy+v*w*.5*cos(a)-r*sin(a),cz+v*w*.5*sin(a)+r*cos(a));
  vec2 d=p.xy-mouse.xy;p.z+=mouse.z*.9*exp(-dot(d,d)*.22);p.y+=mouse.z*.28*exp(-dot(d,d)*.16);
  return p;
}
void main(){
  float u=mix(-.42,1.42,a.x),v=a.y*2.-1.;
  vec3 p=P(u,v),du=P(u+.0022,v)-P(u-.0022,v),dv=P(u,v+.014)-P(u,v-.014);
  uv=vec2(u,a.y);pos=p;nor=normalize(cross(du,dv));
  vec4 c=view*vec4(p,1.);c.xy+=shift*c.w;gl_Position=c;
}`;
const FRAG = `#version 300 es
precision highp float;
in vec2 uv;in vec3 pos;in vec3 nor;out vec4 o;
uniform vec3 light[5];uniform vec3 dark[5];uniform float night;uniform vec3 eye;uniform vec4 shade;
vec3 ramp(vec3 c[5],float t){t=clamp(t,0.,1.)*4.;int i=int(min(floor(t),3.));return mix(c[i],c[i+1],t-float(i));}
// a soft rectangular lamp seen in the glossy surface
float lamp(vec3 r,vec3 to,float size,float soft){float d=acos(clamp(dot(r,to),-1.,1.)),l=1.-smoothstep(size*.4,size+soft,d);return l*l;}
void main(){
  vec3 V=normalize(eye-pos),N=normalize(nor);if(dot(N,V)<0.)N=-N;
  float t=uv.x*.72+uv.y*.28;vec3 base=mix(ramp(light,t),ramp(dark,t),night);
  vec3 L1=normalize(vec3(-5.,-8.,9.)),L2=normalize(vec3(7.,-4.,5.)),L3=normalize(vec3(0.,6.,6.));
  vec3 c1=mix(vec3(1.),vec3(.81,.85,1.),night),c2=mix(vec3(1.,.90,.87),vec3(1.,.79,.74),night),c3=mix(vec3(.87,.90,1.),vec3(.44,.53,1.),night);
  vec3 k=mix(vec3(.50,.22,.22),vec3(.34,.34,.20),night);
  float d1=dot(N,L1),d2=dot(N,L2),d3=dot(N,L3);
  vec3 lit=k.x*c1*max(d1,0.)+k.y*c2*max(d2,0.)+k.z*c3*max(d3,0.);
  vec3 thru=k.x*c1*max(-d1,0.)+k.y*c2*max(-d2,0.)+k.z*c3*max(-d3,0.);
  vec3 col=base*(mix(.36,.015,night)+lit*mix(1.0,.92,night)+thru*mix(.6,.5,night));
  vec3 R=reflect(-V,N);float f=.045+.62*pow(1.-max(dot(N,V),0.),5.);
  vec3 gl=c1*lamp(R,L1,.17,.26)+c2*lamp(R,L2,.13,.22)*.95+c3*lamp(R,L3,.24,.40)*.5;
  col+=gl*mix(.06+f*1.4,.10+f*2.6,night)+mix(vec3(.80,.84,.96)*f*.4,vec3(.06,.08,.26)*f,night);
  col+=base*pow(1.-max(dot(N,V),0.),3.)*mix(.10,.16,night);
  col*=1.-shade.w*exp(-dot(pos.xy-shade.xy,pos.xy-shade.xy)*shade.z);
  col=mix(12.92*col,1.055*pow(max(col,.0001),vec3(1./2.4))-.055,step(.0031308,col));
  col+=(fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))))-.5)/255.;
  o=vec4(col,1.);
}`;
const lin = (h) =>
  [1, 3, 5].map((i) => {
    const c = parseInt(h.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
const SHEETS = [
  {
    at: [0, 0.4, 0.55],
    shape: [1.0, 3.4],
    seed: 0.4,
    light: '#3f57d8 #7f93ee #e9c3cf #f0a3a0 #f7dcd2',
    dark: '#1a2a9a #4a62e8 #8b6fd0 #e07f86 #f2b8a8',
  },
  {
    at: [0, -1.0, -0.9],
    shape: [1.25, 4.2],
    seed: 2.3,
    light: '#efc3c6 #cdd5fa #8297f3 #4259dc #2a3fbc',
    dark: '#e58f8c #7f6fd8 #3f57e0 #1c2ca0 #0c1550',
  },
  {
    at: [0, 1.45, -3.3],
    shape: [1.1, 5.2],
    seed: 4.1,
    light: '#dfe4fb #cfd7fa #f0cfd6 #b4c1f7 #e3e8ff',
    dark: '#0b1038 #1f2f9c #43368a #18236c #070a22',
  },
];
function matrix(eye, to, fx, aspect) {
  const n = (v) => {
      const l = Math.hypot(...v);
      return v.map((c) => c / l);
    },
    x3 = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
    dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const z = n(eye.map((c, i) => c - to[i])),
    x = n(x3([0, 1, 0], z)),
    y = x3(z, x),
    fy = fx * aspect,
    far = 60,
    near = 1,
    a = (far + near) / (near - far),
    b = (2 * far * near) / (near - far);
  const r = [x, y, z].map((v) => [...v, -dot(v, eye)]),
    m = [];
  for (let c = 0; c < 4; c++) m.push(fx * r[0][c], fy * r[1][c], a * r[2][c] + (c === 3 ? b : 0), -r[2][c]);
  return m;
}
const MARK_VERT = `#version 300 es
precision highp float;
in vec3 a;in vec3 n;uniform mat4 view;uniform mat3 rot;uniform vec3 at;uniform vec2 shift;out vec3 pos;out vec3 nor;
void main(){pos=rot*a+at;nor=rot*n;vec4 c=view*vec4(pos,1.);c.xy+=shift*c.w;gl_Position=c;}`;
const MARK_FRAG = `#version 300 es
precision highp float;
in vec3 pos;in vec3 nor;out vec4 o;uniform vec3 day;uniform vec3 dusk;uniform float night;uniform float time;uniform vec3 eye;
float lamp(vec3 r,vec3 to,float size,float soft){return 1.-smoothstep(size,size+soft,acos(clamp(dot(r,to),-1.,1.)));}
// what the polish reflects: a pale room by day, a dark one at night, and the ink all around
vec3 room(vec3 r){
  float band=sin(r.x*2.6+r.y*3.4+time*.25)*.5+.5,low=smoothstep(.35,-.5,r.y);
  vec3 ink=mix(mix(vec3(.09,.16,.82),vec3(.95,.42,.40),smoothstep(.35,.85,band)),mix(vec3(.02,.04,.45),vec3(.80,.24,.22),smoothstep(.45,.95,band)),night);
  return mix(mix(vec3(.72,.77,.90),vec3(.03,.035,.10),night),ink,low*.85+.1);
}
void main(){
  vec3 N=normalize(nor),V=normalize(eye-pos);if(dot(N,V)<0.)N=-N;
  vec3 base=mix(day,dusk,night),R=reflect(-V,N);
  // lamps close enough for the light to change across each face
  vec3 L1=normalize(vec3(-3.4,1.2,6.2)-pos),L2=normalize(vec3(4.6,-1.6,3.4)-pos),L3=normalize(vec3(.6,5.2,3.6)-pos);
  vec3 c1=mix(vec3(1.),vec3(.86,.89,1.),night),c2=mix(vec3(1.,.88,.84),vec3(1.,.72,.66),night),c3=mix(vec3(.90,.93,1.),vec3(.50,.58,1.),night);
  float w=.25;
  vec3 lit=.62*c1*max((dot(N,L1)+w)/(1.+w),0.)+mix(.22,.34,night)*c2*max(dot(N,L2),0.)+mix(.30,.30,night)*c3*max(dot(N,L3),0.);
  float f=.045+.80*pow(1.-max(dot(N,V),0.),5.);
  vec3 col=base*(lit+mix(.20,.07,night))+room(R)*f*1.25;
  col+=(c1*lamp(R,L1,.10,.42)*.75+c2*lamp(R,L2,.08,.36)*.9+c3*lamp(R,L3,.16,.44)*.8)*(.09+f*1.7);
  col=mix(12.92*col,1.055*pow(max(col,.0001),vec3(1./2.4))-.055,step(.0031308,col));
  o=vec4(col,1.);
}`;
const OUTLINES = [
    [
      3, 7.4, 2.9, 7.1, 2.8, 6.7, 2.7, 6.3, 2.7, 6.0, 2.8, 5.6, 2.8, 5.2, 3.0, 4.9, 3.1, 4.5, 3.3, 4.2, 3.5,
      3.9, 3.8, 3.6, 4.1, 3.4, 4.4, 3.2, 4.7, 3.0, 5.0, 2.9, 5.4, 2.8, 5.8, 2.7, 6.1, 2.7, 6.5, 2.8, 6.9, 2.8,
      7.2, 2.9, 7.6, 3.1, 8.3, 3.4, 12.4, 5.1, 16.4, 6.9, 20.5, 8.6, 24.6, 10.4, 28.7, 12.1, 32.8, 13.9, 36.9,
      15.6, 41.0, 17.4, 44.4, 18.8, 44.8, 19.0, 45.1, 19.1, 45.4, 19.3, 45.6, 19.6, 45.8, 20.0, 45.8, 20.3,
      45.8, 20.7, 45.7, 21.1, 45.4, 21.4, 45.2, 21.6, 44.8, 21.8, 44.5, 21.9, 43.8, 22.1, 39.5, 23.4, 35.2,
      24.6, 31.0, 25.9, 28.1, 26.8, 27.8, 26.9, 27.4, 27.0, 27.2, 27.3, 27.0, 27.6, 26.8, 27.9, 26.7, 28.3,
      25.7, 31.9, 24.4, 36.1, 23.1, 40.4, 21.9, 44.3, 21.8, 44.7, 21.7, 45.0, 21.5, 45.3, 21.2, 45.6, 20.9,
      45.7, 20.5, 45.8, 20.2, 45.8, 19.8, 45.7, 19.5, 45.5, 19.2, 45.3, 19.0, 45.0, 18.9, 44.6, 18.7, 44.3,
      17.0, 40.2, 15.2, 36.1, 13.5, 32.0, 11.7, 27.9, 10.0, 23.8, 8.2, 19.7, 6.5, 15.6, 4.7, 11.5, 3.1, 7.7,
    ],
    [
      29.5, 30.6, 29.8, 30.0, 30.3, 29.6, 30.9, 29.4, 31.6, 29.2, 36.7, 27.7, 44.3, 25.4, 51.9, 23.1, 52.5,
      22.9, 53.2, 22.7, 53.8, 22.8, 54.5, 23.1, 59.3, 25.2, 66.7, 28.3, 74.0, 31.4, 81.3, 34.5, 88.6, 37.7,
      96.0, 40.8, 96.6, 41.0, 97.2, 41.3, 97.7, 41.7, 98.2, 42.1, 98.6, 42.7, 98.9, 43.3, 99.0, 43.9, 99.0,
      44.6, 98.9, 45.2, 98.7, 45.9, 98.3, 46.4, 97.8, 46.9, 97.3, 47.3, 96.7, 47.5, 96.0, 47.7, 90.3, 49.4,
      82.7, 51.7, 75.1, 54.0, 67.4, 56.3, 61.1, 58.2, 60.5, 58.4, 59.8, 58.7, 59.3, 59.1, 58.9, 59.6, 58.5,
      60.2, 58.3, 60.8, 58.1, 61.4, 56.8, 65.9, 54.5, 73.5, 52.2, 81.1, 49.9, 88.7, 47.8, 95.7, 47.6, 96.4,
      47.4, 97.0, 47.1, 97.6, 46.6, 98.1, 46.1, 98.5, 45.5, 98.8, 44.9, 99.0, 44.2, 99.0, 43.6, 98.9, 43.0,
      98.7, 42.4, 98.4, 41.9, 98.0, 41.5, 97.5, 41.2, 96.9, 40.9, 96.3, 38.3, 90.2, 35.2, 82.8, 32.1, 75.5,
      28.9, 68.2, 25.8, 60.9, 23.2, 54.8, 22.9, 54.1, 22.8, 53.5, 22.8, 52.9, 23.0, 52.2, 24.9, 45.9, 27.2,
      38.2, 29.3, 31.3,
    ],
  ],
  HEARTS = [
    [20.5, 19.0],
    [44.5, 44.0],
  ];
// Turns an outline into a solid with rounded edges.
function solid(flat, heart, depth, round) {
  const k = 0.0325,
    P = [];
  for (let i = 0; i < flat.length; i += 2) P.push([(flat[i] - 52) * k, (50 - flat[i + 1]) * k]);
  let area = 0;
  P.forEach((p, i) => {
    const q = P[(i + 1) % P.length];
    area += p[0] * q[1] - q[0] * p[1];
  });
  if (area < 0) P.reverse();
  const n = P.length,
    N = P.map((_, i) => {
      const a = P[(i + n - 1) % n],
        b = P[(i + 1) % n],
        d = [b[1] - a[1], a[0] - b[0]],
        l = Math.hypot(...d);
      return [d[0] / l, d[1] / l];
    });
  const verts = [],
    index = [],
    rings = [],
    S = 7;
  for (let e = 0; e < 2; e++)
    for (let j = 0; j <= S; j++) {
      const a = ((e ? j : j - S) / S) * (Math.PI / 2);
      rings.push([Math.cos(a), Math.sin(a), e ? depth / 2 - round : round - depth / 2]);
    }
  for (const [c, s, z] of rings)
    for (let i = 0; i < n; i++)
      verts.push(
        P[i][0] - N[i][0] * round * (1 - c),
        P[i][1] - N[i][1] * round * (1 - c),
        z + s * round,
        N[i][0] * c,
        N[i][1] * c,
        s,
      );
  for (let r = 0; r < rings.length - 1; r++)
    for (let i = 0; i < n; i++) {
      const a = r * n + i,
        b = r * n + ((i + 1) % n);
      index.push(a, b, a + n, b, b + n, a + n);
    }
  // flat faces, fanned from a point that sees every edge
  const mid = [(heart[0] - 52) * k, (50 - heart[1]) * k];
  for (const s of [-1, 1]) {
    const at = verts.length / 6;
    verts.push(mid[0], mid[1], (s * depth) / 2, 0, 0, s);
    P.forEach((p, i) => {
      verts.push(p[0] - N[i][0] * round, p[1] - N[i][1] * round, (s * depth) / 2, 0, 0, s);
      index.push(at, at + 1 + i, at + 1 + ((i + 1) % n));
    });
  }
  return { verts: new Float32Array(verts), index: new Uint16Array(index) };
}
// rotation about x, then y, then z
function turn([x, y, z]) {
  const a = Math.cos(x),
    b = Math.sin(x),
    c = Math.cos(y),
    d = Math.sin(y),
    e = Math.cos(z),
    f = Math.sin(z);
  return [
    c * e,
    c * f,
    -d,
    b * d * e - a * f,
    b * d * f + a * e,
    b * c,
    a * d * e + b * f,
    a * d * f - b * e,
    a * c,
  ];
}
/**
 * Draws the ink into a canvas. Options:
 * seed picks the folds; frame is the element that holds the still picture, which the drawing lines up with;
 * push moves the folds; mark adds the cursor;
 * dark() says which theme to show; reduced motion draws one frame and stops;
 * onReady and onLost say when to swap the picture for the drawing and back.
 * Returns { wake, stop }, or null when WebGL 2 isn't available.
 */
function startInk(
  canvas,
  {
    seed = 0,
    frame = canvas,
    push = [0, 0, 0],
    mark = false,
    dark = () => document.documentElement.classList.contains('dark'),
    onReady = () => {},
    onLost = () => {},
  } = {},
) {
  const gl = canvas.getContext('webgl2', { alpha: true, antialias: true, premultipliedAlpha: true });
  if (!gl) return null;
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  const program = (vs, fs) => {
    const p = gl.createProgram();
    for (const [type, src] of [
      [gl.VERTEX_SHADER, vs],
      [gl.FRAGMENT_SHADER, fs],
    ]) {
      const s = gl.createShader(type);
      gl.shaderSource(s, src);
      gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return null;
    const u = {};
    for (let i = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i--;) {
      const n = gl.getActiveUniform(p, i).name.replace('[0]', '');
      u[n] = gl.getUniformLocation(p, n);
    }
    return { p, u };
  };
  const mesh = (prog, data, index, parts) => {
    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, index, gl.STATIC_DRAW);
    const stride = parts.reduce((t, [, c]) => t + c * 4, 0);
    let at = 0;
    for (const [name, count] of parts) {
      const l = gl.getAttribLocation(prog.p, name);
      gl.enableVertexAttribArray(l);
      gl.vertexAttribPointer(l, count, gl.FLOAT, false, stride, at);
      at += count * 4;
    }
    return {
      vao,
      count: index.length,
      type: index instanceof Uint32Array ? gl.UNSIGNED_INT : gl.UNSIGNED_SHORT,
    };
  };
  const show = (m) => {
    gl.bindVertexArray(m.vao);
    gl.drawElements(gl.TRIANGLES, m.count, m.type, 0);
  };
  const ink = program(VERT, FRAG),
    body = mark && program(MARK_VERT, MARK_FRAG);
  if (!ink || (mark && !body)) return null;
  const NU = 380,
    NV = 72,
    grid = new Float32Array(NU * NV * 2),
    index = new Uint32Array((NU - 1) * (NV - 1) * 6);
  for (let i = 0, k = 0; i < NU; i++)
    for (let j = 0; j < NV; j++) {
      grid[k++] = i / (NU - 1);
      grid[k++] = j / (NV - 1);
    }
  for (let i = 0, k = 0; i < NU - 1; i++)
    for (let j = 0; j < NV - 1; j++) {
      const a = i * NV + j;
      for (const v of [a, a + 1, a + NV, a + 1, a + NV + 1, a + NV]) index[k++] = v;
    }
  const cloth = mesh(ink, grid, index, [['a', 2]]);
  const solids = mark
    ? OUTLINES.map((o, i) => {
        const s = solid(o, HEARTS[i], 0.41, 0.066);
        return mesh(body, s.verts, s.index, [
          ['a', 3],
          ['n', 3],
        ]);
      })
    : [];
  const paint = mark
    ? [
        ['#3f57f0', '#4a60ff'],
        ['#15172a', '#eef0fb'],
      ].map((p) => p.map(lin))
    : [];
  const sheets = SHEETS.map((s) => ({
    ...s,
    light: new Float32Array(s.light.split(' ').flatMap(lin)),
    dark: new Float32Array(s.dark.split(' ').flatMap(lin)),
  }));
  gl.enable(gl.DEPTH_TEST);
  gl.clearColor(0, 0, 0, 0);
  const eye = mark ? [0, -3.4, 12] : [0, -3.2, 13],
    look = mark ? [0, -0.1, 0.2] : [0, -0.1, 0],
    lens = mark ? 2.5556 : 2.3333,
    far = Math.hypot(eye[1] - look[1], eye[2] - look[2]);
  const rest = [-0.24, 0.35, 0.07];
  // each spring holds a position and a speed; the tip follows the body, so it always arrives a little later
  const spring = (at) => ({ at: [...at], v: at.map(() => 0) });
  const bodyTurn = spring(rest),
    tipTurn = spring(rest),
    bodyAt = spring([0, 0.13, 0.6]),
    tipAt = spring([0, 0.13, 0.6]);
  const pull = (s, to, k, c, dt) => {
    for (let i = 0; i < 3; i++) {
      s.v[i] += (k * (to[i] - s.at[i]) - c * s.v[i]) * dt;
      s.at[i] += s.v[i] * dt;
    }
  };
  let raf = 0,
    last = 0,
    clock = 0,
    night = dark() ? 1 : 0,
    seen = false,
    ready = false,
    lost = false,
    held = null,
    near = 0;
  const aim = [0, 0, 0],
    mouse = [0, 0, 0],
    point = [0, 0];
  let fx = lens,
    y = 0;
  const measure = () => {
    const c = canvas.getBoundingClientRect(),
      f = frame.getBoundingClientRect();
    if (!c.width || !f.width) return;
    fx = (lens * f.width) / c.width;
    y = 1 - (2 * (f.top + f.height / 2 - c.top)) / c.height;
  };
  const move3d = (dt) => {
    const t = clock,
      full = Math.PI * 2;
    if (held) {
      bodyTurn.v[1] = held.vx;
      bodyTurn.v[0] = held.vy;
      bodyTurn.at[1] += held.vx * dt;
      bodyTurn.at[0] += held.vy * dt;
      held.vx *= 0.82;
      held.vy *= 0.82;
    } else {
      const px = point[0] * near,
        py = point[1] * near,
        lap = (i) => Math.round((bodyTurn.at[i] - rest[i]) / full) * full;
      pull(
        bodyTurn,
        [
          rest[0] - py * 0.5 + Math.sin(t * 0.9) * 0.05 + lap(0),
          rest[1] + px * 0.52 + Math.sin(t * 0.7) * 0.1 + lap(1),
          rest[2] - px * 0.16 + Math.sin(t * 0.55) * 0.035,
        ],
        30,
        5.2,
        dt,
      );
    }
    pull(
      bodyAt,
      [point[0] * near * 0.42, 0.13 + point[1] * near * 0.14 + Math.sin(t * 0.8) * 0.07, held ? 0.25 : 0.6],
      26,
      6,
      dt,
    );
    pull(tipTurn, bodyTurn.at, 62, 7.5, dt);
    pull(tipAt, bodyAt.at, 70, 8, dt);
  };
  const draw = () => {
    const w = canvas.clientWidth,
      h = canvas.clientHeight;
    if (!w || !h) return false;
    const dpr = Math.min(window.devicePixelRatio || 1, mark ? 2 : 1.5),
      W = Math.round(w * dpr),
      H = Math.round(h * dpr);
    if (canvas.width !== W || canvas.height !== H) {
      canvas.width = W;
      canvas.height = H;
    }
    gl.viewport(0, 0, W, H);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const view = matrix(eye, look, fx, w / h);
    const common = ({ p, u }) => {
      gl.useProgram(p);
      gl.uniformMatrix4fv(u.view, false, view);
      gl.uniform2f(u.shift, 0, y);
      gl.uniform1f(u.time, clock);
      gl.uniform1f(u.night, night);
      gl.uniform3fv(u.eye, eye);
    };
    common(ink);
    gl.uniform3fv(ink.u.mouse, mouse);
    gl.uniform4f(ink.u.shade, bodyAt.at[0] + 0.35, bodyAt.at[1] - 0.55 + push[1], 0.42, mark ? 0.42 : 0);
    for (const s of sheets) {
      gl.uniform4f(ink.u.sheet, s.at[0] + push[0], s.at[1] + push[1], s.at[2] + push[2], s.seed + seed);
      gl.uniform2f(ink.u.shape, ...s.shape);
      gl.uniform3fv(ink.u.light, s.light);
      gl.uniform3fv(ink.u.dark, s.dark);
      show(cloth);
    }
    if (mark) {
      common(body);
      solids.forEach((m, i) => {
        const r = turn((i ? bodyTurn : tipTurn).at);
        gl.uniformMatrix3fv(body.u.rot, false, r);
        gl.uniform3fv(body.u.at, (i ? bodyAt : tipAt).at);
        gl.uniform3fv(body.u.day, paint[i][0]);
        gl.uniform3fv(body.u.dusk, paint[i][1]);
        show(m);
      });
    }
    if (!ready) {
      ready = true;
      onReady();
    }
    return true;
  };
  const tick = (now) => {
    raf = 0;
    if (!seen || lost) return;
    if (now - last >= (mark ? 12 : 30)) {
      const dt = Math.min((now - last) / 1000, 0.05);
      last = now;
      if (!motion.matches) {
        clock += dt * 0.8;
        if (mark) for (let i = 0; i < 4; i++) move3d(dt / 4);
      }
      const to = dark() ? 1 : 0;
      night = motion.matches ? to : night + (to - night) * Math.min(1, dt * 5);
      if (Math.abs(to - night) < 0.004) night = to;
      for (let i = 0; i < 3; i++) mouse[i] += (aim[i] - mouse[i]) * Math.min(1, dt * 2.2);
      if (draw() && motion.matches) return;
    }
    raf = requestAnimationFrame(tick);
  };
  const wake = () => {
    if (!raf) {
      last = Math.min(last, performance.now() - 40);
      raf = requestAnimationFrame(tick);
    }
  };
  const move = (e) => {
    if (motion.matches || !seen || lost) return;
    const b = canvas.getBoundingClientRect(),
      nx = ((e.clientX - b.left) / b.width) * 2 - 1,
      ny = 1 - ((e.clientY - b.top) / b.height) * 2;
    if (held) {
      const d = Math.max(8, e.timeStamp - held.t) / 1000;
      held.vx = Math.max(-16, Math.min(16, ((e.clientX - held.x) / d) * 0.011));
      held.vy = Math.max(-16, Math.min(16, ((e.clientY - held.y) / d) * 0.011));
      held.x = e.clientX;
      held.y = e.clientY;
      held.t = e.timeStamp;
    }
    if (e.pointerType === 'touch') return;
    aim[0] = (nx / fx) * far;
    aim[1] = ((ny - y) / (fx * (b.width / b.height))) * far;
    aim[2] = Math.abs(ny) < 1.2 ? 1 : 0;
    point[0] = Math.max(-1, Math.min(1, nx));
    point[1] = Math.max(-1, Math.min(1, ny - y));
    near = Math.abs(ny) < 2.4 ? 1 : 0;
  };
  const grab = (e) => {
    if (motion.matches || lost) return;
    held = { x: e.clientX, y: e.clientY, t: e.timeStamp, vx: 0, vy: 0 };
    if (e.pointerType !== 'touch') canvas.setPointerCapture(e.pointerId);
    canvas.classList.add('dragging');
  };
  const drop = () => {
    held = null;
    canvas.classList.remove('dragging');
  };
  const sight = new IntersectionObserver(([e]) => {
    seen = e.isIntersecting;
    if (seen) wake();
  });
  sight.observe(canvas);
  const size = new ResizeObserver(() => {
    measure();
    wake();
  });
  size.observe(canvas);
  size.observe(frame);
  measure();
  const gone = (e) => {
    e.preventDefault();
    lost = true;
    drop();
    onLost();
  };
  window.addEventListener('pointermove', move, { passive: true });
  canvas.addEventListener('webglcontextlost', gone);
  if (mark) {
    canvas.addEventListener('pointerdown', grab);
    window.addEventListener('pointerup', drop);
    window.addEventListener('pointercancel', drop);
  }
  const theme = new MutationObserver(() => {
    if (motion.matches) wake();
  });
  theme.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
  const changeMotion = () => {
    drop();
    wake();
  };
  motion.addEventListener('change', changeMotion);
  return {
    wake,
    stop() {
      theme.disconnect();
      motion.removeEventListener('change', changeMotion);
      canvas.removeEventListener('pointerdown', grab);
      cancelAnimationFrame(raf);
      raf = 0;
      seen = false;
      sight.disconnect();
      size.disconnect();
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', drop);
      window.removeEventListener('pointercancel', drop);
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    },
  };
}

export { startInk };
