//! Built-in note templates. They live in code (so improvements ship with the
//! app); custom templates are stored in the database.

use crate::Template;

pub const GENERAL: &str = "general";

const BUILT_IN: &[(&str, &str, &str)] = &[
    (
        GENERAL,
        "General",
        "Start with a one-line summary. Then sections with `### ` headings for the main topics, \
as short bullet points. End with `### Action items` (who, what, when) if there are any.",
    ),
    (
        "one-on-one",
        "1:1",
        "Sections: `### Wins`, `### Challenges & blockers`, `### Feedback` (both directions), \
`### Career & growth` (only if discussed), `### Action items` (who, what, when). Keep it personal \
and concise.",
    ),
    (
        "standup",
        "Standup",
        "One `### ` section per person who spoke, each with bullets for Done, Next and Blockers \
(skip empty ones). End with `### Follow-ups`. Very short bullets.",
    ),
    (
        "customer-call",
        "Customer / sales call",
        "Sections: `### Company & attendees`, `### Their goals & pain points`, \
`### Current solution`, `### Budget, timeline & decision process`, `### Objections & concerns`, \
`### Next steps` (who, what, when). Quote numbers and dates exactly.",
    ),
    (
        "interview",
        "Interview",
        "Sections: `### Candidate background`, `### Strengths`, `### Concerns`, \
`### Notable answers` (question → answer summary), `### Next steps`. Stick to what was said; \
no hiring recommendation unless the user's notes give one.",
    ),
    (
        "kickoff",
        "Project kickoff",
        "Sections: `### Goals & success criteria`, `### Scope` (in / out), `### Roles & owners`, \
`### Timeline & milestones`, `### Risks & open questions`, `### Action items` (who, what, when).",
    ),
];

/// The built-in templates, General first.
pub fn built_in() -> Vec<Template> {
    BUILT_IN
        .iter()
        .map(|(id, name, instructions)| Template {
            id: (*id).into(),
            name: (*name).into(),
            instructions: (*instructions).into(),
            built_in: true,
        })
        .collect()
}

pub fn is_built_in(id: &str) -> bool {
    BUILT_IN.iter().any(|(b, _, _)| *b == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_have_unique_ids_and_general_first() {
        let all = built_in();
        assert_eq!(all[0].id, GENERAL);
        let mut ids: Vec<_> = all.iter().map(|t| t.id.clone()).collect();
        ids.dedup();
        assert_eq!(ids.len(), 6);
        assert!(is_built_in("standup") && !is_built_in("x"));
    }
}
