# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users
One person who spends much of the day in Zoom and Google Meet calls on a Mac, often back to back, with a minute or two between them. They speak and hear more than one language (English and French).

## Product Purpose
Notabo listens to a call, writes down who said what, and turns it into notes. Outside a call it is opened for four jobs of equal weight: finding what was said, seeing what was promised to whom, getting ready for the next call, and asking questions across meetings. Success is not having to take notes, and never having to say "remind me what we agreed".

## Positioning
Both sides of the call are recorded on the Mac without a bot joining, and lines carry the real names of the people talking, taken from the meeting app. Notes link back to the exact lines they came from. The server is the user's own.

## Operating Context
- A small window floats beside the call while recording. The main window is hidden during calls and read between them.
- Google Calendar supplies the day's meetings.
- The Mac window is about 1200 by 800 and can be resized. Both light and dark appearance are used.

## Capabilities and Constraints
- Live transcript, written notes with sources, chat with citations, recipes (saved prompts), templates, search, reminders, detection of Zoom and Meet calls, optional saved audio, optional consent message.
- Names come from Google Meet today. Zoom names are not built yet, so voices can be unnamed ("Speaker 1").
- People, Customer calls and a list of follow-ups are not built. Do not show them as if they work.
- A Tauri app: React and TypeScript in a WebKit view, no network assets. Fonts are bundled.

## Brand Commitments
- The name is Notabo, Latin for "I will take note".
- The logo, colours and type are all open to change (confirmed 2026-12-22).
- It should look and work like Linear, colours included, with dark as the main theme (asked for on 2026-12-22, after more unusual layouts were turned down).
- It must not look like Granola: not its layout, not its page style. The earlier cream, brown and gold look was rejected.
- Few buttons and calm screens.
- Plain words. No code, fonts, icons, sounds or images from other products.

## Product Principles
1. What people said is the material. Everything else stays out of its way.
2. Always show who said it.
3. One obvious next action per screen.
4. Nothing on screen that does not work.

## Accessibility & Inclusion
Text contrast of at least 4.5:1, full keyboard use, and reduced motion respected.
