//! Google Meet's in-call chat and tiles, in a browser (English UI). Browsers show only
//! the page of each window's front tab, so the call has to be the front tab
//! of its window; the window itself can be behind others.

use super::{Failure, Node, Patience, Stage, find, find_skipping, retry};

const LIMIT: usize = 6000;
const NOT_IN_FRONT: &str = "The Google Meet tab isn't in front in its window.";

/// A web page that is a Meet call: `https://meet.google.com/abc-defg-hij`.
/// The address decides, not the title, so another site can't pass for Meet.
fn is_call_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://meet.google.com/") else {
        return false;
    };
    let code = rest.split(['?', '#', '/']).next().unwrap_or_default();
    let parts: Vec<&str> = code.split('-').collect();
    parts.iter().map(|p| p.len()).eq([3, 4, 3])
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_lowercase()))
}

fn is_button(n: &impl Node, label: &str) -> bool {
    n.role() == "AXButton" && n.label().trim() == label
}

/// Pages at a call's address that are in front in their window.
fn pages<N: Node>(browser: &N) -> Vec<N> {
    browser
        .children()
        .into_iter()
        .filter(|w| w.role() == "AXWindow")
        .filter_map(|w| {
            // Other pages in the window (side bars) aren't searched.
            find_skipping(
                &w,
                LIMIT,
                |n| n.role() == "AXWebArea",
                |n| n.role() == "AXWebArea" && is_call_url(&n.url()),
            )
        })
        .collect()
}

/// The pages of joined calls ("Ready to join?" has no "Leave call").
pub fn calls<N: Node>(browser: &N) -> Vec<N> {
    pages(browser)
        .into_iter()
        .filter(|page| find(page, LIMIT, |n| is_button(n, "Leave call")).is_some())
        .collect()
}

/// What can be seen of a Meet call right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Joined,
    /// "Ready to join?", or waiting for the host to let you in.
    Lobby,
    /// No Meet page in front in any window.
    Hidden,
}

pub fn look<N: Node>(browser: &N) -> Look {
    if !calls(browser).is_empty() {
        Look::Joined
    } else if !pages(browser).is_empty() {
        Look::Lobby
    } else {
        Look::Hidden
    }
}

/// Time between looks while waiting to join.
pub const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Looks before saying what it's waiting for: 2 minutes in the lobby, 20
/// seconds hidden.
const LOBBY_LOOKS: u32 = 60;
const HIDDEN_LOOKS: u32 = 10;
const NOT_JOINED: &str = "Notabo can't see that you've joined the call yet. \
     If you have, set Google Meet's language to English.";
/// Times to try a call whose chat can't be found.
const CHAT_TRIES: u32 = 3;

/// Waits for the call to be joined and in front: Meet already uses the mic in
/// its lobby, so a note can start before the call does, and the call can be
/// behind another tab. False if `wanted` turned false meanwhile (the note
/// stopped): then nothing should be posted. `tell` hears what it's waiting for
/// when that takes long.
fn wait_to_join(
    mut look: impl FnMut() -> Look,
    wanted: impl Fn() -> bool,
    mut pause: impl FnMut(),
    mut tell: impl FnMut(Failure),
) -> bool {
    let (mut lobby, mut hidden) = (0, 0);
    while wanted() {
        let reason = match look() {
            Look::Joined => return true,
            Look::Lobby => {
                lobby += 1;
                hidden = 0;
                (lobby == LOBBY_LOOKS).then_some(NOT_JOINED)
            }
            Look::Hidden => {
                hidden += 1;
                (hidden == HIDDEN_LOOKS).then_some(NOT_IN_FRONT)
            }
        };
        if let Some(reason) = reason {
            tell(Failure {
                stage: Stage::FindMeeting,
                reason: reason.into(),
            });
        }
        pause();
    }
    false
}

/// Posts `message` as soon as the call is joined and in front, for as long as
/// it's `wanted`. `Ok(false)` if it wasn't any more. Only tries again while
/// nothing has been typed, so the message can't be sent twice.
pub fn post_when_joined<N: Node>(
    browser: &N,
    message: &str,
    p: Patience,
    wanted: impl Fn() -> bool,
    mut pause: impl FnMut(),
    mut tell: impl FnMut(Failure),
) -> Result<bool, Failure> {
    let mut tries = 0;
    while wait_to_join(|| look(browser), &wanted, &mut pause, &mut tell) {
        match post(browser, message, p) {
            Ok(()) => return Ok(true),
            // Its tab went behind another, or a second call is open.
            Err(f) if f.stage == Stage::FindMeeting => tell(f),
            Err(f) if matches!(f.stage, Stage::OpenChat | Stage::FindInput) => {
                tries += 1;
                if tries >= CHAT_TRIES {
                    return Err(f);
                }
            }
            Err(f) => return Err(f),
        }
        pause();
    }
    Ok(false)
}

/// The open chat panel: the side panel headed "In-call messages".
fn chat_panel<N: Node>(page: &N) -> Option<N> {
    let panel = find(page, LIMIT, |n| {
        n.role() == "AXGroup" && n.label().trim() == "Side panel"
    })?;
    find(&panel, LIMIT, |n| {
        n.role() == "AXHeading" && n.label().trim() == "In-call messages"
    })
    .map(|_| panel)
}

fn is_input(n: &impl Node) -> bool {
    n.role() == "AXTextArea" && n.label().trim() == "Send a message"
}

/// People in the call, if the People panel is open ("Contributors 3").
pub fn participants<N: Node>(browser: &N) -> Option<u32> {
    let page = calls(browser).into_iter().next()?;
    let b = find(&page, LIMIT, |n| {
        n.role() == "AXButton" && n.label().trim().starts_with("Contributors ")
    })?;
    b.label().trim().rsplit(' ').next()?.parse().ok()
}

/// The CSS classes that mark things in a call's page. Google can rename them at
/// any time, so the server can send new ones (`NOTABO_MEET_MARKERS`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Markers {
    /// Someone's tile.
    pub tile: String,
    /// The user's own tile.
    pub own_tile: String,
    /// On a tile's outermost element while that person is talking.
    pub talking: String,
}

impl Default for Markers {
    fn default() -> Self {
        Self {
            tile: "dkjMxf".into(),
            own_tile: "aGWPv".into(),
            talking: "kssMZb".into(),
        }
    }
}

fn has_class(n: &impl Node, class: &str) -> bool {
    n.classes().iter().any(|c| c == class)
}

/// Whether a call's page is in front in one of the browser's windows.
pub fn in_front<N: Node>(browser: &N) -> bool {
    !pages(browser).is_empty()
}

/// Someone else's tile in the call.
pub struct Tile<N> {
    pub name: String,
    node: N,
}

impl<N: Node> Tile<N> {
    /// Whether they're talking now; `None` if the tile is gone.
    pub fn talking(&self, m: &Markers) -> Option<bool> {
        let classes = self.node.classes();
        let has = |class: &str| classes.iter().any(|c| c == class);
        has(&m.tile).then(|| has(&m.talking))
    }
}

/// Everyone else's tile in the call that's in front in its window. `None` if
/// there's no such call, or two: then it isn't clear which is being recorded.
///
/// `me` remembers the user's own name, for layouts that show the user's tile
/// like everyone else's. It's only used when their own tile isn't on the page,
/// since someone else can have the same name.
pub fn others<N: Node>(browser: &N, m: &Markers, me: &mut Option<String>) -> Option<Vec<Tile<N>>> {
    let mut calls = pages(browser).into_iter().filter_map(|p| tiles(&p, m));
    let (mut others, own) = calls.next()?;
    if calls.next().is_some() {
        return None;
    }
    if own.is_some() {
        *me = own;
    } else if let Some(me) = me {
        others.retain(|t| t.name != *me);
    }
    Some(others)
}

/// The others' tiles in a page, and the name on the user's own. `None` if the
/// page has neither.
fn tiles<N: Node>(page: &N, m: &Markers) -> Option<(Vec<Tile<N>>, Option<String>)> {
    let (mut others, mut own, mut found) = (Vec::new(), None, false);
    let mut stack = vec![page.clone()];
    let mut seen = 0;
    while let Some(n) = stack.pop() {
        seen += 1;
        if seen > LIMIT {
            break;
        }
        let classes = n.classes();
        let has = |class: &str| classes.iter().any(|c| c == class);
        let mine = has(&m.own_tile);
        if !mine && !has(&m.tile) {
            stack.extend(n.children());
            continue;
        }
        found = true;
        let name = tile_name(&n);
        if mine || find(&n, LIMIT, |n| has_class(n, &m.own_tile)).is_some() {
            own = own.or(name);
        } else if let Some(name) = name {
            others.push(Tile { name, node: n });
        }
    }
    found.then_some((others, own))
}

/// The name on a tile: its first text.
fn tile_name(tile: &impl Node) -> Option<String> {
    let clean = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = find(tile, LIMIT, |n| {
        n.role() == "AXStaticText" && !clean(n.value()).is_empty()
    })?;
    Some(clean(text.value()).chars().take(80).collect())
}

/// Posts `message` in the chat of the Meet call open in `browser`, then
/// closes the chat again if it was closed. Never overwrites a draft.
pub fn post<N: Node>(browser: &N, message: &str, p: Patience) -> Result<(), Failure> {
    let started = std::time::Instant::now();
    let open = retry(Stage::FindMeeting, p, NOT_IN_FRONT, || {
        let c = calls(browser);
        (!c.is_empty()).then_some(c)
    })?;
    let [page] = open.as_slice() else {
        return Err(Failure {
            stage: Stage::FindMeeting,
            reason: "More than one Google Meet call is open.".into(),
        });
    };

    let toggle = |page: &N| {
        // Its name can go on ("…, 2 new messages").
        find(page, LIMIT, |n| {
            n.role() == "AXButton" && n.label().trim().starts_with("Chat with everyone")
        })
        .is_some_and(|b| b.press())
    };
    let was_open = chat_panel(page).is_some();
    if !was_open {
        retry(
            Stage::OpenChat,
            p,
            "Couldn't open Google Meet's chat.",
            || toggle(page).then_some(()),
        )?;
    }
    let result = retry(
        Stage::FindInput,
        p,
        "Google Meet's chat box didn't appear.",
        || find(&chat_panel(page)?, LIMIT, is_input),
    )
    .and_then(|input| {
        if started.elapsed() > p.within {
            return Err(Failure {
                stage: Stage::FindInput,
                reason: "Google Meet took too long to respond; not posting late.".into(),
            });
        }
        send(page, &input, message, p)
    });
    // The button toggles, so only press it while the chat is showing.
    if !was_open && chat_panel(page).is_some() {
        toggle(page);
    }
    result
}

fn send<N: Node>(page: &N, input: &N, message: &str, p: Patience) -> Result<(), Failure> {
    let fail = |stage, reason: &str| {
        Err(Failure {
            stage,
            reason: reason.into(),
        })
    };
    if !input.enabled() {
        return fail(Stage::Type, "The host has turned off chat in this call.");
    }
    if !input.value().trim().is_empty() {
        return fail(
            Stage::Type,
            "There's a draft in Google Meet's chat box; not replacing it.",
        );
    }
    retry(
        Stage::Type,
        p,
        "Couldn't type into Google Meet's chat box.",
        || (input.set_value(message) && input.value() == message).then_some(()),
    )?;
    let sent = retry(
        Stage::Send,
        p,
        "Google Meet's Send button didn't work.",
        || {
            let b = find(&chat_panel(page)?, LIMIT, |n| {
                is_button(n, "Send a message") && n.enabled()
            })?;
            b.press().then_some(())
        },
    )
    .and_then(|()| {
        retry(
            Stage::Verify,
            p,
            "The message didn't show up in Google Meet's chat.",
            || {
                let panel = chat_panel(page)?;
                let shown = find_skipping(&panel, LIMIT, is_input, |n| {
                    n.role() == "AXStaticText" && begins(message, &n.value())
                });
                (shown.is_some() && input.value().trim().is_empty()).then_some(())
            },
        )
    });
    if sent.is_err() && input.value() == message {
        // Don't leave our text sitting in their chat box.
        input.set_value("");
    }
    sent
}

/// `text` is the message, or the first stretch of it: Meet splits a message
/// at links and line breaks.
fn begins(message: &str, text: &str) -> bool {
    let (message, text) = (message.trim(), text.trim());
    text == message || (text.chars().count() >= 12 && message.starts_with(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    const CALL: &str = "https://meet.google.com/abc-defg-hij?authuser=0";

    /// A browser with a Meet call, as its Accessibility tree looks (labels
    /// from a real dump, Brave 159 on macOS 27).
    struct World {
        /// The address of each window's front tab.
        windows: Vec<&'static str>,
        joined: bool,
        chat_open: bool,
        chat_allowed: bool,
        opens: bool,
        unread: bool,
        send_works: bool,
        draft: String,
        sent: Vec<String>,
        /// A box with the same label on some other site.
        other_box: String,
        presses: Vec<&'static str>,
    }

    impl Default for World {
        fn default() -> Self {
            Self {
                windows: vec!["https://example.com/", CALL],
                joined: true,
                chat_open: false,
                chat_allowed: true,
                opens: true,
                unread: false,
                send_works: true,
                draft: String::new(),
                sent: vec![],
                other_box: String::new(),
                presses: vec![],
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Id {
        App,
        Window(usize),
        Page(usize),
        OtherLeave,
        OtherBox,
        Side,
        Heading,
        InputWrap,
        Input,
        Send,
        Row(usize),
        Leave,
        Toggle,
    }

    #[derive(Clone)]
    struct Fake(Rc<RefCell<World>>, Id);

    impl Node for Fake {
        fn role(&self) -> String {
            match self.1 {
                Id::App => "AXApplication",
                Id::Window(_) => "AXWindow",
                Id::Page(_) => "AXWebArea",
                Id::Side | Id::InputWrap => "AXGroup",
                Id::Heading => "AXHeading",
                Id::Input | Id::OtherBox => "AXTextArea",
                Id::Send | Id::Leave | Id::Toggle | Id::OtherLeave => "AXButton",
                Id::Row(_) => "AXStaticText",
            }
            .into()
        }
        fn title(&self) -> String {
            match self.1 {
                // Any site can call itself this.
                Id::Window(_) | Id::Page(_) => "Meet – abc-defg-hij",
                Id::Side => "Side panel",
                Id::Heading => "In-call messages",
                Id::Input | Id::Send | Id::OtherBox => "Send a message",
                Id::Leave | Id::OtherLeave => "Leave call",
                Id::Toggle if self.0.borrow().unread => "Chat with everyone, 2 new messages",
                Id::Toggle => "Chat with everyone",
                _ => "",
            }
            .into()
        }
        fn description(&self) -> String {
            String::new()
        }
        fn url(&self) -> String {
            match self.1 {
                Id::Page(i) => self.0.borrow().windows[i].into(),
                _ => String::new(),
            }
        }
        fn value(&self) -> String {
            let w = self.0.borrow();
            match self.1 {
                Id::Input => w.draft.clone(),
                Id::OtherBox => w.other_box.clone(),
                Id::Row(i) => w.sent[i].clone(),
                _ => String::new(),
            }
        }
        fn enabled(&self) -> bool {
            let w = self.0.borrow();
            match self.1 {
                Id::Input => w.chat_allowed,
                Id::Send => !w.draft.is_empty(),
                _ => true,
            }
        }
        fn children(&self) -> Vec<Self> {
            let w = self.0.borrow();
            let ids: Vec<Id> = match self.1 {
                Id::App => (0..w.windows.len()).map(Id::Window).collect(),
                Id::Window(i) => vec![Id::Page(i)],
                Id::Page(i) if !is_call_url(w.windows[i]) => vec![Id::OtherLeave, Id::OtherBox],
                Id::Page(_) => {
                    let mut v = vec![Id::Side, Id::Toggle];
                    if w.joined {
                        v.push(Id::Leave);
                    }
                    v
                }
                Id::Side if w.chat_open => {
                    let mut v = vec![Id::Heading];
                    v.extend((0..w.sent.len()).map(Id::Row));
                    v.extend([Id::InputWrap, Id::Send]);
                    v
                }
                Id::InputWrap => vec![Id::Input],
                _ => vec![],
            };
            ids.into_iter().map(|i| Fake(self.0.clone(), i)).collect()
        }
        fn press(&self) -> bool {
            let mut w = self.0.borrow_mut();
            match self.1 {
                Id::Toggle => {
                    w.presses.push("toggle");
                    w.chat_open = !w.chat_open && w.opens;
                }
                Id::Send => {
                    w.presses.push("send");
                    if w.send_works && !w.draft.is_empty() {
                        let d = std::mem::take(&mut w.draft);
                        // Meet shows each line as its own text.
                        w.sent.extend(d.split('\n').map(String::from));
                    }
                }
                _ => return false,
            }
            true
        }
        fn set_value(&self, value: &str) -> bool {
            let mut w = self.0.borrow_mut();
            match self.1 {
                Id::Input => w.draft = value.into(),
                Id::OtherBox => w.other_box = value.into(),
                _ => return false,
            }
            true
        }
    }

    const MSG: &str = "Hi all, I'm using Notabo to transcribe this meeting for my notes.";
    const QUICK: Patience = Patience {
        attempts: 3,
        pause: Duration::ZERO,
        within: Duration::from_secs(60),
    };

    fn meet(w: World) -> (Rc<RefCell<World>>, Fake) {
        let w = Rc::new(RefCell::new(w));
        (w.clone(), Fake(w, Id::App))
    }

    #[test]
    fn opens_the_chat_posts_and_closes_it_again() {
        let (w, app) = meet(World::default());
        assert_eq!(post(&app, MSG, QUICK), Ok(()));
        let w = w.borrow();
        assert_eq!(w.sent, [MSG]);
        assert!(!w.chat_open, "left as it was");
        assert_eq!(w.presses, ["toggle", "send", "toggle"]);
        assert!(w.other_box.is_empty(), "other sites are never touched");
    }

    #[test]
    fn leaves_an_open_chat_open() {
        let (w, app) = meet(World {
            chat_open: true,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK), Ok(()));
        assert!(w.borrow().chat_open);
        assert_eq!(w.borrow().presses, ["send"]);
    }

    #[test]
    fn only_a_joined_call_on_meets_own_address_counts() {
        for windows in [
            vec![],
            vec!["https://example.com/"],
            vec!["https://meet.google.com.example.com/abc-defg-hij"],
            vec!["https://example.com/?u=https://meet.google.com/abc-defg-hij"],
            vec!["https://meet.google.com/landing"],
        ] {
            let (w, app) = meet(World {
                windows: windows.clone(),
                ..World::default()
            });
            let e = post(&app, MSG, QUICK).unwrap_err();
            assert_eq!(e.stage, Stage::FindMeeting, "{windows:?}");
            assert!(w.borrow().other_box.is_empty() && w.borrow().presses.is_empty());
        }
        // Still on the "Ready to join?" page.
        let (w, app) = meet(World {
            joined: false,
            ..World::default()
        });
        assert_eq!(
            post(&app, MSG, QUICK).unwrap_err().stage,
            Stage::FindMeeting
        );
        assert!(w.borrow().presses.is_empty());
    }

    #[test]
    fn two_calls_at_once_are_not_guessed_between() {
        let (w, app) = meet(World {
            windows: vec![CALL, "https://meet.google.com/xyz-abcd-efg"],
            ..World::default()
        });
        let e = post(&app, MSG, QUICK).unwrap_err();
        assert!(e.reason.contains("More than one"), "{e}");
        assert!(w.borrow().presses.is_empty());
    }

    #[test]
    fn never_replaces_a_draft() {
        let (w, app) = meet(World {
            draft: "hang on".into(),
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::Type);
        let w = w.borrow();
        assert_eq!(w.draft, "hang on");
        assert!(w.sent.is_empty() && !w.chat_open);
    }

    #[test]
    fn says_so_when_the_host_turned_chat_off() {
        let (w, app) = meet(World {
            chat_allowed: false,
            ..World::default()
        });
        let e = post(&app, MSG, QUICK).unwrap_err();
        assert!(e.reason.contains("host"), "{e}");
        assert!(w.borrow().draft.is_empty() && !w.borrow().chat_open);
    }

    #[test]
    fn a_failed_send_clears_our_text_and_says_so() {
        let (w, app) = meet(World {
            send_works: false,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::Verify);
        let w = w.borrow();
        assert!(w.draft.is_empty() && !w.chat_open);
    }

    #[test]
    fn a_chat_that_never_opens_is_a_clean_failure() {
        let (w, app) = meet(World {
            opens: false,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::FindInput);
        assert_eq!(w.borrow().presses, ["toggle"], "not pressed back and forth");
    }

    #[test]
    fn a_message_split_over_lines_counts_as_shown() {
        let (w, app) = meet(World::default());
        let msg = "I'm using Notabo to take notes.\nAsk me anything about it.";
        assert_eq!(post(&app, msg, QUICK), Ok(()));
        assert_eq!(w.borrow().sent.len(), 2);
        assert!(!begins(msg, "I'm"), "too short to tell");
        assert!(!begins(msg, "Something else entirely"));
    }

    #[test]
    fn looks_tell_joined_lobby_and_hidden_apart() {
        let (_, app) = meet(World::default());
        assert_eq!(look(&app), Look::Joined);
        let (_, app) = meet(World {
            joined: false,
            ..World::default()
        });
        assert_eq!(look(&app), Look::Lobby);
        let (_, app) = meet(World {
            windows: vec!["https://example.com/"],
            ..World::default()
        });
        assert_eq!(look(&app), Look::Hidden);
    }

    /// Runs `wait_to_join` over scripted looks (the last one repeats), with
    /// the note stopping after `stop_after` looks. Returns whether it was
    /// joined, the looks taken, and what it said meanwhile.
    fn wait(looks: &[Look], stop_after: usize) -> (bool, usize, Vec<String>) {
        let taken = std::cell::Cell::new(0);
        let mut told = vec![];
        let joined = wait_to_join(
            || {
                let i = taken.get();
                taken.set(i + 1);
                looks[i.min(looks.len() - 1)]
            },
            || taken.get() < stop_after,
            || {},
            |f| told.push(f.reason),
        );
        (joined, taken.get(), told)
    }

    #[test]
    fn waits_until_joined_for_as_long_as_the_note_goes_on() {
        use Look::*;
        assert_eq!(wait(&[Joined], 999), (true, 1, vec![]));
        assert_eq!(
            wait(&[Hidden, Lobby, Lobby, Joined], 999),
            (true, 4, vec![])
        );
        assert_eq!(wait(&[Lobby], 5), (false, 5, vec![]), "the note stopped");
        // It says what it's waiting for once, and goes on.
        assert_eq!(wait(&[Lobby], 999), (false, 999, vec![NOT_JOINED.into()]));
        let mut looks = vec![Hidden; 500];
        looks.push(Joined);
        assert_eq!(wait(&looks, 999), (true, 501, vec![NOT_IN_FRONT.into()]));
    }

    /// Runs `post_when_joined`, changing the call by `change` at each pause
    /// (numbered from 1), for at most 50 of them.
    fn post_later(
        w: World,
        change: impl Fn(usize, &mut World),
    ) -> (Rc<RefCell<World>>, Result<bool, Failure>, Vec<String>) {
        let (w, app) = meet(w);
        let pauses = std::cell::Cell::new(0);
        let mut told = vec![];
        let r = post_when_joined(
            &app,
            MSG,
            QUICK,
            || pauses.get() < 50,
            || {
                pauses.set(pauses.get() + 1);
                change(pauses.get(), &mut w.borrow_mut());
            },
            |f| told.push(f.reason),
        );
        (w, r, told)
    }

    #[test]
    fn posts_once_the_tab_comes_to_the_front() {
        let behind = World {
            windows: vec!["https://example.com/"],
            ..World::default()
        };
        let (w, r, told) = post_later(behind, |n, w| {
            if n == 40 {
                w.windows = vec![CALL];
            }
        });
        assert_eq!(r, Ok(true));
        assert_eq!(told, [NOT_IN_FRONT]);
        assert_eq!(w.borrow().sent, [MSG], "once");
    }

    #[test]
    fn waits_for_a_second_call_to_close() {
        let two = World {
            windows: vec![CALL, "https://meet.google.com/xyz-abcd-efg"],
            ..World::default()
        };
        let (w, r, told) = post_later(two, |n, w| {
            if n == 3 {
                w.windows.pop();
            }
        });
        assert_eq!(r, Ok(true));
        assert!(told[0].contains("More than one"));
        assert_eq!(w.borrow().sent, [MSG]);
    }

    #[test]
    fn a_chat_that_opens_late_still_gets_the_message() {
        let stuck = || World {
            opens: false,
            ..World::default()
        };
        let (w, r, _) = post_later(stuck(), |_, w| w.opens = true);
        assert_eq!((r, w.borrow().sent.len()), (Ok(true), 1));
        let (_, r, _) = post_later(stuck(), |_, _| {});
        assert_eq!(r.unwrap_err().stage, Stage::FindInput);
    }

    #[test]
    fn nothing_is_tried_again_once_it_may_have_been_sent() {
        let broken = World {
            send_works: false,
            ..World::default()
        };
        let (w, r, _) = post_later(broken, |_, w| w.send_works = true);
        assert_eq!(r.unwrap_err().stage, Stage::Verify);
        assert!(w.borrow().sent.is_empty());
    }

    #[test]
    fn finds_the_chat_when_it_has_new_messages() {
        let (w, app) = meet(World {
            unread: true,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK), Ok(()));
        assert!(!w.borrow().chat_open, "left as it was");
    }

    #[test]
    fn never_posts_late() {
        let (w, app) = meet(World::default());
        let slow = Patience {
            within: Duration::ZERO,
            ..QUICK
        };
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(post(&app, MSG, slow).unwrap_err().stage, Stage::FindInput);
        assert!(w.borrow().sent.is_empty() && !w.borrow().chat_open);
    }

    /// A page element for the tile tests: role, text, classes, children.
    #[derive(Clone)]
    struct El(&'static str, String, Rc<RefCell<String>>, Vec<El>);

    impl Node for El {
        fn role(&self) -> String {
            self.0.into()
        }
        fn title(&self) -> String {
            String::new()
        }
        fn description(&self) -> String {
            String::new()
        }
        fn value(&self) -> String {
            self.1.clone()
        }
        fn url(&self) -> String {
            self.1.clone()
        }
        fn classes(&self) -> Vec<String> {
            let classes = self.2.borrow();
            classes.split_whitespace().map(String::from).collect()
        }
        fn enabled(&self) -> bool {
            true
        }
        fn children(&self) -> Vec<Self> {
            self.3.clone()
        }
        fn press(&self) -> bool {
            panic!("reading only")
        }
        fn set_value(&self, _: &str) -> bool {
            panic!("reading only")
        }
    }

    fn el(role: &'static str, text: &str, classes: &str, children: Vec<El>) -> El {
        El(
            role,
            text.into(),
            Rc::new(RefCell::new(classes.into())),
            children,
        )
    }

    /// Nested the way Meet does it. The sound meter inside a tile uses the
    /// talking class too, a little earlier than the tile itself.
    fn tile(name: &str, classes: &str) -> El {
        let text = el("AXStaticText", name, "", vec![]);
        let meter = el("AXGroup", "", "lH9pqf kssMZb", vec![]);
        el(
            "AXGroup",
            "",
            classes,
            vec![
                el("AXStaticText", " ", "", vec![]),
                el("AXGroup", "", "XEazBc", vec![text]),
                meter,
            ],
        )
    }

    fn browser_with(pages: Vec<(&str, Vec<El>)>) -> El {
        let window = |(url, tiles): (&str, Vec<El>)| {
            let page = el(
                "AXWebArea",
                url,
                "",
                vec![el("AXGroup", "", "axUSnc", tiles)],
            );
            el("AXWindow", "", "", vec![page])
        };
        el(
            "AXApplication",
            "",
            "",
            pages.into_iter().map(window).collect(),
        )
    }

    #[test]
    fn the_marked_tile_is_who_is_talking() {
        let m = Markers::default();
        let (ada, dana) = (tile("Ada  Lovelace\n", "dkjMxf x"), tile("Dana", "dkjMxf"));
        // The user has the same name as someone else in the call.
        let own = tile("Dana", "aGWPv kssMZb");
        let b = browser_with(vec![(CALL, vec![ada.clone(), dana, own])]);
        let mut me = None;
        let tiles = others(&b, &m, &mut me).unwrap();
        let talking = || {
            tiles
                .iter()
                .filter(|t| t.talking(&m) == Some(true))
                .map(|t| t.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(tiles.len(), 2, "never the user");
        assert_eq!(me.as_deref(), Some("Dana"));
        assert!(talking().is_empty());
        *ada.2.borrow_mut() = "dkjMxf x kssMZb".into();
        assert_eq!(talking(), ["Ada Lovelace"]);
        *ada.2.borrow_mut() = String::new();
        let ada = tiles.iter().find(|t| t.name != "Dana").unwrap();
        assert_eq!(ada.talking(&m), None, "they left");
    }

    #[test]
    fn the_user_is_left_out_when_shown_like_everyone_else() {
        let m = Markers::default();
        let mut me = Some("Sam".to_string());
        let b = browser_with(vec![(
            CALL,
            vec![tile("Sam", "dkjMxf kssMZb"), tile("Ada", "dkjMxf")],
        )]);
        let names: Vec<_> = others(&b, &m, &mut me).unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].name, "Ada");
    }

    #[test]
    fn unclear_pages_give_no_names() {
        let m = Markers::default();
        let ada = || vec![tile("Ada", "dkjMxf kssMZb")];
        let none = |pages| others(&browser_with(pages), &m, &mut None).is_none();
        assert!(none(vec![]), "no call");
        assert!(none(vec![("https://example.com/", ada())]), "not Meet");
        assert!(none(vec![(CALL, ada()), (CALL, ada())]), "two calls");
        let renamed = || vec![(CALL, vec![tile("Ada", "renamed")])];
        assert!(none(renamed()) && in_front(&browser_with(renamed())));
        // New markers from the server fix that without a new app.
        let new: Markers = serde_json::from_str(r#"{"tile": "renamed"}"#).unwrap();
        assert_eq!(new.talking, m.talking, "the rest stay");
        let b = browser_with(vec![(CALL, vec![tile("Ada", "renamed kssMZb")])]);
        let tiles = others(&b, &new, &mut None).unwrap();
        assert_eq!(tiles[0].talking(&new), Some(true));
    }
}
