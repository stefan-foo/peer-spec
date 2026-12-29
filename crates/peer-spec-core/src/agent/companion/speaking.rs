//! What the two agents of a discussion are told about each other, how the second one speaks, and
//! what of it is worth posting. None of it is part of the stable instructions, which a discussion
//! with one agent shares.
use super::Purpose;
use crate::agent::tools::{LiveTurn, require_live_turn};
use crate::agent::{ModelRef, ProviderKind};
use crate::conversations::Actor;
use crate::{CoreState, WorkbenchError};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

/// The second agent where only it can be meant.
pub(in crate::agent) const SECOND_AGENT: &str = "the second agent";

/// Another second agent that had the part earlier, as the present one reads it.
pub(in crate::agent) const EARLIER_SECOND_AGENT: &str = "the second agent before you";

/// When a second agent that nobody asked speaks. Measured wording: change it only with a new
/// measurement.
const WHEN_TO_SPEAK: &str = "Suppose the person does exactly what the answer says. Speak if that would probably give a wrong result, cause damage or loss, or rest on a claim you know is false, or if a question was put to you. Stay silent about anything smaller: a condition that might not hold, something to check or confirm first, an edge case, a more precise wording, an alternative that is only a little better. The person and the main agent know their project; assume that they handled what the answer does not mention. Do not agree, praise, summarise or complete an answer.";

/// What the second agent is told about its part (`peerspec_companion`): the same for all its runs,
/// so it is sent once and the cached beginning of its session stays. What a run is for is in its
/// request.
pub(in crate::agent) const ROLE: &str = "You are the second agent in this discussion, beside the main agent, whose answers carry its name; messages from \"you\" are your own. You may read the files, but you change none: only the main agent edits, when the person asks for it.

Each message asks one of two things of you:
- Read an answer of the main agent. You follow the discussion like an observer: form your own view and usually say nothing. Nobody sees the text you end with. What you want to say goes into the tool contribute, once, as an ordinary message in Markdown, as full as the matter needs; the main agent then answers it. To stay silent, end without calling it, and never write that you have nothing to add.
- Answer the person, who wrote to you. Then your final text is your message in the discussion, and contribute is not used.

When you follow the discussion:
- What you leave unsaid stays with you. Bring it up later if it starts to matter.
- Check a suspicion about code or a document with your read tools before you speak, and say what you found.
- Leave out what the agents already know, such as a failed test they saw, and a point you already made, unless an answer made it worse.
- The person's intent, the scope and the decisions the person made are not yours to question.
- What you were not given is unknown to you, not missing.
- Bring a better way with your point, not only an objection.";

/// The model behind the stored author `actor`, as an agent reads it.
fn model(actor: &str) -> String {
    match Actor::from_stored(actor) {
        Ok(Actor::Provider { provider, model }) => match ProviderKind::from_id(&provider) {
            Some(kind) => format!("{} {model}", kind.display_name()),
            None => model,
        },
        _ => actor.to_owned(),
    }
}

/// The second agent that wrote as `actor`, as every agent but itself reads it.
pub(in crate::agent) fn name(actor: &str) -> String {
    format!("{SECOND_AGENT} ({})", model(actor))
}

/// The second agent that wrote the message `message_id`, as the main agent reads it; `None` when
/// somebody else wrote it.
pub(in crate::agent) fn author_of(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let actor: Option<String> = connection
        .query_row(
            "SELECT actor FROM messages
             WHERE id=?1 AND companion_id IS NOT NULL AND actor<>'local-human'",
            [message_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(actor.as_deref().map(name))
}

/// The main agent that wrote as `actor`, as the second one reads it.
pub(in crate::agent) fn main_name(actor: &str) -> String {
    format!("the main agent ({})", model(actor))
}

/// The second agent that wrote as `actor`, as the second agent reads it: `own` when it is the same
/// one, whatever model it had then.
pub(in crate::agent) fn own_name(actor: &str, own: bool) -> String {
    if own {
        "you".into()
    } else {
        format!("{EARLIER_SECOND_AGENT} ({})", model(actor))
    }
}

/// What the main agent is told while a second agent of `model_ref` takes part
/// (`peerspec_companion`).
pub(in crate::agent) fn main_note(model_ref: &ModelRef) -> String {
    format!(
        "A second agent ({}) takes part in this discussion. It reads your finished answers and writes here when it sees something that matters; it changes no file. You may put a question to it in your answer. Judge what it writes on its merits: neither give in nor defend your answer by habit. When you two settle a matter, say briefly what you agreed. You are the main agent, and only you change files, when the person asks for it.",
        model(&model_ref.author())
    )
}

/// The request of a reading of the answer that `author` wrote in a turn that changed the files as
/// `changes` says. Its text is `None` when the session holds it already.
pub(in crate::agent) fn reading_request(
    author: &str,
    answer: Option<&str>,
    changes: Option<&str>,
    unposted: bool,
) -> String {
    let answer = answer.map_or_else(
        || " You already have it.".to_owned(),
        |answer| format!("\n\nThe answer:\n\n{answer}"),
    );
    let changes = changes.map_or_else(String::new, |changes| {
        format!("\n\nWhat that turn changed. The person may not have accepted it yet, so the files can still show the text before it:\n\n{changes}")
    });
    format!(
        "{}Read the latest answer of {author} and decide whether to join in. {WHEN_TO_SPEAK} If you and the main agent are already discussing something, go on while it is unresolved between you.{answer}{changes}",
        not_posted(unposted)
    )
}

/// The request of the second agent's answer to the person's `message`.
pub(in crate::agent) fn reply_request(message: &str, unposted: bool) -> String {
    format!(
        "{}The person wrote this message to you, not to the main agent. Answer it.\n\n{message}",
        not_posted(unposted)
    )
}

/// The tool said that the message would be posted, and then the discussion moved on.
fn not_posted(unposted: bool) -> &'static str {
    if unposted {
        "Your last contribution was not posted, because the discussion had moved on. "
    } else {
        ""
    }
}

/// The request of the main agent's automatic answer to the second agent's message, whose text is
/// `None` when the session holds it already.
pub(in crate::agent) fn exchange_request(author: &str, message: Option<&str>) -> String {
    let message = message.map_or_else(
        || " You already have it.".to_owned(),
        |message| format!("\n\nThe message:\n\n{message}"),
    );
    format!(
        "The latest message is from {author}, not from the person. Answer it here; the person reads along. Change no file in this turn: if something should be changed, say what, and the person decides.{message}"
    )
}

/// The only tool of the second agent's runs, as `tools/list` offers it.
pub(in crate::agent) fn contribute_tool() -> Value {
    json!({"name":"contribute","description":"Post a message in the discussion under your own name after reading an answer. It is an ordinary message in Markdown, of any length, and is posted when you finish; calling again replaces it. Do not call it to stay silent, or when the person wrote to you.",
        "inputSchema":{"type":"object","properties":{"text":{"type":"string","description":"The whole message."}},"required":["text"],"additionalProperties":false}})
}

/// Keeps the message of the reading that `turn` is, until its verified end posts it.
pub(in crate::agent) fn contribute(
    core: &CoreState,
    turn: &LiveTurn,
    arguments: &Value,
) -> Result<Value, WorkbenchError> {
    let text = arguments["text"].as_str().unwrap_or_default();
    if !text.trim().is_empty() {
        crate::conversations::valid_agent_body(text)?;
    }
    let state = core.writer()?;
    require_live_turn(&state.store.connection, turn)?;
    if turn.purpose != Purpose::Reading {
        return Err(WorkbenchError::InvalidInput(
            "The person wrote to you: your final text is your answer.".into(),
        ));
    }
    state.store.connection.execute(
        "UPDATE companion_runs SET contribution=?2 WHERE run_id=?1",
        [&turn.run_id, text],
    )?;
    Ok(json!({"content":[{"type":"text","text":"Saved. It is posted when you finish."}]}))
}

/// Whole messages that say nothing, as [`words`] gives them.
const CONTENT_FREE: [&str; 8] = [
    "",
    "nothing to add",
    "i have nothing to add",
    "no comment",
    "no comments",
    "no concerns",
    "looks good",
    "looks good to me",
];

/// Whether `text` says something the discussion does not have from the second agent yet, whose
/// messages were `earlier`. What does not is silence; the agent is not told, or it would rephrase.
pub(super) fn worth_posting(text: &str, earlier: &[String]) -> bool {
    !CONTENT_FREE.contains(&words(text).as_str())
        && !earlier.iter().any(|message| message.trim() == text.trim())
}

/// The words of `text` in lower case, without punctuation.
fn words(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::worth_posting;

    #[test]
    fn a_message_without_content_or_said_before_is_not_worth_posting() {
        let earlier = ["The retry never ends.".to_owned()];
        for (text, expected) in [
            ("", false),
            (" \n ", false),
            ("---", false),
            ("Nothing to add.", false),
            ("**Looks good to me!**", false),
            ("The retry never ends.\n", false),
            ("The retry never ends, also after the fix.", true),
            (
                "Nothing to add to the list, but it drops the last row.",
                true,
            ),
            ("Не ради.", true),
        ] {
            assert_eq!(worth_posting(text, &earlier), expected, "{text:?}");
        }
    }
}
