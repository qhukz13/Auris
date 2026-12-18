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
    const assert = require("node:assert/strict");
    await page.addInitScript(() => {
      const tracks = Array.from({ length: 50 }, (_, i) => ({
        videoId: String(i).padStart(11, "0"),
        title: "Track " + i,
        artists: [{ name: "Artist" }],
        durationSecs: 135,
      }));
      const items = [
        "Liked Music",
        "New Episodes",
        "2026 Recap",
        "Discover Mix",
        "Replay Mix",
        "Archive Mix",
        "Episodes for Later",
        "Daybreak",
        "Orbital",
        "Midnight",
      ].map((title, i) => ({ kind: "playlist", title, subtitle: "Playlist", browseId: "VL" + i }));
      window.calls = [];
      let downloads = [];
      window.__TAURI_INTERNALS__ = {
        transformCallback: (f) => (window.fns ??= []).push(f),
        invoke: async (cmd, args) => {
          if (args?.event === "queue")
            window.advance = (current) =>
              window.fns[args.handler - 1]({ payload: { tracks, current, version: current + 1 } });
          if (cmd === "get_snapshot")
            return {
              player: { track: tracks[1], status: "paused", volume: 0.7, position: 0 },
              queue: { tracks, current: 1, version: 2 },
              session: { status: "signedIn" },
            };
          if (cmd === "download_track") {
            downloads = [args.track];
            return;
          }
          if (cmd === "downloads") return downloads;
          if (cmd === "remove_download") {
            downloads = [];
            return;
          }
          if (cmd === "play_tracks") {
            window.local = args;
            return;
          }
          if (cmd === "library") return { sections: [{ items, layout: "grid" }] };
          if (cmd === "search")
            return {
              sections: [
                {
                  items: [
                    { ...tracks[0], kind: "song" },
                    { title: "Artist", browseId: "UC000", kind: "artist" },
                  ],
                },
              ],
            };
          if (["enqueue", "queue_jump", "play"].includes(cmd)) window.calls.push([cmd, args]);
        },
      };
    });
    await page.setViewportSize({ width: 1366, height: 768 });
    await page.goto("http://localhost/index.html#/library/playlists");
    await page.locator(".card-art .illustrated").first().waitFor();
    assert.equal(await page.locator(".queue-item").count(), 50);
    await page.evaluate(() => advance(2));
    assert.equal(await page.locator(".queue-item[aria-current] strong").innerText(), "Track 2");
    await page.locator(".queue-item .plain").first().click();
    const search = page.getByLabel("Search music", { exact: true });
    await search.fill("track");
    await page.locator(".preview-track").waitFor();
    assert.equal(await page.locator(".music-preview .queue-actions").count(), 1);
    await page.locator(".preview-track [title='Play next']").click();
    await page.locator(".preview-track [title='Add to queue']").click();
    const calls = await page.evaluate(() => window.calls);
    assert.deepEqual(
      calls.map(([cmd, args]) => [cmd, args.index ?? args.next]),
      [
        ["queue_jump", 0],
        ["enqueue", true],
        ["enqueue", false],
      ],
    );
    await search.press("Escape");
    if (process.env.PREVIEW) await page.screenshot({ path: process.env.PREVIEW });
    await page.evaluate(() => (location.hash = "/queue"));
    await page.locator(".queue-page").waitFor();
    assert.equal(await page.locator(".queue-page .played").count(), 2);
    page.on("dialog", (dialog) => dialog.accept());
    await page.locator(".queue-page .queue-item").first().click({ button: "right" });
    await page.getByText("Download for offline listening", { exact: true }).click();
    await page.getByText("Saved to Downloads", { exact: false }).waitFor();
    await page.evaluate(() => (location.hash = "/library/downloads"));
    await page.locator("main .row").first().click();
    assert.equal(await page.evaluate(() => window.local.tracks[0].title), "Track 0");
    await page.locator("main .row").first().click({ button: "right" });
    await page.getByText("Remove download", { exact: true }).click();
    await page.getByText("Your saved music will appear here.", { exact: false }).waitFor();
    console.log("Queue, search, playlist covers and offline library passed");
  } finally {
    await b.close();
  }
})().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
