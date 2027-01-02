// Where the sun is in 3D, and what that means for a place on the donut. The ring is 1 wide (from the middle of the world
// to the middle of the tube) and nothing here knows about the page, so it can be tested and moved into the game.
//
// Everything is in the donut's own frame: it stays still, and the sun goes around it. Axes are as in `src/globe.rs`:
// +y is out of the top ring, and where the player starts is at +z.

const RING = 1, TUBE = 0.45, AROUND = 32000, TAU = Math.PI * 2;
const YEAR = 24;
// The game's: when the sun is highest at the start, and the middle of its winter.
const NOON = 13, MIDWINTER = 14.25;
const settings = { tilt: 11.4, distance: 30 };

const add = (a, b, k = 1) => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = a => { const l = Math.hypot(...a); return a.map(v => v / l); };
const mod = (a, b) => ((a % b) + b) % b;
const wrap = v => mod(v + AROUND / 2, AROUND) - AROUND / 2;

// The point in space of a place on the map, and which way is up, east and south there.
function place(x, z) {
  const a = x / AROUND * TAU, u = -z / AROUND * TAU;
  const out = [Math.sin(a), 0, Math.cos(a)];
  const up = [out[0] * Math.cos(u), Math.sin(u), out[2] * Math.cos(u)];
  const east = [Math.cos(a), 0, -Math.sin(a)];
  const south = [out[0] * Math.sin(u), -Math.cos(u), out[2] * Math.sin(u)];
  return { at: add(add([0, 0, 0], out, RING), up, TUBE), up, east, south };
}

// Where a point on the surface is on the map.
function onMap(p) {
  return { x: Math.atan2(p[0], p[2]) / TAU * AROUND, z: -Math.atan2(p[1], Math.hypot(p[0], p[2]) - RING) / TAU * AROUND };
}

const altitude = p => Math.hypot(Math.hypot(p[0], p[2]) - RING, p[1]) - TUBE;

// How far along a ray the donut is, or Infinity.
function hit(from, way, most = 100) {
  let t = 0;
  for (let i = 0; i < 300 && t < most; i++) {
    const p = add(from, way, t), far = altitude(p);
    if (far < 0.00005) return t;
    if (Math.hypot(...p) > 1.6 && dot(p, way) > 0) return Infinity;
    t += Math.max(far, 0.0002);
  }
  return Infinity;
}

// How far around the donut the sun is, in radians. `time` is in days.
const sunTurn = time => (NOON / 24 - time) * TAU;

// How far north of the equator it is, in radians: the donut's axis always leans the same way as it goes around the sun.
const sunNorth = time => -settings.tilt / 360 * TAU * Math.cos((time - MIDWINTER) / YEAR * TAU);

// Where the sun is in space.
function sunAt(time) {
  const a = sunTurn(time), n = sunNorth(time), d = settings.distance;
  return [Math.sin(a) * Math.cos(n) * d, Math.sin(n) * d, Math.cos(a) * Math.cos(n) * d];
}

// What the sun is like at a place: how high, in degrees, which way (0 is north, 90 east), and whether the donut hides it.
function sunFrom(here, time) {
  const way = unit(add(sunAt(time), here.at, -1));
  const high = Math.asin(Math.max(-1, Math.min(1, dot(way, here.up)))) / TAU * 360;
  const side = mod(Math.atan2(dot(way, here.east), -dot(way, here.south)) / TAU * 360, 360);
  const hidden = high > 0 && hit(add(here.at, here.up, 0.0005), way) < Infinity;
  return { high, side, hidden };
}

const LIT = 0, SHADED = 1, TWILIGHT = 2, NIGHT = 3;
function stateOf(sun) {
  if (sun.high > 0) return sun.hidden ? SHADED : LIT;
  return sun.high > -8 ? TWILIGHT : NIGHT;
}

if (typeof module !== "undefined")
  module.exports = { settings, place, onMap, hit, sunAt, sunFrom, stateOf, altitude, wrap, YEAR, MIDWINTER, AROUND, LIT, SHADED };
