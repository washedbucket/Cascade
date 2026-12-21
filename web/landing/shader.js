// Draws the animated nebula behind the top of the project page on the `#fx` canvas with WebGL 1.
//
// One full-screen triangle runs a fragment shader: two layers of value noise warp a third, coloured between violet and
// blue. The centre column stays clear so the headline reads, and a sparse field of twinkling points is added on top. The
// canvas renders at half resolution, stops while scrolled out of view, and draws a single still frame when the visitor
// asks for reduced motion. Without WebGL the page keeps its plain grid background.

(() => {
  const canvas = document.getElementById("fx");
  const gl = canvas && canvas.getContext("webgl", { antialias: false, premultipliedAlpha: false });
  if (!gl) return;
  const vertex = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";
  const fragment = `precision mediump float;uniform vec2 r;uniform float t;
float h(vec2 p){return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
float fbm(vec2 p){float v=0.,a=.5;for(int i=0;i<5;i++){v+=a*n(p);p=p*2.03+7.1;a*=.5;}return v;}
void main(){vec2 u=gl_FragCoord.xy/r,p=(gl_FragCoord.xy-.5*r)/r.y;
vec2 q=vec2(fbm(p*1.6+t*.05),fbm(p*1.6-t*.04+3.));float f=fbm(p*2.+q*2.2);
vec3 c=mix(vec3(.49,.36,1.),vec3(.23,.51,.96),q.x)*smoothstep(.3,.75,f);
float side=smoothstep(.12,.55,abs(u.x-.5));
float star=step(.9985,h(floor(gl_FragCoord.xy/2.)))*(.5+.5*sin(t*2.+h(gl_FragCoord.xy)*30.));
vec3 base=vec3(.047);gl_FragColor=vec4(base+c*side*1.1+star*.35,max(side*smoothstep(.3,.75,f),star));}`;
  const compile = (type, source) => {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    return shader;
  };
  const program = gl.createProgram();
  gl.attachShader(program, compile(gl.VERTEX_SHADER, vertex));
  gl.attachShader(program, compile(gl.FRAGMENT_SHADER, fragment));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const position = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(position);
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
  const resolution = gl.getUniformLocation(program, "r");
  const time = gl.getUniformLocation(program, "t");
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let visible = true;
  let frame = 0;
  const draw = (now) => {
    const width = canvas.clientWidth >> 1;
    const height = canvas.clientHeight >> 1;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      gl.viewport(0, 0, width, height);
    }
    gl.uniform2f(resolution, width, height);
    gl.uniform1f(time, now / 1000);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    frame = visible && !still ? requestAnimationFrame(draw) : 0;
  };
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible && !frame) frame = requestAnimationFrame(draw);
  }).observe(canvas);
})();
