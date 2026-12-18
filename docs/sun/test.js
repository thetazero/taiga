// node docs/sun/test.js
const assert = require("node:assert");
const s = require("./sky.js");
const near = (a, b, by) => assert(Math.abs(a - b) <= by, `${a} isn't ${b}`);

// Places and the map agree, and places are on the surface.
for (const [x, z] of [[0, 0], [5000, -7000], [-12000, 15000]]) {
  const here = s.place(x, z), back = s.onMap(here.at);
  near(s.altitude(here.at), 0, 1e-9); near(back.x, x, 1e-3); near(back.z, z, 1e-3);
}
const hours = (x, z, day) => {
  const here = s.place(x, z), count = [0, 0, 0, 0];
  for (let i = 0; i < 480; i++) count[s.stateOf(s.sunFrom(here, day + i / 480))] += 24 / 480;
  return count;
};
s.settings.distance = 1e5;
const [summer, winter, equinox] = [s.MIDWINTER - 12.5, s.MIDWINTER - 0.5, s.MIDWINTER + 5.5];
near(hours(0, 0, summer)[s.LIT], 12, 0.2);
near(hours(0, -8000, summer)[s.LIT], 24, 1e-6);
near(hours(0, -8000, winter)[s.LIT], 0, 1e-6);
near(hours(0, 8000, winter)[s.LIT], 24, 1e-6);
near(hours(0, -4000, summer)[s.LIT], 13.5, 0.3);
for (const day of [summer, winter, equinox]) near(hours(0, 16000, day)[s.LIT], 0, 1e-6);
// With more of a tilt, the sun shines in through the hole.
s.settings.tilt = 23.4;
near(hours(0, 16000, summer)[s.LIT], 7.8, 0.4);
near(hours(0, 16000, equinox)[s.LIT], 0, 1e-6);
// It rises in the east, is highest at 13:00, and it's night on the other side then.
const start = s.place(0, 0), morning = s.sunFrom(start, 20 + 8 / 24), noon = s.sunFrom(start, 20 + 13 / 24);
assert(morning.side > 45 && morning.side < 135 && noon.high > 80 && noon.high > morning.high);
assert(s.sunFrom(s.place(16000, 0), 20 + 13 / 24).high < -80);
console.log("ok");
