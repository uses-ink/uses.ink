//! What a build said, as lines of the terminal layer: one line for each event, its name in the
//! colour of what it means and its facts dim after it (decision 0300). The events are read as the
//! JSON the server stores, since a problem's many typed fields are written and not read back.

use serde_json::Value;

use crate::output::term::{Doc, Line, Render, Role};

/// The events of a build, in order.
#[derive(Debug)]
pub(crate) struct Said<'a>(pub(crate) &'a [Value]);

impl Said<'_> {
    /// The most characters of one event's facts a line shows.
    const FACTS: usize = 200;
    /// The most characters of one fact's value.
    const VALUE: usize = 90;

    /// The name of an event.
    fn name(event: &Value) -> &str {
        event.get("event").and_then(Value::as_str).unwrap_or("event")
    }

    /// The colour of an event's name: a refusal is bad, a finished build is as good as it ended.
    fn tone(event: &Value) -> Role {
        match Self::name(event) {
            "diagnosed" => Role::Warn,
            "published" => Role::Good,
            "finished" if event.get("status").and_then(Value::as_str) == Some("succeeded") => Role::Good,
            "refused" | "finished" => Role::Bad,
            _ => Role::Id,
        }
    }

    /// One fact's value, cut to what a line holds.
    fn value(value: &Value) -> String {
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        if text.chars().count() > Self::VALUE {
            let cut: String = text.chars().take(Self::VALUE).collect();
            format!("{cut}...")
        } else {
            text
        }
    }

    /// The facts of an event as `key=value`, in the order it wrote them.
    fn facts(event: &Value) -> String {
        let Some(fields) = event.as_object() else { return Self::value(event) };
        let all: Vec<String> = fields
            .iter()
            .filter(|(key, _)| key.as_str() != "event")
            .map(|(key, value)| format!("{key}={}", Self::value(value)))
            .collect();
        let text = all.join(" ");
        if text.chars().count() > Self::FACTS {
            let cut: String = text.chars().take(Self::FACTS).collect();
            format!("{cut}...")
        } else {
            text
        }
    }

    /// The line of one event.
    pub(crate) fn line(event: &Value) -> Line {
        Line::new().with(Self::tone(event), format!("{:<15}", Self::name(event))).with(Role::Quiet, Self::facts(event))
    }
}

impl Render for Said<'_> {
    fn render(&self, into: &mut Doc) {
        for event in self.0 {
            into.push(Self::line(event));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_event_is_its_name_and_its_facts_and_a_long_fact_is_cut() {
        let event = json!({ "event": "rendered", "files": 61, "note": "x".repeat(300) });
        let line = Said::line(&event).text();
        assert!(line.starts_with("rendered"), "{line}");
        assert!(line.contains("files=61") && line.contains("..."), "{line}");
        assert!(line.chars().count() < 260, "{line}");
    }

    #[test]
    fn a_build_that_did_not_succeed_ends_in_the_colour_of_a_failure() {
        assert_eq!(Said::tone(&json!({ "event": "finished", "status": "failed" })), Role::Bad);
        assert_eq!(Said::tone(&json!({ "event": "finished", "status": "succeeded" })), Role::Good);
        assert_eq!(Said::tone(&json!({ "event": "refused" })), Role::Bad);
    }
}
