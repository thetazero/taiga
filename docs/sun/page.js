// The page: two views drawn by following rays, and charts of when there's sun.
const $ = id => document.getElementById(id);
const COLORS = ["#f4c95d", "#7d6a9c", "#3d5878", "#090d14"];
const PLACES = [["The start", 0, 0], ["Other side of the world", 16000, 0], ["Top ring, frozen north", 0, -8000],
  ["Inside, facing the hole", 0, 16000], ["Bottom ring, southern ocean", 0, 8000]];

// Times are in days, by the clock at the start.
const state = { x: 0, z: 0, time: 2 + 10 / 24, playing: false, yaw: 0, pitch: 0.45, far: 4.6, side: 180, up: 22 };
for (const [key, value] of new URLSearchParams(location.hash.slice(1))) {
  if (key === "day") state.time = +value + mod(state.time, 1);
  else if (key === "hour") state.time = Math.floor(state.time) + value / 24;
  else if (key === "tilt" || key === "distance") settings[key] = +value;
  else if (key === "spin") $("spin").checked = value !== "0";
  else if (typeof state[key] === "number") state[key] = +value;
}

const SHADER = `#version 300 es
precision highp float;
uniform vec2 size; uniform vec3 eye, right, above, ahead, sun, marker, markerUp; uniform float wide; uniform bool onGround;
uniform sampler2D map;
out vec4 color;
const float RING = 1.0, TUBE = 0.45, TAU = 6.2831853;
float altitude(vec3 p) { return length(vec2(length(p.xz) - RING, p.y)) - TUBE; }
vec3 normalAt(vec3 p) { vec3 o = normalize(vec3(p.x, 0, p.z)); return normalize(p - o * RING); }
float hit(vec3 from, vec3 way) {
  // All of it is in a ball, so skip to that.
  float b = dot(from, way), c = dot(from, from) - 2.2, d = b * b - c;
  if (d < 0.0) return -1.0;
  float end = -b + sqrt(d), t = max(0.0, -b - sqrt(d));
  for (int i = 0; i < 220 && t < end; i++) {
    float far = altitude(from + way * t);
    if (far < 0.00004 * (1.0 + t)) return t;
    t += max(far, 0.00005);
  }
  return -1.0;
}
float lit(vec3 p, vec3 n, vec3 way) {
  float high = dot(n, way);
  if (high < -0.01) return 0.0;
  return hit(p + n * 0.0008, way) < 0.0 ? smoothstep(-0.01, 0.02, high) : 0.0;
}
float random(vec3 c) { return fract(sin(dot(c, vec3(12.99, 78.23, 37.72))) * 43758.5); }
vec3 stars(vec3 way) {
  vec3 p = way * 90.0, c = floor(p);
  if (random(c) < 0.985) return vec3(0);
  return vec3(0.85, 0.92, 1.0) * smoothstep(0.35, 0.0, length(p - c - 0.5)) * (0.3 + random(c + 7.0));
}
vec3 land(vec3 p, float t) {
  vec3 n = normalAt(p), way = normalize(sun - p);
  vec2 uv = vec2(atan(p.x, p.z) / TAU + 0.5, 0.5 - atan(p.y, length(p.xz) - RING) / TAU);
  vec3 ground = pow(textureLod(map, uv, onGround && t < 0.15 ? 2.0 : 0.7).rgb, vec3(2.2));
  float day = smoothstep(-0.15, 0.3, dot(n, way)), sunny = lit(p, n, way);
  return ground * (vec3(1.5, 1.35, 1.1) * sunny * (0.12 + max(dot(n, way), 0.0)) + vec3(0.05, 0.08, 0.14) * (0.12 + day * (0.4 + 0.6 * sunny)));
}
// How close a ray passes to the line from the marker to the sun, and how far along each that is.
vec3 beam(vec3 way) {
  vec3 line = normalize(sun - marker), off = eye - marker;
  float a = dot(way, line), d = dot(way, off), e = dot(line, off), k = max(1.0 - a * a, 1e-5);
  float t = (a * e - d) / k, s = (e - a * d) / k;
  return vec3(length(off + way * t - line * s), t, s);
}
void main() {
  vec2 at = (gl_FragCoord.xy * 2.0 - size) / size.y;
  vec3 way = normalize(ahead + (right * at.x + above * at.y) * wide);
  float t = hit(eye, way);
  vec3 toSun = normalize(sun - eye);
  float off = acos(clamp(dot(way, toSun), -1.0, 1.0)), big = max(0.22 / length(sun - eye), 0.011);
  vec3 disc = vec3(8, 6.6, 4.2) * smoothstep(big, big * 0.85, off);
  vec3 light;
  if (onGround) {
    vec3 up = markerUp;
    float high = dot(up, toSun), sunny = lit(marker, up, toSun);
    float day = smoothstep(-0.13, 0.22, high) * mix(0.3, 1.0, max(sunny, smoothstep(0.02, -0.02, high)));
    float level = max(dot(way, up), 0.0);
    vec3 sky = mix(vec3(0.4, 0.55, 0.72), vec3(0.07, 0.19, 0.48), pow(level, 0.55)) * day;
    float dusk = smoothstep(-0.16, -0.01, high) * smoothstep(0.3, 0.03, high);
    sky += vec3(0.95, 0.32, 0.07) * dusk * pow(1.0 - level, 5.0) * pow(0.5 + 0.5 * dot(way, toSun), 3.0);
    sky += vec3(0.5, 0.42, 0.3) * sunny * exp(-off * 9.0);
    sky += vec3(0.0025, 0.004, 0.009);
    if (t < 0.0) light = sky + (stars(way) * (1.0 - smoothstep(0.0, 0.25, day)) + disc) * smoothstep(-0.01, 0.02, level);
    else {
      vec3 seen = land(eye + way * t, t);
      // The far side of the world is behind the same air as the sky, and the ground close by is not.
      float air = t < 0.2 ? 0.55 * (1.0 - exp(-t * 14.0)) : 1.0;
      light = t < 0.2 ? mix(seen, sky, air) : seen * 0.85 + sky;
    }
  } else {
    light = t < 0.0 ? stars(way) + disc + vec3(0.9, 0.6, 0.3) * exp(-off / big * 0.7) * 0.5 : land(eye + way * t, t);
    // A little air along the edge.
    if (t > 0.0) { vec3 p = eye + way * t, n = normalAt(p); light += vec3(0.1, 0.22, 0.45) * pow(1.0 - max(dot(n, -way), 0.0), 4.0) * smoothstep(-0.1, 0.4, dot(n, normalize(sun - p))); }
    float deep = t < 0.0 ? 1e5 : t;
    vec3 line = beam(way);
    bool open = lit(marker, markerUp, normalize(sun - marker)) > 0.0;
    float dash = open ? 1.0 : step(0.5, fract(line.z * 12.0));
    if (line.z > 0.0 && line.y > 0.0 && line.y < deep && line.z < length(sun - marker))
      light = mix(light, open ? vec3(1.0, 0.62, 0.15) : vec3(0.25, 0.22, 0.5), dash * smoothstep(0.0028, 0.0014, line.x / line.y * 1.0) * exp(-line.z * 0.35));
    vec3 to = marker + markerUp * 0.012 - eye; float m = dot(to, way);
    float around = length(to - way * m);
    if (m < deep + 0.02) light = mix(light, around < 0.018 ? vec3(1.0, 0.15, 0.07) : vec3(1), smoothstep(0.027, 0.024, around));
  }
  light = 1.0 - exp(-light * 1.9);
  color = vec4(pow(light, vec3(1.0 / 2.2)), 1);
}`;

const picture = new Image();

function view(canvas) {
  const gl = canvas.getContext("webgl2", { preserveDrawingBuffer: true });
  if (!gl) { canvas.replaceWith("This needs WebGL 2."); throw new Error("no WebGL 2"); }
  const program = gl.createProgram();
  const shader = (type, source) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, source); gl.compileShader(s); gl.attachShader(program, s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
  };
  shader(gl.VERTEX_SHADER, "#version 300 es\nvoid main() { gl_Position = vec4(vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4.0 - 1.0, 0, 1); }");
  shader(gl.FRAGMENT_SHADER, SHADER);
  gl.linkProgram(program); gl.useProgram(program);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, picture);
  gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  return uniforms => {
    fit(canvas);
    gl.viewport(0, 0, canvas.width, canvas.height);
    for (const [name, value] of Object.entries({ size: [canvas.width, canvas.height], ...uniforms })) {
      const at = gl.getUniformLocation(program, name);
      if (Array.isArray(value)) gl[`uniform${value.length}f`](at, ...value);
      else if (typeof value === "boolean") gl.uniform1i(at, value);
      else gl.uniform1f(at, value);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
}

function fit(canvas) {
  const scale = Math.min(devicePixelRatio, 1.5);
  const [w, h] = [Math.round(canvas.clientWidth * scale), Math.round(canvas.clientHeight * scale)];
  if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
  return scale;
}

const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
// How far around from the sun the one who looks starts, so that both day and night are seen.
const BESIDE = -0.75;
const SPACE_WIDE = Math.tan(0.3);

function spaceCamera() {
  // With the sun held still, the one who looks goes around with it, and the donut turns under both.
  const yaw = state.yaw + ($("spin").checked ? sunTurn(state.time) + BESIDE : 0);
  const back = [Math.sin(yaw) * Math.cos(state.pitch), Math.sin(state.pitch), Math.cos(yaw) * Math.cos(state.pitch)];
  const right = [Math.cos(yaw), 0, -Math.sin(yaw)];
  return { eye: back.map(v => v * state.far), ahead: back.map(v => -v), right, above: cross(back, right), wide: SPACE_WIDE };
}

function groundCamera(here) {
  const side = state.side / 360 * TAU, up = state.up / 360 * TAU;
  const level = add([0, 0, 0], here.east, Math.sin(side)), flat = add(level, here.south, -Math.cos(side));
  const ahead = add(flat.map(v => v * Math.cos(up)), here.up, Math.sin(up));
  const right = unit(cross(ahead, add(here.up.map(v => v * Math.cos(up)), flat, -Math.sin(up))));
  return { eye: add(here.at, here.up, 0.0012), ahead, right, above: cross(right, ahead), wide: Math.tan(0.75) };
}

const clock = time => { const m = Math.floor(mod(time, 1) * 1440 + 1e-6); return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`; };
const SIDES = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];
const sideName = degrees => SIDES[Math.round(mod(degrees, 360) / 45) % 8];
const atStart = () => Math.floor(state.time);

function strip(here, day, count) {
  return Array.from({ length: count }, (_, i) => sunFrom(here, day + (i + 0.5) / count));
}

function drawDay(here) {
  const canvas = $("day"), scale = fit(canvas), c = canvas.getContext("2d");
  c.setTransform(scale, 0, 0, scale, 0, 0);
  const [w, h] = [canvas.clientWidth, canvas.clientHeight], bottom = h - 20, y = high => bottom / 2 - high / 90 * (bottom / 2 - 6);
  c.clearRect(0, 0, w, h);
  const suns = strip(here, atStart(), 288);
  suns.forEach((sun, i) => { c.fillStyle = COLORS[stateOf(sun)]; c.globalAlpha = 0.5; const x = Math.floor(i / 288 * w); c.fillRect(x, 0, Math.floor((i + 1) / 288 * w) - x, bottom); });
  c.globalAlpha = 1;
  c.strokeStyle = "#ffffff55"; c.beginPath(); c.moveTo(0, y(0)); c.lineTo(w, y(0)); c.stroke();
  c.strokeStyle = "#fff"; c.lineWidth = 2; c.beginPath();
  suns.forEach((sun, i) => c.lineTo((i + 0.5) / 288 * w, y(sun.high))); c.stroke(); c.lineWidth = 1;
  c.font = "11px system-ui"; c.fillStyle = "#fff"; c.fillText("horizon", 6, y(0) - 4); c.fillText("90° up", 6, 14);
  hours(c, w, h);
  const now = mod(state.time, 1) * w;
  c.fillStyle = "#ff6b4a"; c.fillRect(now - 1, 0, 2, bottom);
  c.beginPath(); c.arc(now, y(sunFrom(here, state.time).high), 5, 0, TAU); c.fill();
}

function hours(c, w, h) {
  c.fillStyle = "#8b9aa6"; c.textAlign = "center";
  for (let hour = 3; hour < 24; hour += 3) c.fillText(`${hour}:00`, hour / 24 * w, h - 6);
  c.textAlign = "left";
}

// Working out a year takes a moment, so it's kept until something it depends on changes.
let year = {};
const LEFT = 44;
function drawYear(here) {
  const canvas = $("year"), key = [state.x, state.z, settings.tilt, settings.distance].join();
  const [columns, rows] = [96, 72];
  if (year.key !== key) {
    const states = [];
    for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++)
      states.push(stateOf(sunFrom(here, Math.floor(column / columns * YEAR) + (row + 0.5) / rows)));
    year = { key, states };
  }
  const scale = fit(canvas), c = canvas.getContext("2d");
  c.setTransform(scale, 0, 0, scale, 0, 0);
  const [w, h] = [canvas.clientWidth, canvas.clientHeight], bottom = h - 20, wide = w - LEFT;
  c.clearRect(0, 0, w, h);
  year.states.forEach((s, i) => { c.fillStyle = COLORS[s];
    c.fillRect(LEFT + (i % columns) / columns * wide, Math.floor(i / columns) / rows * bottom, wide / columns + 0.6, bottom / rows + 0.6); });
  c.font = "11px system-ui"; c.fillStyle = "#8b9aa6";
  for (const hour of [6, 12, 18]) c.fillText(`${hour}:00`, 6, hour / 24 * bottom + 4);
  for (let day = 0; day < YEAR; day += 4) c.fillText(`day ${day}`, LEFT + day / YEAR * wide + 2, h - 6);
  const x = LEFT + (mod(atStart(), YEAR) + 0.5) / YEAR * wide, y = mod(state.time, 1) * bottom;
  c.strokeStyle = "#ff6b4a"; c.lineWidth = 2; c.strokeRect(x - wide / YEAR / 2, 1, wide / YEAR, bottom - 2);
  c.fillStyle = "#ff6b4a"; c.beginPath(); c.arc(x, y, 5, 0, TAU); c.fill();
}

const rows = [["The point you picked"], ...PLACES].map(([name, x, z]) => {
  const row = document.createElement("button"), canvas = document.createElement("canvas");
  row.className = "row";
  const [label, sum] = [document.createElement("span"), document.createElement("span")];
  label.textContent = name; row.append(label, canvas, sum); $("rows").append(row);
  if (x !== undefined) row.onclick = () => { pick(x, z); turnTo(x, z); };
  return { canvas, sum, x, z };
});
function drawRows() {
  for (const row of rows) {
    const key = [row.x ?? state.x, row.z ?? state.z, atStart(), settings.tilt, settings.distance, row.canvas.clientWidth].join();
    if (row.key !== key) { row.key = key; row.states = strip(place(row.x ?? state.x, row.z ?? state.z), atStart(), 288).map(stateOf); }
    const scale = fit(row.canvas), c = row.canvas.getContext("2d");
    c.setTransform(scale, 0, 0, scale, 0, 0);
    const [w, h] = [row.canvas.clientWidth, row.canvas.clientHeight];
    row.states.forEach((s, i) => { c.fillStyle = COLORS[s]; c.fillRect(i / 288 * w, 0, w / 288 + 1, h); });
    c.fillStyle = "#ff6b4a"; c.fillRect(mod(state.time, 1) * w - 1, 0, 2, h);
    row.sum.textContent = `${(row.states.filter(s => s === LIT).length / 12).toFixed(1)} h of sun`;
  }
}

let drawSpace, drawGround, stale = true;
const redraw = () => { stale = true; };
function pick(x, z) { [state.x, state.z] = [Math.round(wrap(x)), Math.round(wrap(z))]; redraw(); }

// Turn to a place in the view from space. The inside is seen over the side that's across from it.
function turnTo(x, z) {
  const inside = Math.abs(z) > AROUND / 4, spun = $("spin").checked ? sunTurn(state.time) + BESIDE : 0;
  state.yaw = x / AROUND * TAU + (inside ? Math.PI : 0.4) - spun;
  state.pitch = inside ? 0.75 : z > 4000 ? -0.6 : 0.45;
}

function draw() {
  const here = place(state.x, state.z), sun = sunAt(state.time), seen = sunFrom(here, state.time);
  const shared = { sun, marker: here.at, markerUp: here.up };
  drawSpace({ ...shared, ...spaceCamera(), onGround: false });
  drawGround({ ...shared, ...groundCamera(here), onGround: true });
  $("where").textContent = `x ${state.x}, z ${state.z}, looking ${state.up > 70 ? "up" : sideName(state.side)}`;
  const what = ["", " but behind the donut", ", twilight", ", night"][stateOf(seen)];
  const high = Math.round(Math.abs(seen.high));
  // By the sun. On the inside, out is the other way, so it's highest half a day later.
  const inside = Math.abs(state.z) > AROUND / 4;
  $("now").textContent = `${clock(state.time)} at the start, ${clock(state.time + state.x / AROUND + (inside ? 0.5 : 0))} here. Sun ${high}° ${seen.high > 0 ? "up" : "down"}${what}`;
  drawDay(here); drawYear(here); drawRows();
  const day = mod(atStart(), YEAR);
  $("hour").value = mod(state.time, 1) * 24; $("hourText").textContent = clock(state.time);
  $("date").value = day; $("dateText").textContent = `day ${day}`;
  $("tilt").value = settings.tilt; $("tiltText").textContent = `${settings.tilt.toFixed(1)}°`;
  $("distance").value = Math.log10(settings.distance); $("distanceText").textContent = settings.distance.toFixed(settings.distance < 10 ? 1 : 0);
}

let last = 0;
function frame(now) {
  if (state.playing) { state.time = mod(state.time + Math.min(now - last, 100) / 1000 * $("speed").value, YEAR); redraw(); }
  last = now;
  if (stale) { stale = false; draw(); }
  requestAnimationFrame(frame);
}

$("play").onclick = () => { state.playing = !state.playing; $("play").textContent = state.playing ? "Pause" : "Play"; };
$("hour").oninput = e => { state.time = atStart() + Math.min(e.target.value / 24, 0.9999); redraw(); };
$("date").oninput = e => { state.time = +e.target.value + mod(state.time, 1); redraw(); };
$("tilt").oninput = e => { settings.tilt = +e.target.value; redraw(); };
$("distance").oninput = e => { settings.distance = 10 ** e.target.value; redraw(); };
$("spin").onchange = e => { state.yaw += (sunTurn(state.time) + BESIDE) * (e.target.checked ? -1 : 1); redraw(); };
for (const [id, side, up] of [["north", 0, 22], ["east", 90, 22], ["south", 180, 22], ["west", 270, 22], ["overhead", 90, 80]])
  $(id).onclick = () => { [state.side, state.up] = [side, up]; redraw(); };
$("toSun").onclick = () => { const sun = sunFrom(place(state.x, state.z), state.time); [state.side, state.up] = [sun.side, Math.max(-5, Math.min(88, sun.high))]; redraw(); };
addEventListener("resize", redraw);

// Calls back with how far the mouse was dragged, and with where it was clicked if it wasn't.
function mouse(canvas, drag, click) {
  let from, moved;
  canvas.onpointerdown = e => { canvas.setPointerCapture(e.pointerId); [from, moved] = [[e.offsetX, e.offsetY], 0]; };
  canvas.onpointermove = e => {
    if (!from) return;
    const by = [e.offsetX - from[0], e.offsetY - from[1]];
    moved += Math.hypot(...by); from = [e.offsetX, e.offsetY];
    if (moved > 4) { drag?.(...by); redraw(); }
  };
  canvas.onpointerup = e => { if (from && moved <= 4) click?.(e.offsetX / canvas.clientWidth, e.offsetY / canvas.clientHeight); from = null; };
  canvas.onpointercancel = () => { from = null; };
}
mouse($("space"), (x, y) => {
  state.yaw -= x * 0.006; state.pitch = Math.max(-1.5, Math.min(1.5, state.pitch + y * 0.006));
}, (x, y) => {
  const { eye, ahead, right, above, wide } = spaceCamera(), aspect = $("space").clientWidth / $("space").clientHeight;
  const way = unit(add(add(ahead, right, (x * 2 - 1) * aspect * wide), above, (1 - y * 2) * wide)), t = hit(eye, way);
  if (t < Infinity) { const p = onMap(add(eye, way, t)); pick(p.x, p.z); }
});
$("space").addEventListener("wheel", e => { e.preventDefault(); state.far = Math.max(2, Math.min(40, state.far * Math.exp(e.deltaY * 0.001))); redraw(); }, { passive: false });
mouse($("ground"), (x, y) => { state.side = mod(state.side - x * 0.15, 360); state.up = Math.max(-30, Math.min(90, state.up + y * 0.15)); });
mouse($("day"), null, x => { state.time = atStart() + Math.min(x, 0.9999); redraw(); });
mouse($("year"), null, (x, y) => {
  const { clientWidth: w, clientHeight: h } = $("year"), along = (x * w - LEFT) / (w - LEFT);
  if (along >= 0) { state.time = Math.min(Math.floor(along * YEAR), YEAR - 1) + Math.min(y * h / (h - 20), 0.9999); redraw(); }
});

picture.onload = () => { drawSpace = view($("space")); drawGround = view($("ground")); requestAnimationFrame(frame); };
picture.src = MAP;
