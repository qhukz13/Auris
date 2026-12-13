import assert from "node:assert/strict";
import { build } from "vite";
const out = await build({
  configFile: false,
  logLevel: "silent",
  build: {
    write: false,
    lib: { entry: "src/timeline.ts", formats: ["es"] },
  },
});
const { lrc, normalize, PlaybackClock, effective, interval, locate } = await import(
  "data:text/javascript;base64," + Buffer.from([out].flat()[0].output[0].code).toString("base64")
);

const fixture = lrc("[offset:+100]\n[0:02.5][00:01.25]x\r\n[00:02.500]y");
assert.deepEqual(
  fixture.lines.map((l) => l.start),
  [1.15, 2.4, 2.4],
);
assert.equal(normalize(fixture)[1].text, "x\ny");
assert.equal(lrc("[offset:-125]\n[01:00]x").lines[0].start, 60.125);
for (const invalid of ["[00:60]x", "[xx:01]a", "[00:01]"]) assert.throws(() => lrc(invalid));
assert.deepEqual(
  lrc("[00:01]<00:01>a <00:01.50>b").lines[0].words.map((w) => w.start),
  [1, 1.5],
);
const t = [12.89, 17.8, 18.69, 23.03];
assert.deepEqual(
  [0, 17.8, 23.031, 12.89, 12.88].map((p) => locate(t, p)),
  [-1, 1, 3, 0, -1],
);
assert.equal(interval(t, [17], 17).sounding, false);
assert.equal(interval(t, [18], 17.8).index, 1);
assert.equal(interval(t, [], 40).sounding, true);
assert.equal(locate(t, effective(17.8, 100)), 0);
assert.equal(locate(t, effective(17.71, -100)), 1);
const c = new PlaybackClock();
c.anchor("a", 17, "playing", 1, 30, 100);
assert.equal(c.position(870), 17.8);
c.anchor("a", 18, "paused", 2, 40, 1070);
assert.equal(c.position(5000), 18);
c.anchor("a", 18, "playing", 3, 0, 5100);
assert.equal(c.position(5300), 18.2);
c.anchor("a", 18.2, "buffering", 4, 0, 5300);
assert.equal(c.position(9000), 18.2);
c.anchor("b", 0, "playing", 5, 0, 9100);
assert.equal(c.anchor("a", 20, "playing", 4, 0, 9500), false);
assert.equal(c.anchor("a", 0, "paused", 0, 0, 9501), false);
assert.equal(c.position(9600), 0.5);
assert.equal(c.position(14000), 1.6);
console.log("Timeline assertions passed");
