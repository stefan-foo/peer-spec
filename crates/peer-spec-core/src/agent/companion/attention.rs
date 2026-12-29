//! What the second agent does about what happens in its discussion. A new way for it to behave is a
//! change of [`attention`] only; the caller reads the [`Situation`] and acts on the outcome in one
//! writer transaction, so what the person does first wins.

/// What happened in the discussion that concerns the second agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Happened {
    /// The main agent finished an answer to the person, and the person's follow-ups are settled.
    AnswerSettled,
    /// The main agent finished its answer to the second agent.
    Answered,
    /// The person wrote to the second agent.
    Addressed,
}

/// The discussion at that moment.
#[derive(Clone, Copy, Debug)]
pub(super) struct Situation {
    /// The second agent is at work already. It has one session, so it does one thing at a time.
    pub working: bool,
    /// The answer is still the latest, and the person did not stop its run.
    pub answer_stands: bool,
    /// The person waits for nothing and asked for nothing else, and enough run slots stay free.
    pub undisturbed: bool,
    /// The two agents may still go on without the person.
    pub rounds_left: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Attention {
    /// Reads the main agent's answer, and usually says nothing.
    Read,
    /// Answers the person.
    Answer,
    Nothing,
}

pub(super) fn attention(happened: Happened, now: &Situation) -> Attention {
    let may_read = !now.working && now.answer_stands && now.undisturbed;
    match happened {
        Happened::Addressed if !now.working => Attention::Answer,
        Happened::AnswerSettled if may_read => Attention::Read,
        Happened::Answered if may_read && now.rounds_left => Attention::Read,
        _ => Attention::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::{Attention::*, Happened::*, *};

    #[test]
    fn what_the_second_agent_does_about_what_happens() {
        // working, answer stands, undisturbed, rounds left
        let table = [
            (AnswerSettled, [false, true, true, true], Read),
            (AnswerSettled, [false, true, true, false], Read),
            (AnswerSettled, [true, true, true, true], Nothing),
            (AnswerSettled, [false, false, true, true], Nothing),
            (AnswerSettled, [false, true, false, true], Nothing),
            (Answered, [false, true, true, true], Read),
            (Answered, [false, true, true, false], Nothing),
            (Answered, [true, true, true, true], Nothing),
            (Answered, [false, false, true, true], Nothing),
            (Answered, [false, true, false, true], Nothing),
            (Addressed, [false, true, true, true], Answer),
            (Addressed, [false, false, false, false], Answer),
            (Addressed, [true, true, true, true], Nothing),
        ];
        for (happened, [working, answer_stands, undisturbed, rounds_left], expected) in table {
            let now = Situation {
                working,
                answer_stands,
                undisturbed,
                rounds_left,
            };
            assert_eq!(attention(happened, &now), expected, "{happened:?} {now:?}");
        }
    }
}
