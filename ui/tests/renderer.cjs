const { chromium } = require(process.env.PLAYWRIGHT_CORE || "playwright-core");
(async () => {
  const b = await chromium.launch({ executablePath: process.env.CHROMIUM });
  try {
    const page = await b.newPage();
    page.setDefaultTimeout(5000);
    page.on("pageerror", (err) => console.log("Error", err.message));
    await page.route("**/*", (r) => {
      let path = new URL(r.request().url()).pathname;
      if (!/^\/(index.html|assets\/[a-zA-Z0-9._-]+)$/.test(path)) return r.abort();
      return r.fulfill({ path: "dist" + path });
    });
    await page.addInitScript(() => {
      window.__TAURI_INTERNALS__ = {
        transformCallback: (f) => (window.fns ??= []).push(f),
        invoke: async (cmd, args) => {
          if (args?.event === "player-state")
            window.update = (t, status = "playing", videoId = "abcdefghijk") =>
              window.fns[args.handler - 1]({
                payload: { track: { videoId, title: "Test" }, position: t, status, volume: 0.5 },
              });
          if (cmd === "get_snapshot")
            return {
              player: {
                track: { videoId: "abcdefghijk", title: "Test" },
                position: 3,
                volume: 0.5,
                status: "paused",
              },
              queue: { tracks: [], current: null, version: 1 },
              session: { status: "signedIn" },
            };
          if (cmd === "lyrics" && args.videoId === "plainonly00") {
            (window.calls ??= []).push(args.provider);
            return args.provider === "LRCLIB" ? null : { lines: [{ start: null, text: "Static" }] };
          }
          if (cmd === "lyrics" && args.provider === "YouTube Music")
            return new Promise(
              (resolve) => (window.finish = () => resolve({ lines: [{ start: 0, text: "obsolete" }] })),
            );
          if (cmd === "lyrics")
            return {
              lines: [{ start: 0, text: "Other timing" }],
              alternative: [0, 12.89, 17.8, 18.69, 23.03, 24.96, 28.26].map((start, i) => ({
                start,
                text: "Cue " + i,
              })),
            };
          if (cmd === "seek") window.seek = args.seconds;
        },
      };
    });
    await page.goto("http://localhost/index.html#/now");

    await page.locator("[aria-current=true]").waitFor();
    const log = await page.evaluate(async () => {
      const records = [],
        active = () => document.querySelector("[aria-current=true]").innerText;
      let t = performance.now();
      const observer = new MutationObserver(() =>
        records.push([active(), Math.round(performance.now() - t)]),
      );
      observer.observe(document.querySelector(".verse"), {
        subtree: true,
        attributes: true,
        attributeFilter: ["aria-current"],
      });
      update(17);
      await new Promise((r) => setTimeout(r, 1000));
      update(18);
      await new Promise((r) => setTimeout(r, 950));
      update(22.5, "paused");
      await new Promise((r) => setTimeout(r, 700));
      if (active() !== "Cue 3") throw Error("Pause");
      update(12.9, "paused");
      if (active() !== "Cue 1") throw Error("Seek");
      observer.disconnect();
      return records;
    });
    console.log(log);
    if (
      !log.some(([l, t]) => l === "Cue 2" && Math.abs(t - 800) < 90) ||
      !log.some(([l, t]) => l === "Cue 3" && Math.abs(t - 1690) < 90)
    )
      throw Error("late cue");
    if (await page.locator(".lyrics select, .lyrics-modes, .timing, .lyrics input").count())
      throw Error("Player settings visible");
    const route = (path) => page.evaluate((p) => (location.hash = p), path);
    await route("/settings/lyrics");
    const select = page.getByLabel("Song source");
    await page.getByText("0 ms", { exact: true }).waitFor();
    if (
      (await page.getByLabel("Default source").inputValue()) !== "LRCLIB (LRC)" ||
      (await page.getByLabel("Default view").inputValue()) !== "Synced"
    )
      throw Error("Defaults");
    await select.selectOption("YouTube Music");
    await page.waitForFunction(() => window.finish);
    await select.selectOption("LRCLIB (LRC)");
    await page.evaluate(() => window.finish());
    await page.getByText("+100 ms", { exact: true }).click();
    await route("/now");
    if ((await page.locator("[aria-current=true]").innerText()) !== "Cue 0") throw Error("Later adjustment");
    await route("/settings/lyrics");
    await page.getByTitle("Reset timing").click();
    await page.getByLabel("Default view").selectOption("Lyrics focus");
    await route("/now");
    await page.locator(".stage.lyric-focus .line").nth(2).click();
    if ((await page.evaluate(() => window.seek)) !== 17.8) throw Error("Click to seek");
    await route("/settings/lyrics");
    await page
      .locator("input[type=file]")
      .setInputFiles({ name: "sample.lrc", mimeType: "text/plain", buffer: Buffer.from("[00:01]Local cue") });
    await page.getByText("Remove file").waitFor();
    await route("/now");
    await page.getByText("Local cue").waitFor();
    await page.evaluate(() => update(10, "playing", "plainonly00"));
    await page.getByText("Static").waitFor();
    if (
      (await page.locator("[aria-current=true]").count()) ||
      (await page.evaluate(() => window.calls)).join() !== "LRCLIB,YouTube Music"
    )
      throw Error("Untimed fallback");
  } finally {
    await b.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
