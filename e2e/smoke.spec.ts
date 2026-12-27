import { expect, test, type Page } from "@playwright/test";

// Fail on any console error or unhandled exception in the page.
function watchErrors(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  return errors;
}

/** Notes made just before midnight are yesterday's by the time a test looks. */
const TODAY = /^(Earlier today|Yesterday)$/;
const stop = (page: Page) => page.getByRole("button", { name: "Stop", exact: true }).click();
/** The note's tabs: "AI notes", "My notes" or "Transcript". */
const tab = (page: Page, name: string) => page.locator(".tabs").getByRole("button", { name, exact: true }).click();
/** Rows are looked up in the page itself, not the sidebar. */
const main = (page: Page) => page.getByRole("main");
const newNote = (page: Page) => page.locator(".hometop").getByRole("button", { name: "New note" }).click();
/** Waits for the scripted call's last line, then goes back to the notes. */
async function heard(page: Page) {
  await tab(page, "Transcript");
  await expect(page.getByText("pricing is my main question.")).toBeVisible();
  await tab(page, "My notes");
}
/** Picks from the template menu beside the note. */
async function templateMenu(page: Page, item: string, role: "menuitem" | "menuitemradio" = "menuitemradio") {
  await page.getByRole("button", { name: /^Template:/ }).click();
  await page.getByRole("menu", { name: "Template" }).getByRole(role, { name: item, exact: true }).click();
}

test("home shows empty states and asks to connect a server", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Coming up", level: 1 })).toBeVisible();
  await expect(page.getByRole("button", { name: "Connect calendar" })).toBeVisible();
  await expect(page.getByText("No notes yet")).toBeVisible();
  await expect(page.getByText("Connect your Notabo server")).toBeVisible();
  expect(errors).toEqual([]);
});

test("sidebar navigates between pages", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  for (const [name, title] of [["Recipes", "Recipes"], ["Settings", "Settings"], ["Home", "Coming up"]]) {
    await nav.getByRole("button", { name }).click();
    await expect(nav.getByRole("button", { name })).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
  }
  expect(errors).toEqual([]);
});

test("chat bar on Home: answers from all meetings, links to the moment, and has a full view", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  const ask = page.getByRole("textbox", { name: "Ask about your meetings" });
  // Nothing to ask about yet.
  await expect(page.getByText("No notes yet")).toBeVisible();
  await expect(ask).toHaveCount(0);

  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Acme renewal");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);
  await stop(page);
  await page.getByRole("button", { name: "Back to Home" }).click();

  // Just the box, until it's in use.
  const starter = page.getByRole("button", { name: "What do I owe people?" });
  await expect(ask).toBeVisible();
  await expect(starter).toBeHidden();
  await ask.click();
  await expect(starter).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(starter).toBeHidden();

  await ask.fill("What did they ask about?");
  await ask.press("Enter");
  const talk = page.getByRole("log", { name: "Chat about all meetings" });
  await expect(talk).toContainText("What did they ask about?");
  await expect(talk).toContainText("asked about pricing");
  await expect(talk).toContainText("From Acme renewal");

  // The same conversation, with the page to itself.
  await page.getByRole("button", { name: "Open full chat" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Chat");
  await expect(talk).toContainText("asked about pricing");
  await ask.fill("/week");
  await page.getByRole("option", { name: /weekly-recap/ }).click();
  await expect(talk.getByText("/weekly-recap", { exact: true })).toBeVisible();
  await expect(talk.getByRole("button", { name: "Copy" })).toHaveCount(2);

  // A source opens the note at that line of the transcript.
  await talk.getByRole("button", { name: "Acme renewal" }).first().click();
  await expect(page.getByRole("textbox", { name: "Note title" })).toHaveValue("Acme renewal");
  await expect(page.locator(".tline--source")).toBeVisible();

  // Still there on the way back, until I start over.
  await page.getByRole("button", { name: "Back to Home" }).click();
  await expect(talk).toBeVisible();
  await page.keyboard.press("Tab");
  await page.getByRole("button", { name: "New chat" }).click();
  await expect(talk).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("Home, its chat and the chat page keep the same margins", async ({ page }) => {
  await page.goto("/?demo");
  const edges = async (selector: string) => {
    const b = (await page.locator(selector).first().boundingBox())!;
    return [Math.round(b.x), Math.round(b.x + b.width)];
  };
  for (const width of [1400, 1000]) {
    await page.setViewportSize({ width, height: 800 });
    const column = await edges(".days");
    expect(await edges(".askbar")).toEqual(column);
    expect((await edges(".hometop h1"))[0]).toBe(column[0]);
    expect((await edges(".past ~ .day .day__label"))[0]).toBe(column[0]);
    // Past meetings line up with the ones in the card.
    expect(await edges(".past ~ .day .row__title")).toEqual([(await edges(".days .row__title"))[0], expect.any(Number)]);

    const ask = page.getByRole("textbox", { name: "Ask about your meetings" });
    await ask.fill("What do I owe people?");
    await ask.press("Enter");
    await expect(page.getByRole("button", { name: "Copy" })).toBeVisible();
    expect(await edges(".chatbox")).toEqual(column);

    await page.getByRole("button", { name: "Open full chat" }).click();
    expect(await edges(".askbar")).toEqual(column);
    expect(await edges(".talk")).toEqual(column);
    await page.getByRole("button", { name: "New chat" }).click();
    await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Home", exact: true }).click();
  }
});

test("chats are saved: open, carry on with and delete earlier ones", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?demo");
  const nav = page.getByRole("navigation", { name: "Main" });
  const talk = page.getByRole("log", { name: "Chat about all meetings" });
  const ask = page.getByRole("textbox", { name: "Ask about your meetings" });
  const french = "When does the French version ship?";

  // The button opens the page; pointing at it turns its icon into an arrow that only lists chats.
  const arrow = nav.getByRole("button", { name: "Recent chats" });
  await expect(arrow).toHaveCSS("opacity", "0");
  await nav.getByRole("button", { name: "Chat", exact: true }).hover();
  await expect(arrow).toHaveCSS("opacity", "1");
  await nav.getByRole("button", { name: "Recent chats" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Coming up");
  await nav.getByRole("button", { name: french }).click();
  await expect(talk).toContainText("first week of February");
  await expect(nav.getByRole("button", { name: french })).toHaveAttribute("aria-current", "page");
  await ask.fill("And who tells the customer?");
  await ask.press("Enter");
  await expect(talk.getByRole("button", { name: "Copy" })).toHaveCount(2);
  await expect(nav.getByRole("list", { name: "Recent chats" }).getByRole("listitem")).toHaveCount(4);

  // Leaving while it answers: the answer is in its own chat, not on screen.
  await page.getByRole("button", { name: "New chat" }).click();
  await ask.fill("What is late?");
  await ask.press("Enter");
  await page.getByRole("main").getByRole("button", { name: "Recent chats" }).click();
  await page.getByRole("menuitemradio", { name: /What did Maya ask for/ }).click();
  await expect(talk).toContainText("real customer data before it ships");
  await expect(nav.getByRole("button", { name: "What is late?" })).toBeVisible();
  await expect(talk).not.toContainText("What is late?");
  await nav.getByRole("button", { name: "What is late?" }).click();
  await expect(talk).toContainText("You owe two things");

  // The page starts with earlier chats and recipes.
  await page.getByRole("button", { name: "New chat" }).click();
  const recent = page.getByRole("region", { name: "Recent chats" });
  await expect(recent.getByRole("listitem")).toHaveCount(5);
  await recent.getByRole("button", { name: "Delete What is late?" }).click();
  await page.getByRole("button", { name: "Delete chat" }).click();
  await expect(recent.getByRole("listitem")).toHaveCount(4);
  await page.getByRole("region", { name: "Recipes" }).getByRole("button", { name: "Weekly recap" }).click();
  await expect(talk.getByText("/weekly-recap", { exact: true })).toBeVisible();
  await expect(talk.getByRole("button", { name: "Copy" })).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("note: its buttons keep to the note's margins", async ({ page }) => {
  await page.goto("/?demo");
  await main(page).getByRole("button", { name: /^Roadmap planning/ }).click();
  const edges = (css: string) => page.locator(css).evaluate((el) => [el.getBoundingClientRect().left, el.getBoundingClientRect().right].map(Math.round));
  for (const width of [1700, 1200, 1000]) {
    await page.setViewportSize({ width, height: 800 });
    const [left, right] = await edges(".note__title");
    expect((await edges(".tab:first-child"))[0]).toBe(left);
    const resume = (await page.getByRole("button", { name: "Resume" }).boundingBox())!;
    expect(Math.round(resume.x + resume.width)).toBe(right);
  }
  // The title bar has only the way back and the menu.
  await expect(page.locator(".head button")).toHaveCount(2);
});

test("my notes: what I typed last is kept when the note closes at once", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await page.getByRole("textbox", { name: "My notes" }).click();
  await page.keyboard.type("call Dana back");
  await page.keyboard.press("ControlOrMeta+n");
  await expect(page.getByRole("textbox", { name: "My notes" })).toHaveText("");
  expect(await page.evaluate(() => (window as any).__mockNotes())).toContain("call Dana back");
});

test("sidebar hides and comes back, and stays as it was left", async ({ page }) => {
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  const hide = page.getByRole("button", { name: "Hide sidebar" });
  const place = await hide.boundingBox();
  await hide.click();
  await expect(nav).toHaveCount(0);
  // The button is where it was.
  expect(await page.getByRole("button", { name: "Show sidebar" }).boundingBox()).toEqual(place);
  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Coming up");
  await expect(nav).toHaveCount(0);
  // The page is the whole window: no second edge inside the window's own.
  expect(await page.getByRole("main").boundingBox()).toEqual({ x: 0, y: 0, width: 1200, height: 800 });
  await expect(page.getByRole("main")).toHaveCSS("border-top-width", "0px");
  await page.getByRole("button", { name: "Show sidebar" }).click();
  await expect(nav).toBeVisible();
  await page.keyboard.press("ControlOrMeta+\\");
  await expect(nav).toHaveCount(0);
});

test("new note: starts by itself, one stop button, transcript swaps with the notes", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await newNote(page);
  await expect(page.getByRole("textbox", { name: "Note title" })).toHaveValue("New note");
  const live = page.getByRole("group", { name: "Transcribing" });
  await expect(live.getByRole("button")).toHaveCount(1);
  // Nothing on top of the note, and nothing to press but the header and chat.
  const transcript = page.getByRole("region", { name: "Transcript" });
  await expect(transcript).toHaveCount(0);
  await expect(page.getByRole("textbox", { name: "My notes" })).toBeVisible();
  await expect(page.locator(".head button, .tabs button, .doc__main button")).toHaveCount(5); // Home, Stop, More and two tabs

  await tab(page, "Transcript");
  await expect(page.getByRole("textbox", { name: "My notes" })).toHaveCount(0);
  await expect(transcript.getByText("let's look at the renewal.")).toBeVisible();
  await expect(transcript.getByText("pricing is my main question.")).toBeVisible();
  await expect(transcript.locator(".tline__who")).toHaveText(["Them", "Me"]);
  await expect(transcript.locator(".tline").first()).toHaveAttribute("data-time", /^\d\d:\d\d$/);

  // Looking at the transcript while the notes are written: it stays open.
  await stop(page);
  await expect(page.getByLabel("Enhanced notes")).toHaveAttribute("aria-busy", "true");
  await tab(page, "Transcript");
  await expect(transcript.locator(".tline")).toHaveCount(2);
  await page.waitForTimeout(1000);
  await expect(transcript.locator(".tline")).toHaveCount(2);
  await tab(page, "AI notes");
  await expect(page.getByLabel("Enhanced notes")).toContainText("Reviewed the renewal");
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();

  // Opening it again later doesn't start it.
  await page.getByRole("button", { name: "Back to Home" }).click();
  await page.getByRole("region", { name: TODAY }).getByRole("button", { name: /^New note/ }).click();
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
  await expect(live).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("home: notes by day, search with highlights, trash and restore", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Acme renewal");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);
  await stop(page);
  // ⌘K opens over any page; commands can be picked from the keyboard.
  await page.keyboard.press("ControlOrMeta+k");
  await expect(page.getByRole("searchbox", { name: "Search notes and transcripts" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("home");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Coming up");

  const today = page.getByRole("region", { name: TODAY });
  await expect(today.getByRole("button", { name: /^Acme renewal/ })).toBeVisible();

  await page.getByRole("button", { name: "Search notes", exact: true }).click();
  await expect(page.getByRole("searchbox", { name: "Search notes and transcripts" })).toBeFocused();
  await page.keyboard.type("pricing");
  const results = page.getByRole("list", { name: "Search results" });
  await expect(results.locator("mark")).toHaveText("pricing");
  await expect(results.getByText("Transcript")).toBeVisible();
  await results.getByRole("button", { name: /^Acme renewal/ }).click();
  await expect(page.getByRole("textbox", { name: "Note title" })).toHaveValue("Acme renewal");

  await page.getByRole("button", { name: "Back to Home" }).click();
  await page.getByRole("button", { name: "Move Acme renewal to trash" }).click();
  // Asks first; Escape keeps the note.
  const confirm = page.getByRole("alertdialog");
  await expect(confirm).toContainText("Acme renewal");
  await page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  await expect(page.getByRole("region", { name: TODAY })).toHaveCount(1);
  await page.getByRole("button", { name: "Move Acme renewal to trash" }).click();
  await confirm.getByRole("button", { name: "Move to trash" }).click();
  await expect(page.getByRole("region", { name: TODAY })).toHaveCount(0);
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "Restore Acme renewal" }).click();
  await expect(page.getByRole("button", { name: "Restore Acme renewal" })).toHaveCount(0);
  await nav.getByRole("button", { name: "Home", exact: true }).click();
  await expect(page.getByRole("region", { name: TODAY }).getByRole("button", { name: /^Acme renewal/ })).toBeVisible();
});

test("enhanced notes: written after Stop, sources open the transcript, edits warn before regenerating", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await page.getByRole("textbox", { name: "My notes" }).fill("ask about discount");
  await heard(page);
  await stop(page);

  const notes = page.getByLabel("Enhanced notes");
  await expect(notes.getByText("Pricing is the main open question")).toBeVisible();
  await expect(notes).toHaveAttribute("aria-busy", "false");
  await expect(notes.getByText("[T2]")).toHaveCount(0);
  // My own point stays black; AI lines are grey.
  await expect(notes.locator('[data-ai="false"]')).toContainText("ask about discount");
  await expect(notes.locator('[data-ai="true"]').filter({ hasText: "Reviewed the renewal" })).toBeVisible();

  await notes.getByRole("button", { name: /Source: transcript/ }).last().click();
  await expect(page.locator(".tline--source")).toContainText("pricing is my main question.");

  await tab(page, "My notes");
  await expect(page.getByRole("textbox", { name: "My notes" })).toHaveText("ask about discount");
  await tab(page, "AI notes");

  const line = notes.locator(".nb__text").filter({ hasText: "Reviewed the renewal" });
  await line.click();
  await page.keyboard.press("End");
  await page.keyboard.type(" (signed)");
  await notes.locator(".nb__text").first().click();
  await templateMenu(page, "Regenerate notes", "menuitem");
  await expect(page.getByText("This replaces your edits")).toBeVisible();
  await page.getByRole("button", { name: "Regenerate anyway" }).click();
  await expect(notes.getByText("Reviewed the renewal (signed)")).toHaveCount(0);
  await expect(notes.getByText("Reviewed the renewal")).toBeVisible();
});

test("templates: pick with / in the notepad, switch after the call, manage custom ones", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings", exact: true }).click();
  const section = page.getByRole("region", { name: "Templates" });
  await expect(section.getByText("Customer / sales call")).toBeVisible();
  await section.getByRole("button", { name: "New template" }).click();
  await section.getByRole("textbox", { name: "Name" }).fill("Board update");
  await section.getByRole("textbox", { name: "Instructions" }).fill("### Decisions, ### Risks");
  await section.getByRole("button", { name: "Save template" }).click();
  await expect(section.getByRole("button", { name: "Edit Board update" })).toBeVisible();

  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Home", exact: true }).click();
  await newNote(page);
  const pad = page.getByRole("textbox", { name: "My notes" });
  await pad.click();
  await page.keyboard.type("agenda /stand");
  await expect(page.getByRole("listbox", { name: "Templates" }).getByRole("option")).toHaveText(["Standup"]);
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: /^Template:/ }).click();
  await expect(page.getByRole("menuitemradio", { name: "Standup" })).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(pad).toHaveText("agenda");

  await heard(page);
  await stop(page);
  const notes = page.getByLabel("Enhanced notes");
  await expect(notes.getByText("(Standup)")).toBeVisible();

  // Switching template after the call rewrites the notes in the new shape.
  await templateMenu(page, "Board update");
  await expect(notes.getByText("(Board update)")).toBeVisible();

  await page.getByRole("button", { name: "Back to Home" }).click();
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings", exact: true }).click();
  await section.getByRole("button", { name: "Delete Board update" }).click();
  await expect(section.getByText("Board update")).toHaveCount(0);
});

test("chat: ask during the call, citations open the transcript, history is kept", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Chat test");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);

  // Suggested questions while live, once the bar is in use.
  await expect(page.getByRole("button", { name: "What did I miss?" })).toHaveCount(0);
  await page.getByRole("textbox", { name: "Ask anything" }).click();
  await page.getByRole("button", { name: "What did I miss?" }).click();
  const log = page.getByRole("log", { name: "Chat" });
  await expect(log.getByText("What did I miss?")).toBeVisible();
  await expect(log.getByText(/pricing is your main question/)).toBeVisible();

  // The next question can be typed meanwhile, and sent once this answer is done.
  await expect(log.getByRole("button", { name: "Copy" })).toBeVisible();

  // A citation jumps to that spot in the transcript.
  await log.getByRole("button", { name: "Show transcript lines 2" }).click();
  await expect(page.locator(".tline--source")).toContainText("pricing is my main question.");
  await expect(log).toHaveCount(0);

  // Typed question; Enter sends it (and reopens the conversation).
  await page.getByRole("textbox", { name: "Ask anything" }).fill("Who wants the renewal?");
  await page.keyboard.press("Enter");
  await expect(log.getByText("Who wants the renewal?")).toBeVisible();
  await expect(log.locator(".chat__a")).toHaveCount(2);

  // Saved per meeting: reopening the note shows the conversation.
  await stop(page);
  await page.getByRole("button", { name: "Back to Home" }).click();
  await main(page).getByRole("button", { name: /^Chat test/ }).click();
  await expect(page.getByRole("textbox", { name: "Note title" })).toHaveValue("Chat test");
  // Suggestions are hidden once a chat exists, so this also waits for the history to load.
  await expect(page.getByRole("button", { name: "Summarize this meeting" })).toHaveCount(0);
  await page.getByRole("textbox", { name: "Ask anything" }).click();
  await expect(page.getByRole("log", { name: "Chat" }).locator(".chat__q")).toHaveCount(2);
});

test("chat: one panel, whose buttons and box stay put while the answers scroll", async ({ page }) => {
  await page.goto("/?demo");
  await page.locator(".pastnote").first().click();
  const ask = page.getByRole("textbox", { name: "Ask anything" });
  const log = page.getByRole("log", { name: "Chat" });
  for (const [i, q] of ["What is blocking us?", "Who owns the test?", "And the launch?"].entries()) {
    await ask.fill(q);
    await ask.press("Enter");
    await expect(log.getByRole("button", { name: "Copy" })).toHaveCount(i + 1);
  }
  // Lists and bold are drawn, not shown as marks.
  await expect(log.locator(".chat__a").last().getByRole("listitem")).toHaveCount(2);
  await expect(log.locator("strong").last()).toHaveText("Two screens are missing");
  await expect(log).not.toContainText("**");

  // The newest answer is in view; scrolling up offers a way back down to it.
  const down = page.getByRole("button", { name: "Go to the latest answer" });
  const close = page.getByRole("button", { name: "Close chat" });
  await expect(down).toHaveCount(0);
  const before = await close.boundingBox();
  await log.evaluate((el) => (el.scrollTop = 0));
  await expect(log.getByText("What is blocking us?")).toBeInViewport();
  await expect(down).toBeVisible();
  expect(await close.boundingBox()).toEqual(before);
  await expect(ask).toBeInViewport();
  await down.click();
  await expect(down).toHaveCount(0);

  // Escape closes it, and going back to the box opens it again.
  await ask.press("Escape");
  await expect(log).toHaveCount(0);
  await ask.click();
  await expect(log).toBeVisible();
});

test("recipes: run with / in chat, add the answer to notes, manage my own", async ({ page }) => {
  const nav = page.getByRole("navigation", { name: "Main" });
  await page.goto("/");
  await nav.getByRole("button", { name: "Recipes", exact: true }).click();
  await expect(page.getByRole("region", { name: "Built-in" }).getByText("/follow-up-email")).toBeVisible();
  // Built-in commands can't be reused; then save my own.
  await page.getByRole("button", { name: "New recipe" }).click();
  const editor = page.getByRole("region", { name: "Recipe editor" });
  await editor.getByRole("textbox", { name: "Name" }).fill("Risks");
  await editor.getByRole("textbox", { name: "Command" }).fill("/coach");
  await editor.getByRole("textbox", { name: "Prompt" }).fill("List the risks raised");
  await editor.getByRole("button", { name: "Save recipe" }).click();
  await expect(page.getByRole("alert")).toContainText("built-in");
  await editor.getByRole("textbox", { name: "Command" }).fill("/Risks");
  await editor.getByRole("button", { name: "Save recipe" }).click();
  await expect(page.getByRole("region", { name: "My recipes" }).getByText("/risks")).toBeVisible();

  // Run one on a meeting from the chat's / menu.
  await nav.getByRole("button", { name: "Home", exact: true }).click();
  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Recipe test");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);
  await stop(page);
  await expect(page.getByLabel("Enhanced notes").getByText("Reviewed the renewal")).toBeVisible();

  const ask = page.getByRole("textbox", { name: "Ask anything" });
  await ask.fill("/act");
  const menu = page.getByRole("listbox", { name: "Recipes" });
  await expect(menu.getByRole("option")).toHaveText([/action-items/]);
  await expect(menu).not.toContainText("weekly-recap"); // multi-meeting ones aren't offered here
  await page.keyboard.press("Enter");
  const log = page.getByRole("log", { name: "Chat" });
  await expect(log.locator(".chat__q")).toHaveText("/action-items");
  await expect(log.getByText("send the pricing sheet")).toBeVisible();

  // Enhanced notes exist after Stop, so the answer goes there with its source.
  await log.getByRole("button", { name: "Add to notes" }).click();
  const notes = page.getByLabel("Enhanced notes");
  const added = notes.locator(".nb", { hasText: "Me: send the pricing sheet" });
  await expect(added).toBeVisible();
  await expect(added.getByRole("button", { name: /source/i })).toBeVisible(); // its transcript citation came along

  // Reopening shows the recipe label, not the prompt, and the added line.
  await page.getByRole("button", { name: "Back to Home" }).click();
  await main(page).getByRole("button", { name: /^Recipe test/ }).click();
  await expect(page.getByLabel("Enhanced notes").getByText("send the pricing sheet")).toBeVisible();
  await page.getByRole("textbox", { name: "Ask anything" }).click();
  await expect(page.getByRole("log", { name: "Chat" }).locator(".chat__q")).toHaveText("/action-items");
});

test("recipes: resuming and stopping doesn't regenerate over notes I added to", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await heard(page);
  await stop(page);
  const notes = page.getByLabel("Enhanced notes");
  await expect(notes.getByText("Reviewed the renewal")).toBeVisible();

  await page.getByRole("textbox", { name: "Ask anything" }).fill("/action-items");
  await page.keyboard.press("Enter");
  const log = page.getByRole("log", { name: "Chat" });
  await log.getByRole("button", { name: "Add to notes" }).click();
  await expect(notes.getByText("Me: send the pricing sheet")).toBeVisible();

  // Resume, then Stop: the added line stays, and regenerating is offered instead.
  await page.getByRole("button", { name: "Resume" }).click();
  await expect(page.getByRole("group", { name: "Transcribing" })).toBeVisible();
  await stop(page);
  await expect(page.getByRole("button", { name: "Regenerate anyway" })).toBeVisible();
  await page.waitForTimeout(800); // longer than the mock's notes stream
  await expect(notes.getByText("Me: send the pricing sheet")).toBeVisible();
});

test("recipes: an answer added during the call survives typing in my notes", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Live add");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);
  const pad = page.getByRole("textbox", { name: "My notes" });
  await pad.click();
  await page.keyboard.type("my own line");

  await page.getByRole("textbox", { name: "Ask anything" }).fill("/action-items");
  await page.keyboard.press("Enter");
  const log = page.getByRole("log", { name: "Chat" });
  await expect(log.getByText("send the pricing sheet")).toBeVisible();
  // No enhanced notes yet (still recording), so it goes into my notes.
  await log.getByRole("button", { name: "Add to notes" }).click();
  await expect(pad).toContainText("my own line");
  await expect(pad).toContainText("- [ ] Me: send the pricing sheet");

  // Keep typing: the added text must not be saved over.
  await pad.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" and more");
  await pad.blur();
  await stop(page);
  await page.getByRole("button", { name: "Back to Home" }).click();
  await main(page).getByRole("button", { name: /^Live add/ }).click();
  await tab(page, "My notes");
  const reopened = page.getByRole("textbox", { name: "My notes" });
  await expect(reopened).toContainText("my own line");
  await expect(reopened).toContainText("send the pricing sheet");
  await expect(reopened).toContainText("and more");
});

test("notes: opened while they're being written, a tab I pick stays put", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await heard(page);
  const id = await page.evaluate(() => (window as any).__mockRecordingId());
  await tab(page, "My notes");
  await page.evaluate((id) => (window as any).__mockEnhanceEvent({ type: "delta", meeting_id: id, text: "Renewal" }), id);
  await expect(page.getByRole("button", { name: "AI notes" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "My notes" })).toBeVisible();
});

test("More: a note started by mistake goes to the trash and stops", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await expect(page.getByRole("group", { name: "Transcribing" })).toBeVisible();
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Move to trash" }).click();
  await page.getByRole("alertdialog", { name: /Move .* to trash/ }).getByRole("button", { name: "Move to trash" }).click();
  await expect(page.getByText("Moved to trash")).toBeVisible();
  await page.getByRole("button", { name: "Back to Home" }).click();
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("button", { name: /^Restore / })).toBeVisible();
});

test("settings: connect a server, sign in with Google, test the connection", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Open Settings" }).click();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();

  // Defaults the user chose: GPT-6 Sol for chat and notes, transcription on this Mac.
  await expect(page.getByLabel("Chat", { exact: true })).toHaveValue("openai/gpt-6-sol");
  await expect(page.getByLabel("Notes", { exact: true })).toHaveValue("openai/gpt-6-sol");
  await expect(page.getByRole("combobox", { name: /^Provider/ })).toHaveValue("local");
  await expect(page.getByLabel("Model", { exact: true })).toHaveCount(0);

  // Testing before anything is set explains what's missing.
  await page.getByRole("button", { name: "Test connection" }).click();
  const results = page.getByRole("list", { name: "Connection test results" });
  await expect(results).toContainText("No server set");

  // Plain http to a remote host is refused; https is saved.
  const url = page.getByLabel("Server URL");
  await url.fill("http://notabo.example.com");
  await url.press("Enter");
  await expect(page.getByRole("alert")).toContainText("https://");
  await url.fill("https://notabo.example.com");
  await url.press("Enter");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);

  // Before signing in, the test says what's missing.
  await page.getByRole("button", { name: "Test connection" }).click();
  await expect(results).toContainText("Sign in to use it");

  // Sign in with Google (the mock backend stands in for the browser round trip).
  await page.getByRole("button", { name: "Sign in with Google" }).click();
  await expect(page.getByText("Signed in as")).toContainText("you@example.com");
  await expect(page.locator("input[type=password]")).toHaveCount(0);

  await page.getByRole("button", { name: "Test connection" }).click();
  await expect(results).toContainText("Connected and signed in");
  await expect(results).toContainText("Deepgram key works");
  await expect(results).toContainText("OpenRouter key works");

  // Home no longer asks to connect.
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Home" }).click();
  await expect(page.getByText("Connect your Notabo server")).toHaveCount(0);

  // Signing out brings the button back.
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("button", { name: "Sign in with Google" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("settings: toggles and model changes persist across visits", async ({ page }) => {
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("switch", { name: /Stop transcribing by itself/ }).uncheck({ force: true });
  const keep = page.getByRole("switch", { name: /Save meeting audio/ });
  await expect(keep).not.toBeChecked();
  await keep.check({ force: true });
  // Deepgram is a choice, with its own model and language.
  await page.getByRole("combobox", { name: /^Provider/ }).selectOption("deepgram");
  await expect(page.getByLabel("Model", { exact: true })).toHaveValue("nova-3");
  await expect(page.getByRole("combobox", { name: /^Language/ })).toHaveValue("multi");
  const chat = page.getByLabel("Chat", { exact: true });
  await chat.fill("openai/gpt-6.2-sol");
  await chat.press("Enter");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();

  await nav.getByRole("button", { name: "Home" }).click();
  await nav.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByLabel("Chat", { exact: true })).toHaveValue("openai/gpt-6.2-sol");
  await expect(page.getByRole("switch", { name: /Stop transcribing by itself/ })).not.toBeChecked();
  await expect(page.getByRole("switch", { name: /Save meeting audio/ })).toBeChecked();
  await expect(page.getByRole("combobox", { name: /^Provider/ })).toHaveValue("deepgram");
});

test("settings: appearance follows the Mac until I pick light or dark", async ({ page }) => {
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("button", { name: "Settings" }).click();
  const choice = (name: string) => page.getByRole("group", { name: "Appearance" }).getByRole("button", { name });
  await expect(choice("System")).toHaveAttribute("aria-pressed", "true");
  await choice("Light").click();
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();

  await nav.getByRole("button", { name: "Home" }).click();
  await nav.getByRole("button", { name: "Settings" }).click();
  await expect(choice("Light")).toHaveAttribute("aria-pressed", "true");
  await expect(choice("System")).toHaveAttribute("aria-pressed", "false");
});

test("detection: per-app toggles live under the main switch", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings", exact: true }).click();
  const zoom = page.getByRole("switch", { name: "Zoom", exact: true });
  await expect(zoom).toBeChecked();
  await zoom.uncheck({ force: true });
  await expect(zoom).not.toBeChecked();
  await page.getByRole("switch", { name: /Notice Zoom and Google Meet/ }).uncheck({ force: true });
  await expect(zoom).toBeHidden();
});

test("consent: the note says the message was posted in Zoom chat", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => ((window as any).__mockConsent = "posted"));
  await newNote(page);
  const notice = page.getByRole("status").filter({ hasText: "Posted in Zoom chat" });
  await expect(notice).toContainText("I'm using Notabo");
  await notice.getByRole("button", { name: "Dismiss" }).click();
  await expect(notice).toHaveCount(0);
});

test("consent: without permission, the note offers Copy message and says what to allow", async ({ page, context, browserName }) => {
  const canReadClipboard = await context
    .grantPermissions(["clipboard-read", "clipboard-write"])
    .then(() => browserName === "chromium", () => false);
  await page.goto("/");
  await page.evaluate(() => ((window as any).__mockConsent = "permission"));
  await newNote(page);
  const notice = page.getByRole("alert").filter({ hasText: "isn’t in Zoom chat yet" });
  await expect(notice).toContainText("System & App Protection Override");
  await notice.getByRole("button", { name: "Allow" }).click();
  expect(await page.evaluate(() => (window as any).__askedToAllow)).toBe(true);
  await notice.getByRole("button", { name: "Copy message" }).click();
  if (canReadClipboard) {
    await expect(notice.getByRole("button", { name: "Copied" })).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("I'm using Notabo");
  }
});

test("consent: the note says what the message is waiting for", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => ((window as any).__mockConsent = "waiting"));
  await newNote(page);
  const waiting = page.getByRole("alert").filter({ hasText: "isn’t in Zoom chat yet" });
  await expect(waiting).toContainText("tab isn't in front");
  await expect(waiting).toContainText("posts it as soon as it can");
  await expect(waiting.getByRole("button", { name: "Allow" })).toHaveCount(0);
});

test("consent: a message that couldn't be posted says why", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => ((window as any).__mockConsent = "failed"));
  await newNote(page);
  const failed = page.getByRole("alert").filter({ hasText: "Couldn’t post" });
  await expect(failed).toContainText("chat box didn't appear");
  await expect(failed).not.toContainText("as soon as it can");
  await expect(failed.getByRole("button", { name: "Copy message" })).toBeVisible();
});

test("consent: posting in the chat is off until turned on", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Settings" }).click();
  const post = page.getByRole("switch", { name: /Post this message to everyone/ });
  await expect(post).not.toBeChecked();
  await expect(page.getByRole("textbox", { name: "Consent message" })).toBeDisabled();
});

const overlayCalls = (page: Page) => page.evaluate(() => (window as any).__overlayCalls ?? []);
/** Opens the overlay's page, in a window as big as its panel. */
async function openOverlay(page: Page, query = "") {
  await page.setViewportSize({ width: 720, height: 520 });
  await page.goto(`/${query}#overlay`);
  // Before it slides in it waits further out, where the mouse would miss it a moment later.
  await expect(page.locator('.oplace[data-in="true"]')).toBeVisible();
  // …and while it slides, a slow machine can point at where it was.
  await page.locator(".oshape").evaluate((el) => Promise.allSettled(el.getAnimations().map((a) => a.finished)));
}
const pill = (page: Page) => page.getByRole("button", { name: /^Open Notabo/ });

test("overlay: pointing at the pill shows the live transcript, clicking it opens Notabo", async ({ page }) => {
  const errors = watchErrors(page);
  await openOverlay(page);
  const live = page.getByRole("region", { name: "Live transcript" });
  await expect(pill(page)).toBeVisible();
  await expect(live).toBeHidden();
  await pill(page).hover();
  await expect(live.getByText("Weekly sync")).toBeVisible();
  await expect(live.locator(".olive__time")).toHaveText(/^\d+:\d\d$/);
  await expect(live.getByText("let's look at the renewal.")).toHaveCount(1);
  await expect(live.getByText("pricing is my main question.")).toHaveCount(1);

  // The transcript can be pointed at too, and clicking it does nothing.
  await live.getByText("pricing is my main question.").click();
  await page.waitForTimeout(400);
  await expect(live).toBeVisible();
  expect(await overlayCalls(page)).toEqual([]);

  await page.mouse.move(100, 500);
  await expect(live).toBeHidden();
  await pill(page).click();
  expect(await overlayCalls(page)).toEqual(["open_recording_note"]);

  await expect(live).toBeVisible();
  await live.getByRole("button", { name: "Stop" }).click();
  await expect(live.getByText("Stopping…")).toBeVisible();
  await expect(live.getByRole("button", { name: "Stop" })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("overlay: only the shape takes clicks, on either side and near the bottom", async ({ page }) => {
  const solid = () => page.evaluate(() => (window as any).__mockSolid);
  await openOverlay(page);
  await expect.poll(solid).toEqual([{ x: 344, y: 232, w: 32, h: 56 }]);
  await pill(page).hover();
  await expect.poll(solid).toHaveLength(2);
  expect((await solid())[1]).toEqual({ x: 58, y: 232, w: 286, h: 208 });
  await page.evaluate(() => (window as any).__mockOverlay({ side: "left", room: 100 }));
  await expect.poll(async () => (await solid())[1]).toEqual({ x: 376, y: 124, w: 286, h: 208 });
  await page.evaluate(() => (window as any).__mockOverlay({ recording: false }));
  await expect.poll(solid).toEqual([]);
  await expect(page.locator(".oshape")).toHaveCSS("opacity", "0");
});

test("overlay: a warning shows on the pill and clears", async ({ page }) => {
  await openOverlay(page);
  await expect(pill(page)).toBeVisible();
  await page.evaluate(() => (window as any).__mockLive({ type: "warning", message: "Not hearing audio." }));
  await expect(pill(page)).toHaveAccessibleName(/Not hearing audio/);
  await expect(page.locator(".opill__dot")).toBeVisible();
  await page.evaluate(() => (window as any).__mockLive({ type: "warning", message: null }));
  await expect(page.locator(".opill__dot")).toHaveCount(0);
});

test("overlay: says when the consent message wasn't posted", async ({ page }) => {
  await openOverlay(page);
  await expect(pill(page)).toBeVisible();
  const post = { app: "Google Meet", message: "Hi", posted: false, reason: "No chat", needs_permission: false };
  const send = (p: object) => page.evaluate((x) => (window as any).__mockConsentEvent(x), p);
  await send({ ...post, meeting_id: "some-other-note" });
  await expect(page.locator(".opill__dot")).toHaveCount(0);
  await send({ ...post, meeting_id: "overlay-note" });
  await expect(page.locator(".opill__dot")).toBeVisible();
  await pill(page).hover();
  await expect(page.getByRole("status")).toContainText("wasn’t posted in Google Meet chat");
});

test("detection: Take notes turns the card into the pill, Dismiss sends it away", async ({ page }) => {
  await openOverlay(page, "?show=detected");
  const card = page.getByRole("dialog", { name: "Meeting detected" });
  await expect(card.getByText("Zoom")).toBeVisible();
  await card.getByRole("button", { name: "Take notes" }).click();
  await expect(card).toHaveCount(0);
  await expect(pill(page)).toBeVisible();
  await expect(page.locator(".oshape")).toHaveCSS("width", "32px");

  await page.evaluate(() => (window as any).__mockOverlay({ recording: false, detected: { label: "Google Meet", app: "google_meet" } }));
  await expect(card.getByText("Google Meet")).toBeVisible();
  const close = page.getByRole("button", { name: "Dismiss" });
  await card.getByText("Google Meet").hover();
  await expect(close).toHaveCSS("opacity", "1");
  await close.click();
  await expect(page.locator(".oplace")).toHaveAttribute("data-in", "false");
  expect(await overlayCalls(page)).toEqual(["take_notes_for_detected", "dismiss_detected"]);
});

test("detection: a card nobody points at folds, then gets small, and pointing at it opens it", async ({ page }) => {
  await page.clock.install();
  await openOverlay(page, "?show=detected");
  const card = page.getByRole("dialog", { name: "Meeting detected" });
  await page.clock.runFor(1000);
  await expect(card).toBeVisible();
  // Pointing at it stops the clock, and shows the close button.
  const close = page.getByRole("button", { name: "Dismiss" });
  await expect(close).toHaveCSS("opacity", "0");
  await card.getByText("Zoom").hover();
  await expect(close).toHaveCSS("opacity", "1");
  await page.clock.runFor(60_000);
  await expect(card).toBeVisible();
  const width = (w: number) => expect.poll(() => page.evaluate(() => (window as any).__mockSolid[0].w)).toBe(w);
  const folded = page.getByRole("button", { name: "Show the meeting that was detected" });
  await page.mouse.move(100, 500);
  await page.clock.runFor(1000);
  await expect(card).toHaveCount(0);
  await expect(folded).toHaveText("ZoomOn now");
  await width(224);
  await folded.hover();
  await page.clock.runFor(500);
  await expect(card).toBeVisible();
  await width(296);
  // Left alone it gets as small as the pill, still with the app's logo.
  await page.mouse.move(100, 500);
  await page.clock.runFor(1000);
  await width(224);
  await page.clock.runFor(21_000);
  await width(32);
  await expect(page.locator(".omark img")).toBeVisible();
  await folded.hover();
  await page.clock.runFor(500);
  await expect(card).toBeVisible();
  expect(await overlayCalls(page)).toEqual([]);
});

test("auto-stop: the pill turns into the countdown, and back when kept", async ({ page }) => {
  await openOverlay(page, "?show=ending");
  const card = page.getByRole("dialog", { name: "Stopping soon" });
  await expect(card.getByText("Zoom call ended")).toBeVisible();
  await expect(card.getByText(/Stopping in 1[345] s/)).toBeVisible();
  await card.getByRole("button", { name: "Keep recording" }).click();
  await expect(card).toHaveCount(0);
  await expect(pill(page)).toBeVisible();
  expect(await overlayCalls(page)).toEqual(["keep_recording"]);
});

test("reminder: counts down; join with or without notes, or later; a problem shows", async ({ page }) => {
  await openOverlay(page, "?show=reminder");
  const card = page.getByRole("dialog", { name: "Meeting starting" });
  await expect(card).toContainText(/Starts in 4\d s/);
  await expect(card).toContainText("Renewal check-in");
  await page.evaluate(() => ((window as any).__mockJoinError = "Sign in to your Notabo server first"));
  await card.getByRole("button", { name: "Join and take notes" }).click();
  await expect(card.getByRole("alert")).toContainText("Sign in");
  // A problem stays until it has been read.
  await page.mouse.move(100, 500);
  await page.waitForTimeout(1200);
  await expect(card.getByRole("alert")).toBeVisible();
  await page.evaluate(() => ((window as any).__mockJoinError = null));
  await card.getByRole("button", { name: "More choices" }).click();
  await card.getByRole("button", { name: "Remind me in 2 minutes" }).click();
  await expect(page.locator(".oplace")).toHaveAttribute("data-in", "false");

  const soon = { title: "Budget review", start: new Date().toISOString(), can_join: true, app: "zoom", until: new Date(Date.now() + 60_000).toISOString() };
  await page.evaluate((reminder) => (window as any).__mockOverlay({ reminder }), soon);
  await expect(card).toContainText("Starting now");
  await card.getByRole("button", { name: "More choices" }).click();
  await expect(card.getByRole("button", { name: "Remind me in 2 minutes" })).toHaveCount(0);
  await card.getByRole("button", { name: "Join without notes" }).click();
  await expect(page.locator(".oplace")).toHaveAttribute("data-in", "false");
  expect(await overlayCalls(page)).toEqual(["join_reminder true", "snooze_reminder", "join_reminder false"]);
});

test("overlay: can be turned off in Settings", async ({ page }) => {
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  await nav.getByRole("button", { name: "Settings" }).click();
  const toggle = page.getByLabel("Show a small overlay while recording, when Notabo isn’t in front");
  await expect(toggle).toBeChecked();
  await page.getByText("Show a small overlay while recording, when Notabo isn’t in front").click();
  await nav.getByRole("button", { name: "Home" }).click();
  await nav.getByRole("button", { name: "Settings" }).click();
  await expect(toggle).not.toBeChecked();
});

test("audio: not saved by default; with the switch on, each recording adds a playable part", async ({ page }) => {
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  const audio = page.getByRole("region", { name: "Meeting audio" });

  await newNote(page);
  await page.getByRole("textbox", { name: "Note title" }).fill("Default: no audio");
  await page.getByRole("textbox", { name: "Note title" }).blur();
  await heard(page);
  await stop(page);
  await expect(page.getByLabel("Enhanced notes")).toContainText("Reviewed the renewal");
  await tab(page, "Transcript");
  await page.waitForTimeout(300);
  await expect(audio).toHaveCount(0);

  await page.getByRole("button", { name: "Back to Home" }).click();
  await nav.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("switch", { name: /Save meeting audio/ }).check({ force: true });
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  await nav.getByRole("button", { name: "Home", exact: true }).click();

  await newNote(page);
  await heard(page);
  await stop(page);
  await expect(page.getByLabel("Enhanced notes")).toContainText("Reviewed the renewal");
  await tab(page, "Transcript");
  await expect(audio.locator("audio")).toHaveCount(1);
  await expect(audio.getByText("Part 1")).toHaveCount(0);
  // The player can load what was saved.
  await expect
    .poll(() => audio.locator("audio").evaluate((a: HTMLAudioElement) => a.readyState))
    .toBeGreaterThanOrEqual(1);
  await expect.poll(() => audio.locator("audio").evaluate((a: HTMLAudioElement) => a.duration)).toBeCloseTo(1, 1);

  await page.getByRole("button", { name: "Resume" }).click();
  await expect(page.getByRole("group", { name: "Transcribing" })).toBeVisible();
  await stop(page);
  await expect(page.getByLabel("Enhanced notes")).toHaveAttribute("aria-busy", "false");
  await tab(page, "Transcript");
  await expect(audio.locator("audio")).toHaveCount(2);
  await expect(audio.getByText("Part 2")).toBeVisible();

  await audio.getByRole("button", { name: "Show in Finder" }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__revealed?.length ?? 0)).toBe(1);
});

test("calendar: connect in Settings, start the next meeting's note from Home", async ({ page }) => {
  const errors = watchErrors(page);
  const nav = page.getByRole("navigation", { name: "Main" });
  await page.goto("/");
  await page.getByRole("button", { name: "Connect calendar" }).click();

  // Needs the server first.
  await page.getByRole("button", { name: "Connect Google Calendar" }).click();
  await expect(page.getByRole("alert")).toContainText("Sign in to your Notabo server first");
  await page.getByLabel("Server URL").fill("https://notabo.example.com");
  await page.getByLabel("Server URL").press("Enter");
  await page.getByRole("button", { name: "Sign in with Google" }).click();
  await page.getByRole("button", { name: "Connect Google Calendar" }).click();
  await expect(page.getByText("Google Calendar: you@example.com")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);

  await nav.getByRole("button", { name: "Home" }).click();
  const next = page.getByRole("region", { name: "Coming up" });
  // Today and tomorrow, and nothing later.
  await expect(next.getByRole("region")).toHaveCount(2);
  await expect(next.getByRole("listitem")).toHaveCount(3);
  // The one about to start offers to take notes; time set aside for myself doesn't.
  await expect(next.getByRole("button", { name: /Take notes/ })).toHaveCount(1);
  await expect(next.getByRole("button", { name: /Take notes/ })).toContainText("Renewal check-in");
  await expect(next.getByRole("region", { name: "Tomorrow" })).toContainText("Design review");
  await expect(next.getByText("Planning")).toHaveCount(0);

  // Reads the calendar at once, not at the next sync.
  await page.evaluate(() => ((window as any).__mockNewEvents = ["Just added"]));
  await expect(next.getByText("Just added")).toHaveCount(0);
  await page.getByRole("button", { name: "Refresh calendar" }).click();
  await expect(next.getByRole("region", { name: "Tomorrow" })).toContainText("Just added");
  await expect(page.getByRole("status")).toHaveText("Up to date");

  // Time set aside for myself: a note, but nothing to transcribe.
  await next.getByRole("button", { name: /Write the proposal/ }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("Write the proposal");
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Back to Home" }).click();

  // Tomorrow: opens the note to prepare, without transcribing.
  await next.getByRole("button", { name: /Design review/ }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("Design review");
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Back to Home" }).click();

  // About to start: transcribes at once.
  await next.getByRole("button", { name: /Renewal check-in/ }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("Renewal check-in");
  await heard(page);
  await stop(page);
  await page.getByRole("button", { name: "Back to Home" }).click();

  // A sync problem shows where the meetings are.
  await page.evaluate(() => ((window as any).__mockCalendarError = "Google Calendar is unreachable"));
  await nav.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("alert")).toContainText("unreachable");
  const remind = page.getByLabel("Offer to join and take notes a minute before meetings with other people");
  await expect(remind).toBeChecked();
  await page.getByRole("button", { name: "Disconnect" }).click();
  await expect(page.getByRole("button", { name: "Connect Google Calendar" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("titles: old notes get one when asked, and one I typed stays", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await stop(page);
  const title = page.getByLabel("Note title");
  const nav = page.locator(".sidebar");
  const listed = async (name: string) => {
    await nav.getByRole("button", { name: "Home" }).click();
    await expect(main(page).locator(".pastnote")).toContainText(name);
  };
  const named = (to: string) => page.evaluate((to) => (window as any).__mockName(to), to);
  // Looking at the title isn't naming the note.
  await title.click();
  await named("Roof repairs");
  await expect(title).toHaveValue("Roof repairs");
  await title.blur();
  // Nor is a new title put under what I'm typing.
  await title.fill("My own");
  await named("Something else");
  await expect(title).toHaveValue("My own");
  await title.press("Enter");

  await tab(page, "My notes");
  await page.getByRole("textbox", { name: "My notes" }).fill("the pump leaks");
  await named("New note");
  await nav.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "Name it" }).click();
  await expect(page.getByRole("status")).toHaveText("1 note has a new title.");
  await listed("Pump repairs");
});

test("details: what the calendar says about a note, and linking it by hand", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?demo");
  await page.getByRole("button", { name: /^Roadmap planning/ }).last().click();
  const details = page.getByRole("complementary", { name: "Meeting details" });
  await expect(details).toContainText(/Planned 12:30\sAM – 1:15\sAM/);
  await expect(details).toContainText("Ran 13 min over");
  await expect(details).toContainText("Google Meet");
  await expect(details).toContainText("Room 4");
  const people = details.getByRole("region", { name: "People" });
  // Who was heard isn't listed again as invited.
  await expect(people.locator(".prop")).toHaveText([/Me$/, /Maya\s*Accepted/, /Luis\s*Accepted/, /Ana\s*Declined/, /Sam Lee\s*No answer/]);
  await expect(people).toContainText("Organized by Maya");
  await expect(details.getByRole("region", { name: "Agenda" })).toContainText("Who tells the customer");

  const link = details.getByRole("button", { name: /calendar event/i });
  await link.click();
  await page.getByRole("menuitem", { name: "Not about this event" }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("New note");
  await expect(details).not.toContainText("Room 4");
  await link.click();
  await page.getByRole("menuitemradio", { name: /Roadmap planning/ }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("Roadmap planning");
  await details.getByRole("button", { name: /Previous/ }).click();
  await expect(page.getByLabel("Note title")).toHaveValue("Budget review");
  expect(errors).toEqual([]);
});

test("transcript: the call's echo is taken out of a line already shown", async ({ page }) => {
  await page.goto("/");
  await newNote(page);
  await tab(page, "Transcript");
  const transcript = page.getByRole("region", { name: "Transcript" });
  const send = (e: object) =>
    page.evaluate((e) => {
      const w = window as any;
      w.__mockLive({ meeting_id: w.__mockRecordingId(), ...e });
    }, e);
  for (const [start_ms, text] of [[5000, "Ship it on Friday. Is it ready?"], [6000, "Ship it on Friday then."]])
    await send({ type: "transcript", channel: "mic", speaker: null, start_ms, end_ms: 7000, text, is_final: true });
  await expect(transcript.getByText("Ship it on Friday")).toHaveCount(2);
  await send({ type: "trimmed", start_ms: 5000, text: "Is it ready?" });
  await send({ type: "trimmed", start_ms: 6000, text: "" });
  await expect(transcript.getByText("Ship it on Friday")).toHaveCount(0);
  await expect(transcript.getByText("Is it ready?")).toBeVisible();
});

test("speakers: name a voice from the guest list or by typing, for the whole meeting", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await newNote(page);
  await tab(page, "Transcript");
  const transcript = page.getByRole("region", { name: "Transcript" });
  const names = transcript.locator(".tline__who");
  await expect(names).toHaveText(["Them", "Me"]);
  await expect(transcript.getByText("pricing is my main question.")).toBeVisible();

  // A second voice: numbered, and each can be named.
  const say = (speaker: string, at: number, text: string) =>
    page.evaluate(
      ([speaker, at, text]) => {
        const w = window as any;
        w.__mockLive({
          type: "transcript", meeting_id: w.__mockRecordingId(), channel: "system", speaker,
          start_ms: at, end_ms: Number(at) + 300, text, is_final: true,
        });
      },
      [speaker, at, text] as const,
    );
  await say("speaker_1", 2000, "I can send the numbers.");
  await say("speaker_0", 3000, "Great, thank you.");
  await expect(names).toHaveText(["Speaker 1", "Me", "Speaker 2", "Speaker 1"]);

  await names.first().getByRole("button").click();
  const menu = page.getByRole("dialog", { name: "Who is Speaker 1?" });
  await expect(menu.getByRole("textbox", { name: "Name" })).toBeFocused();
  await expect(menu.getByRole("button")).toHaveText(["Dana"]); // only who was invited
  await menu.getByRole("button", { name: "Dana" }).click();
  await expect(menu).toHaveCount(0);
  await expect(names).toHaveText(["Dana", "Me", "Speaker 2", "Dana"]);

  // Someone who wasn't invited: known people are offered, new names added.
  await names.nth(2).getByRole("button").click();
  await page.keyboard.type("pri");
  await expect(page.getByRole("dialog").getByRole("button")).toHaveText(["Priya Shah", "Add “pri”"]);
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Sam");
  await page.keyboard.press("Enter");
  await expect(names).toHaveText(["Dana", "Me", "Sam", "Dana"]);

  await names.nth(2).getByRole("button").click();
  await page.getByRole("button", { name: "Remove name" }).click();
  await expect(names).toHaveText(["Dana", "Me", "Speaker 2", "Dana"]);
  expect(errors).toEqual([]);
});

test("speakers: the only guest is named during the call, also without voice numbers", async ({ page }) => {
  const errors = watchErrors(page);
  await page.addInitScript(() => ((window as any).__mockOneGuest = "Dana"));
  await page.goto("/");
  await newNote(page);
  await tab(page, "Transcript");
  const transcript = page.getByRole("region", { name: "Transcript" });
  await expect(transcript.getByText("pricing is my main question.")).toBeVisible();
  await expect(transcript.locator(".tline__who")).toHaveText(["Dana", "Me"]);
  expect(errors).toEqual([]);
});
