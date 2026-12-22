//! Built-in recipes: saved prompts run with `/` in chat. They live in code (so
//! improvements ship with the app); custom recipes are stored in the database.

use crate::{Recipe, RecipeScope};

const BUILT_IN: &[(&str, &str, RecipeScope, &str)] = &[
    (
        "follow-up-email",
        "Follow-up email",
        RecipeScope::SingleMeeting,
        "Draft a short follow-up email to the other attendees of this meeting: thank them, \
recap the key points and decisions, and list next steps with owners and dates. Plain, \
friendly tone. Only include what was actually said.",
    ),
    (
        "action-items",
        "Action items",
        RecipeScope::SingleMeeting,
        "List every action item from this meeting as `- [ ] Owner: task (due date if one was \
given)`. Put mine (Me) first. Cite the transcript line for each.",
    ),
    (
        "decisions",
        "Decisions",
        RecipeScope::SingleMeeting,
        "List the decisions made in this meeting, one per line, each with who made or agreed \
to it and the transcript line. Then list open questions that were left undecided.",
    ),
    (
        "coach",
        "Sales call coaching",
        RecipeScope::SingleMeeting,
        "Coach me (Me) on this sales call. Cover: how much I talked versus listened, the \
discovery questions I asked and missed, how I handled objections, and whether we agreed a \
clear next step. Give three specific, practical things to do better next time, citing \
the moments in the transcript.",
    ),
    (
        "weekly-recap",
        "Weekly recap",
        RecipeScope::MultiMeeting,
        "Recap my week's meetings: the most important outcomes, decisions, and my open action \
items, grouped by project or customer. Name the meeting for each point.",
    ),
    (
        "objections",
        "Objections raised",
        RecipeScope::MultiMeeting,
        "List the objections and concerns customers raised across these meetings, grouped by \
theme, with who raised each one, in which meeting, and how (or whether) it was answered.",
    ),
];

/// The built-in recipes, in menu order.
pub fn built_in() -> Vec<Recipe> {
    BUILT_IN
        .iter()
        .map(|(cmd, name, scope, prompt)| Recipe {
            id: format!("builtin-{cmd}"),
            slash_command: (*cmd).into(),
            name: (*name).into(),
            prompt: (*prompt).into(),
            scope: *scope,
            built_in: true,
        })
        .collect()
}

pub fn is_built_in_id(id: &str) -> bool {
    BUILT_IN
        .iter()
        .any(|(cmd, ..)| id == format!("builtin-{cmd}"))
}

pub fn is_built_in_command(cmd: &str) -> bool {
    BUILT_IN.iter().any(|(c, ..)| *c == cmd)
}

/// Normalises a slash command: lowercase, no leading `/`, spaces to `-`.
/// `None` if what's left isn't `[a-z0-9-]+`.
pub fn normalize_command(raw: &str) -> Option<String> {
    let cmd = raw
        .trim()
        .trim_start_matches('/')
        .trim()
        .to_lowercase()
        .replace([' ', '_'], "-");
    (!cmd.is_empty()
        && cmd.len() <= 40
        && cmd
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
    .then_some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_and_command_rules() {
        let all = built_in();
        assert_eq!(all.len(), 6);
        assert_eq!(
            all.iter()
                .filter(|r| r.scope == RecipeScope::MultiMeeting)
                .count(),
            2
        );
        assert!(is_built_in_id("builtin-decisions") && is_built_in_command("coach"));
        assert_eq!(normalize_command(" /My Recap "), Some("my-recap".into()));
        assert_eq!(normalize_command("/"), None);
        assert_eq!(normalize_command("emoji🙂"), None);
    }
}
