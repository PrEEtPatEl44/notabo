import { expect, test, type Page } from "@playwright/test";

// Fail on any console error or unhandled exception in the page.
function watchErrors(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  return errors;
}

test("home shows empty states and asks to connect a server", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Home" })).toBeVisible();
  await expect(page.getByText("No upcoming meetings")).toBeVisible();
  await expect(page.getByText("No notes yet")).toBeVisible();
  await expect(page.getByText("Connect your Porridge server")).toBeVisible();
  expect(errors).toEqual([]);
});

test("sidebar navigates between pages", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  const nav = page.getByRole("navigation", { name: "Main" });
  for (const name of ["Customer calls", "People", "Recipes", "Settings", "Home"]) {
    await nav.getByRole("button", { name }).click();
    await expect(nav.getByRole("button", { name })).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
  }
  expect(errors).toEqual([]);
});

test("new note opens the note page with the live pill", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "New note" }).click();
  await expect(page.getByRole("heading", { name: "New note" })).toBeVisible();
  const pill = page.getByRole("button", { name: "Start" });
  await pill.click();
  await expect(page.getByRole("button", { name: "Transcribing" })).toHaveAttribute("aria-pressed", "true");
});

test("settings: connect a server, sign in with Google, test the connection", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Open Settings" }).click();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();

  // Defaults the user chose: GPT-6 Sol for chat and notes, Deepgram nova-3.
  await expect(page.getByLabel("Chat", { exact: true })).toHaveValue("openai/gpt-6-sol");
  await expect(page.getByLabel("Notes", { exact: true })).toHaveValue("openai/gpt-6-sol");
  await expect(page.getByLabel("Model", { exact: true })).toHaveValue("nova-3");

  // Testing before anything is set explains what's missing.
  await page.getByRole("button", { name: "Test connection" }).click();
  const results = page.getByRole("list", { name: "Connection test results" });
  await expect(results).toContainText("No server set");

  // Plain http to a remote host is refused; https is saved.
  const url = page.getByLabel("Server URL");
  await url.fill("http://porridge.example.com");
  await url.press("Enter");
  await expect(page.getByRole("alert")).toContainText("https://");
  await url.fill("https://porridge.example.com");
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
  await expect(page.getByText("Connect your Porridge server")).toHaveCount(0);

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
  await page.getByRole("switch", { name: /Stop transcribing/ }).uncheck({ force: true });
  const keep = page.getByRole("switch", { name: /Keep recordings/ });
  await expect(keep).not.toBeChecked();
  await keep.check({ force: true });
  const chat = page.getByLabel("Chat", { exact: true });
  await chat.fill("openai/gpt-6.2-sol");
  await chat.press("Enter");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();

  await nav.getByRole("button", { name: "Home" }).click();
  await nav.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByLabel("Chat", { exact: true })).toHaveValue("openai/gpt-6.2-sol");
  await expect(page.getByRole("switch", { name: /Stop transcribing/ })).not.toBeChecked();
  await expect(page.getByRole("switch", { name: /Keep recordings/ })).toBeChecked();
});
