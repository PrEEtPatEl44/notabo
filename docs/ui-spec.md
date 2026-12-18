# Porridge UI spec (from Granola, screen by screen)

This is the layout and component reference for Porridge's UI. It was written by looking at
Granola for Mac 7.971 in a 1040 × 1004 pt window. Sizes are in points (CSS px), rounded, and
measured from 2× screenshots.

The screenshots themselves stay in the git-ignored `reference/screens/`. Nothing from Granola's
bundle (code, fonts, icons, images) is copied. Real names, emails and meeting content from the
capture account are left out, and examples use placeholders.

**Colour:** Porridge does not copy Granola's colours exactly. It uses a simple light theme and a
simple dark theme (see [Themes](#themes)). Layout, spacing and components follow Granola.

## Contents

1. [Themes](#themes)
2. [Type and shape](#type-and-shape)
3. [App frame](#app-frame): window, title bar, sidebar
4. [Home](#home)
5. [Note](#note): enhanced notes, my notes, transcript, view menu
6. [Chat](#chat) and recipes
7. [Search palette](#search-palette)
8. [Connect](#connect)
9. [Customer calls](#customer-calls), person page, company page
10. [Settings](#settings)
11. [Shortcuts seen](#shortcuts-seen)
12. [Not captured yet](#not-captured-yet)
13. [Differences from the current app shell (PRE-53)](#differences-from-the-current-app-shell-pre-53)

## Themes

There are two themes plus "System", chosen in Settings › Preferences › Theme. The palette stays
small and semantic. Values are a starting point, not a match.

| Token | Light | Dark | Used for |
|---|---|---|---|
| `bg` | `#f8f7f3` (warm off-white) | `#2a2a2a` | Main content area |
| `sidebar` | `#f1f0ea` | `#212121` | Sidebar, settings nav |
| `surface` | `#ffffff` | `#353535` | Cards, composer, menus |
| `hover` | black 5% | white 5% | Row and button hover |
| `selected` | black 8% | white 8% | Active nav item, active tab |
| `text` | `#212121` | `#ececec` | Primary text |
| `muted` | `#72726e` | `#9e9e99` | Secondary text, labels, times |
| `ai-text` | `#818179` | `#a8a8a3` | AI-written note text (the user's own text uses `text`) |
| `border` | black 8% | white 8% | Card outlines, dashed row dividers |
| `accent` | `#5b6f00` (olive) | `#5b6f00` | Toggles on, focus ring, the mic speaker, links like "Reset" |
| `accent-soft` | `#e5eacd` | `#444728` | Banner header band, mic transcript bubble |
| `danger` | `#d9502f` | `#e95d3d` | Sign out, destructive actions |
| `button-primary` | `#212121` bg, white text | `#ececec` bg, dark text | "Connect now", "Share" |

**Speaker colours:** use a fixed set of 6 hues (olive for the mic, then blue, violet, rose,
teal, amber). A speaker label is the hue at full strength. A transcript bubble is the same hue at
about 15% over `bg`.

**Calendar colour:** event rows show a 3 pt bar in the calendar's own colour.

## Type and shape

| Role | Font | Size | Notes |
|---|---|---|---|
| Page title | Serif (display) | 30 | "Coming up", "Connect", "Preferences", note titles at 28 |
| Greeting | Serif | 30 | "Hi \<first name\>, ask anything" |
| Card heading | Serif | 18 | "Setup required", banner titles |
| Body / row title | Sans | 15 | Meeting titles, setting titles, note bullets (16 in notes) |
| Secondary | Sans | 13 | Attendees, descriptions, times, section labels |
| Small | Sans | 11 | Footer disclaimer, AM/PM suffix (small caps) |
| Date number | Serif | 26 | Day number in "Coming up" |

**Shapes:**
- Radius 16 for cards and settings groups.
- Radius 8 for icon wells and inputs.
- Radius 6 for avatars and logos, which are rounded squares.
- Buttons, chips, tabs, the composer and the ask bar are full pills.

**Heights:**
- Small buttons and chips are 28 pt.
- Toolbar pills are 32 pt.
- The ask bar and composer are 56 pt.

**Dividers:** rows inside a card are separated by 1 pt dashed lines. They are not solid.

**Shadows:** only on floating things (the ask bar, menus, the search palette, the banner). Use one
soft shadow of about 0 8 24, very low alpha.

## App frame

**Title bar** (44 pt, drags the window):
- The traffic lights sit at the left, centred at y 22.
- To their right, two 16 pt icon buttons: toggle sidebar and search.
- The main area has a back button at its top left. It is a pill with a "‹" and the icon of the
  page you came from (home, chat, people), about 42 × 28.
- Page actions sit at the top right as pills, for example "+ New note", "+ Add my calls" and
  "⚙ Settings".

**Sidebar** (about 192 pt wide, `sidebar` background, full height):
- **Nav items:** Home, Shared with me, Chat, Connect, Customer calls. Each row is 28 pt high on a
  29 pt pitch, with a 16 pt icon, a label at 14–15 and radius 8. The active row fills with
  `selected`.
- **"Spaces" label:** 13 muted, 24 pt above it.
- **Spaces:** each is a 20 pt rounded tile plus its name. "My notes" has a lock tile; team spaces
  have a coloured letter tile.
- **Bottom icon row:** five 16 pt icon buttons (recipes, customer calls, referrals, voice typing,
  trash), with a divider below.
- **Workspace switcher:** the last row, with a 20 pt workspace tile, the name and an up/down
  chevron.
- **When it collapses:** the note page hides the sidebar. Its content is full width, and the back
  pill shows a home icon.

**Content column:** about 620 pt wide, centred in the main area, with about 115 pt side margins at
this window size. Page titles start about 50 pt from the top of the window.

## Home

1. **Top right:** a "+ New note" pill.
2. **"Coming up" title row:** the title, with ‹ › arrows on the right to page through days.
3. **Coming-up card** (`surface`, radius 16, outlined):
   - It has one block per day, separated by dashed lines.
   - On the left of each block is the day number (serif 26), with the month above the weekday
     (13 / 12, muted). Today has a small red dot after the month.
   - On the right are the events. Each has a 3 pt calendar-colour bar, the title (15) and the time
     range (13, muted, small-caps AM/PM). Events sit on a 45 pt pitch.
4. **Optional promo banner:** a card (radius 16) with an image on the left, a serif title, a
   subtitle and a pill button. Porridge can leave this out.
5. **Meeting list, grouped by day:**
   - Day headers read "Today", "Yesterday", "Wed, Dec 16" (13, muted, medium).
   - Rows are on a 48 pt pitch. Each has:
     - a 28 pt avatar (the organiser's photo, or a doc-icon tile for notes with no other
       attendees);
     - the title (15, one line, ellipsis);
     - attendees (13, muted, "A, B & 3 others", or "Me");
     - the time, right-aligned (13).
   - Some rows have an "Add to ⟨space⟩ ✓ ✕" suggestion chip (28 pt pill, outlined) before the
     time.
6. **Floating ask bar:**
   - A 56 pt pill, about 670 pt wide and centred, 12 pt above the bottom, with a shadow.
   - The placeholder reads "Ask anything".
   - On the right is a suggested-recipe chip ("⧸ List recent todos").
   - The list scrolls underneath it.

## Note

**Top bar** (full width, no sidebar):
- Left: a back pill (‹ home).
- Right: "···" (more), a dark "🔒 Share" pill, and a dark square link button.

**Header:**
- The title is serif 28 and can be edited in place.
- Below it is a row of 32 pt pills:
  - a segmented control, `[✦ Enhanced ▾ | ❝ ]`: the left part picks the notes view, and the
    right part opens the transcript;
  - `[📅 Dec 17  👥 4]`: date and attendee count, which open details;
  - `[📁+]`: add to folder;
  - a "Resume" pill on the right, to start recording again.

**Enhanced notes body:**
- Headings are 16 semibold, with a muted "#" hanging in the left margin.
- Bullets are 16 with about 26 pt line spacing. Nested bullets use hollow circles.
- AI-written text is `ai-text` (grey). Anything the user typed stays `text`. This is Granola's key
  visual idea.
- At the end of the notes, a feedback bar reads "How do these notes feel? Good / Not good".

**Bottom:**
- The floating "Ask anything" bar, as on Home but white or `surface` without a recipe chip.
- Under it, a centred 11 pt muted line: "⟨App⟩ uses AI and can make mistakes."

**View menu** (from the "Enhanced ▾" pill; a popover, radius 12):
- My notes.
- Enhanced notes, with a regenerate icon on the right.
- A divider, then "Templates" with a search field and a list of templates (1 to 1, Customer:
  Discovery, Hiring, Stand-Up, Weekly Team Meeting).
- All templates…
- New template.
- Picking a template regenerates the notes with it.

**My notes (empty):** the placeholder reads "Write notes, or press '/' for templates".

**Transcript view:**
- The segmented control becomes `[✦ | ❝ Transcript]`.
- The right side shows copy and search icon buttons (32 pt circles) before "Resume".
- Each speaker turn has a label (14, in the speaker's colour) and then one or more bubbles.
- Bubbles are radius 10, with about 6 × 10 padding and a tinted background. Lines that follow from
  the same speaker stack with no label.
- The mic is labelled "⟨Name⟩'s mic" in `accent`.
- Timestamps (13, muted, "11:41") sit in a 50 pt left gutter, about once a minute.

## Chat

**Chat page:**
- A greeting in serif 30: "Hi ⟨first name⟩, ask anything".
- **Composer card** (`surface`, radius 16, about 80 pt high):
  - When focused it shows a 3 pt `accent-soft` ring.
  - The placeholder is an example question.
  - The bottom row holds attach (📎), a model picker ("GPT-6 Sol ▾") and a round mic button on
    the right.
- **"Connect your tools" row:** stacked tool icons, text, and a "Get started" pill.
- **"Recents":** a label, with "See all +" on the right. Rows are 40 pt: a doc-icon tile, the
  chat title, and the relative age ("1w") on the right.
- **"Recipes":** chips with a ⧸ icon and a label (28 pt outlined pills), plus "See all ›".

**Recipes popover:** typing "/" in any composer opens it.
- Header: "Recipes", with "Create recipe", "Browse all" and a close button.
- Rows: icon, title, a one-line description, and the usage count on the right.

## Search palette

It opens from the search icon in the title bar.
- A modal about 480 pt wide, sitting about 250 pt from the top, `surface` with a shadow.
- A 48 pt input: "Search people, folders, companies, or meetings".
- The first row is "+ New note", highlighted, with a `⇧⌘N` hint.
- Groups follow:
  - **Companies:** logo, name, and the domain right-aligned.
  - **Folders:** folder icon.
  - **People.**
  - Then meetings.

## Connect

**Header:**
- The title "Connect".
- Segmented tabs: "Connectors | My context".
- A search field ("Search connectors…") on the right.

**Sections**, each with a 17 heading and an optional 13 muted subtitle:
- **"Agents":** "Put your context to work in other apps". "More agents ›" sits on the right.
- "Popular with your team".
- "Granola essentials".
- "Recommended for you".
- "Sales & CRM".

**Items:** a 2-column grid.
- Each item has a 40 pt icon tile (radius 10, outlined), a name (15) and a subtitle (13 muted,
  "Used 7m ago" or a description).
- On the right is one of:
  - "Connect" or "Request" (outlined pills);
  - a ✓ for connected;
  - "··· ✓" for connected agents;
  - a green pill "✓ 1 of 2 connected".

For Porridge, "Agents" is where the MCP server lives (Claude, ChatGPT, …).

## Customer calls

**Top right:** "+ Add my calls" and "⚙ Settings" pills.

**Header:** the title, then a 15 muted description ("… auto-detects sales and customer calls at
⟨workspace⟩. Notes you have access to appear here.").

**Setup banner** (dismissable):
- A header band in `accent-soft` with a serif title, "Setup required", and an ✕.
- Inside, a white or `surface` card: a title, a description, and a dark primary pill
  ("Connect now").
- Porridge leaves out Salesforce, so it can skip this banner or reuse it for other setup.

**Composer:**
- A 56 pt pill: "Ask about your customer calls", with the model picker, attach and mic.
- Under it, recipe chips (plain text with a ⧸ icon) and "All recipes" on the right.

**Table controls:**
- Tabs "Companies | Notes | People": outlined pills with icons, the active one filled `selected`.
- On the right: a search icon and a filter segment ("All companies | Companies I met", or
  "Everyone | People I met").

**Companies table:**
- Columns: Company (32 pt logo, name, domain under it), People (20 pt avatars overlapping, "+3"),
  Notes (count), and Last note (time, sorted ↓).
- Rows are 50 pt with no dividers.

**People table:** Person (32 pt round avatar, name, email under it), Email (truncated), Notes and
Last note.

**Person page:**
- Header: a 32 pt avatar and the name (serif 30).
- Rows with icons: ✉ email and 🌐 domain.
- A composer ("Ask anything") with person recipes ("Prep next meeting", "List outstanding items").
- A divider.
- Tabs "All notes | My notes".
- The meeting list grouped by day, as on Home, with a shared-note badge on the avatar.

**Company page:** the same layout.
- Header: the logo and the domain in serif.
- Rows: 🌐 website and the known people.
- Recipes: "Gather product feedback", "Assess company health", "Prep next meeting".

## Settings

Settings swaps the sidebar for a settings nav. The title bar shows "Settings", centred and muted.

**Settings nav:**
- At the top, centred: a 32 pt avatar, the name (serif 17) and the email (13 muted).
- Items: Preferences, Profile, Calendar, Notifications, Connectors, Voice typing (with a "Beta"
  outlined chip), Import transcripts, Referrals, Get help.
- A "Workspace" label, then General, Members, Customer calls, Spaces.
- "Sign out" in `danger`, pinned to the bottom.

**Page layout:**
- The title is serif 30, with an optional 15 muted description under it.
- Then come sections. Each has a 14 muted label and a grouped card (radius 16, `surface`) whose
  rows are split by dashed lines.

**Setting row:** 64 pt minimum height, 16 pt padding.
- Optional 32 pt icon well on the left (radius 8, slightly tinted).
- A title (15) and a description (13 muted).
- One trailing control:
  - a toggle (31 × 20, `accent` when on, grey when off);
  - a select (outlined, radius 8, "Light ▾");
  - a text input (outlined, radius 8, about 180 pt wide);
  - an outlined pill button ("Import", "Generate CSV");
  - a status link ("Enabled ›", "Connected ›", "✓ Enabled" in `accent`).

**Pages captured:**

**Preferences**
- *General:* Live meeting indicator, Open at login, Reposition for meetings, Pause music when
  joining, Mission Control overlay.
- *Features:* Speaker tags (Enabled ›), Snapshots of shared screens, Sync mute with meeting app,
  Suggested follow-up emails.
- *Appearance:*
  - Theme: a select with System, Light and Dark, and a ✓ on the current choice. The menu opens
    over the select.
  - App icon: a row of icon tiles.

**Profile**
- *Account:* Email (read-only, with an avatar), Full name, Job title, LinkedIn username (an input
  with a "linkedin.com/in/" prefix).
- *Your company:* Company name, and a Company description textarea ("taken into account when
  summarizing").
- *Account management:* Import notes, Export historical data (Generate CSV).
- *Danger zone:* Delete my account (disabled when an organisation manages the account, with the
  reason shown).

**Calendar**
- *Display:* Show upcoming meetings in the menu bar; Show events with no participants.
- *Permissions:* Create events (✓ Enabled).
- *Visible calendars:* "Reset" on the right. Each row is a colour dot, the calendar name and a
  toggle.

**Notifications**
- *Meeting notifications:* Scheduled meetings (1 minute before); Auto-detected meetings. Under the
  latter, an indented "Don't notify me when a call is detected in these apps:" with an app
  multi-select.
- *Sharing notifications:* "↻ Reset to default". Each row has an Email / Off select.
- *Marketing emails:* one toggle.

**Connectors**
- *Integrations:* each row has a 32 pt logo, a name, a description, and a status ("Connected",
  "1/2 Connected") with ›.
- *API:* Personal API keys ›.
- A card for Import transcripts ›.

**What Porridge needs:**
- Preferences, with Porridge's own toggles and Theme.
- Profile: name and company description, used in prompts.
- Calendar.
- Notifications: detection prompts and per-app mute.
- Connectors: MCP and calendar.
- Porridge's existing Transcription and Models sections, using the same row and card components.

## Shortcuts seen

| Shortcut | Action |
|---|---|
| `⇧⌘N` | New note (shown in the search palette) |
| `/` in My notes | Template picker |
| `/` in a chat composer | Recipes popover |
| `Esc` | Close a popover or palette |

Other shortcuts were not visible in the UI and are not guessed here.

## Not captured yet

These need a live call or a fresh account, so they are deferred to the recording stories (PRE-60
and later):
- The live recording panel and the note while recording (audio bars, Pause / Stop).
- The "Meeting detected" notification and prompt.
- The live meeting indicator at the screen edge.
- Onboarding and permission screens.
- Shared with me.
- Hover states. Rows and buttons are assumed to take `hover`.

## Differences from the current app shell (PRE-53)

These are layout only, since colours are intentionally simple:

| | PRE-53 now | Granola (measured) | Suggestion |
|---|---|---|---|
| Sidebar width | 240 | about 192 | 200 |
| Content width | 680 | about 620 | 620 |
| Title bar height | 44 | 44 | keep |
| Page title | 28 | about 30 | 30 |
| Card radius | 12 (`--radius-lg`) | 16 | add a 16 card radius |
| Note page | sidebar visible | sidebar hidden, back pill to Home | hide the sidebar on the note page |
| Row dividers in cards | solid | dashed | dashed |
