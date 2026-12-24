// Opens the pretend Google Meet call in a separate Google Chrome, at a Meet
// address. Everything the page asks for comes from this folder; nothing reaches
// Google. Writes what happens, and when, to <folder>/events.jsonl.
//   node pretend/meet.mjs <folder with line-N.wav>
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "@playwright/test";

const out = process.argv[2];
const here = import.meta.dirname;
const events = join(out, "events.jsonl");
const profile = mkdtempSync(join(tmpdir(), "notabo-pretend-"));
writeFileSync(events, "");
const note = (e) => appendFileSync(events, JSON.stringify(e) + "\n");

const context = await chromium.launchPersistentContext(profile, {
  channel: "chrome",
  headless: false,
  viewport: null,
  // Playwright turns sound off and pretends there's no screen reader support.
  ignoreDefaultArgs: ["--mute-audio"],
  args: ["--window-size=760,560", "--window-position=40,60", "--autoplay-policy=no-user-gesture-required"],
});
try {
  await context.grantPermissions(["microphone"], { origin: "https://meet.google.com" });
  await context.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.host !== "meet.google.com") return route.abort();
    if (url.pathname === "/pretend/call.json") return route.fulfill({ path: join(here, "call.json") });
    if (/^\/pretend\/line-\d+\.wav$/.test(url.pathname)) return route.fulfill({ path: join(out, url.pathname.slice(9)) });
    if (url.pathname === "/abc-defg-hij") return route.fulfill({ path: join(here, "meet.html") });
    return route.abort();
  });
  const page = context.pages()[0] ?? (await context.newPage());
  page.on("pageerror", (e) => note({ at: Date.now(), event: "error", who: String(e) }));
  const ended = new Promise((r) => context.exposeFunction("pretendLog", (e) => {
    note(e);
    if (e.event === "ended") r();
  }));
  // Chrome's main process is the one that isn't a helper.
  const pid = execFileSync("/bin/ps", ["-axwwo", "pid=,command="], { encoding: "utf8", maxBuffer: 1 << 26 })
    .split("\n")
    .find((l) => l.includes(`--user-data-dir=${profile}`) && !l.includes("--type=") && !l.includes("Helper"))
    ?.trim().split(" ")[0];
  note({ at: Date.now(), event: "open", who: pid });
  const { lobby, length } = JSON.parse(readFileSync(join(here, "call.json"), "utf8"));
  await page.goto("https://meet.google.com/abc-defg-hij");
  await Promise.race([ended, page.waitForTimeout((lobby + length + 30) * 1000)]);
  // Long enough to see that the call is over, but the browser still open.
  await page.waitForTimeout(3000);
} finally {
  await context.close();
  rmSync(profile, { recursive: true, force: true });
}
