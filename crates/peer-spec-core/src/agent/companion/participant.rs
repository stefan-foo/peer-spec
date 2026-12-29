//! Who the second agent is: its identity, model and provider session, and what the person decides
//! about it.
use super::UNSEEN_RUN;
use super::exchange::{ExchangeState, PersonAct, person_acts};
use crate::agent::choice::PreparedChoice;
use crate::agent::continuity::{self, Owner};
use crate::agent::run_summaries::ENDED_WITHOUT_RESULT;
use crate::agent::{
    ACTIVE_RUN, AgentChoice, AgentIntegrations, AgentRun, InlineChatDefaults, ModelRef,
    ProviderKind, asks,
};
use crate::conversations::preferences;
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

/// The second agent of a discussion with its exchange. It has one id from when it was brought in
/// until it is removed, also when its model changes.
pub(in crate::agent) struct Companion {
    pub id: String,
    pub conversation_id: String,
    pub model: ModelRef,
    pub reasoning_effort: String,
    /// Its provider session's context (`continuity`), which no other agent uses.
    pub context_id: String,
    pub exchange: String,
    pub state: ExchangeState,
    pub rounds: i64,
    pub stopped_run_id: Option<String>,
}

impl Companion {
    /// The choice its runs are admitted with.
    pub(super) fn choice(&self) -> AgentChoice {
        AgentChoice {
            model: self.model.clone(),
            reasoning_effort: self.reasoning_effort.clone(),
            // The same in every run, whatever the discussion or Settings say, so its session's
            // cached beginning stays.
            integrations: Some(AgentIntegrations {
                mcp_servers_enabled: false,
                plugins_enabled: false,
                skills_enabled: false,
            }),
        }
    }

    /// Makes its context one that can take the turn of `run_id`: a session that was lost or has an
    /// uncertain delivery is replaced by a new one, which receives the discussion once more.
    /// Returns the ended context.
    pub(super) fn ready_context(
        &mut self,
        connection: &Connection,
        run_id: &str,
    ) -> Result<Option<String>, WorkbenchError> {
        let discussion = Owner::Discussion(&self.conversation_id);
        if !continuity::unusable(connection, discussion, &self.context_id, Some(run_id))? {
            return Ok(None);
        }
        let new = uuid::Uuid::new_v4().to_string();
        connection.execute(
            "UPDATE discussion_companions SET context_id=?2,provider_thread_id=NULL WHERE id=?1",
            [&self.id, &new],
        )?;
        Ok(Some(std::mem::replace(&mut self.context_id, new)))
    }
}

/// Whether the discussion whose main agent has the context `context_id` has a second agent.
pub(in crate::agent) fn is_with_main_agent(
    connection: &Connection,
    context_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(allowed(connection)?
        && connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM discussion_companions d JOIN agent_contexts c
             ON c.conversation_id=d.conversation_id WHERE c.context_id=?1)",
            [context_id],
            |row| row.get(0),
        )?)
}

/// The provider thread that the context of the second agent's run `run` is bound to: `Some(None)`
/// before it is bound, `None` when the run is not the second agent's.
///
/// Errors: `ContextRefused` when it was removed or has another context now.
pub(in crate::agent) fn provider_thread(
    connection: &Connection,
    run: &AgentRun,
) -> Result<Option<Option<String>>, WorkbenchError> {
    let thread: Option<(bool, Option<String>)> = connection
        .query_row(
            "SELECT d.id IS NOT NULL,d.provider_thread_id FROM companion_runs q
             LEFT JOIN discussion_companions d ON d.id=q.companion_id AND d.context_id=?2
             WHERE q.run_id=?1",
            [&run.run_id, &run.context_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match thread {
        None => Ok(None),
        Some((true, thread)) => Ok(Some(thread)),
        Some((false, _)) => Err(continuity::refused()),
    }
}

/// Binds the context of the second agent's run `run` to `thread_id`; returns the rows changed.
pub(in crate::agent) fn bind(
    connection: &Connection,
    run: &AgentRun,
    thread_id: &str,
) -> Result<usize, WorkbenchError> {
    Ok(connection.execute(
        "UPDATE discussion_companions SET provider_thread_id=?3 WHERE context_id=?2
             AND id=(SELECT companion_id FROM companion_runs WHERE run_id=?1)",
        [&run.run_id, &run.context_id, thread_id],
    )?)
}

/// The second agent taking part in `conversation_id`: chosen, in a discussion that can have one.
pub(in crate::agent) fn taking_part(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<Companion>, WorkbenchError> {
    let companion = chosen(connection, conversation_id)?;
    if companion.is_some() && !can_have_one(connection, conversation_id)? {
        return Ok(None);
    }
    Ok(companion)
}

/// Whether a second agent's session works in the folder of `context_id`, which has no workspace
/// record.
pub(crate) fn keeps_context(
    connection: &Connection,
    context_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM discussion_companions WHERE context_id=?1)",
        [context_id],
        |row| row.get(0),
    )?)
}

/// The second agent chosen for `conversation_id`, also where it cannot take part now.
pub(super) fn chosen(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<Companion>, WorkbenchError> {
    let found: Option<(String, Companion)> = connection
        .query_row(
            "SELECT model,id,reasoning_effort,context_id,exchange,exchange_state,rounds,stopped_run_id
             FROM discussion_companions WHERE conversation_id=?1",
            [conversation_id],
            |row| {
                Ok((
                    row.get(0)?,
                    Companion {
                        id: row.get(1)?,
                        conversation_id: conversation_id.to_owned(),
                        model: ModelRef::codex(""),
                        reasoning_effort: row.get(2)?,
                        context_id: row.get(3)?,
                        exchange: row.get(4)?,
                        state: row.get(5)?,
                        rounds: row.get(6)?,
                        stopped_run_id: row.get(7)?,
                    },
                ))
            },
        )
        .optional()?;
    found
        .map(|(model, companion)| {
            Ok(Companion {
                model: serde_json::from_str(&model)?,
                ..companion
            })
        })
        .transpose()
}

/// Whether Settings allow a second agent in discussions.
fn allowed(connection: &Connection) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT enabled FROM second_agent_settings WHERE id=1",
        [],
        |row| row.get(0),
    )?)
}

/// Whether the discussion can have a second agent: a project discussion, or one of a specification
/// that edits in Parallel sessions and was never shared. A side chat has none: a session of its own
/// would not know the parent. None can while Settings do not allow it.
fn can_have_one(connection: &Connection, conversation_id: &str) -> Result<bool, WorkbenchError> {
    if !allowed(connection)?
        || crate::conversations::forks::reaches_others(connection, conversation_id)?
    {
        return Ok(false);
    }
    Ok(connection.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM side_chats WHERE conversation_id=c.id)
             AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)
             AND (c.specification_id IS NULL OR EXISTS(SELECT 1 FROM editing_specs e
                 WHERE e.specification_id=c.specification_id
                   AND e.selected_mode='ParallelSessions' AND e.effective_mode='ParallelSessions'))
         FROM conversations c WHERE c.id=?1",
        [conversation_id],
        |row| row.get(0),
    )?)
}

/// The second agent of a discussion as an interface shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CompanionState {
    /// The model and level chosen for it; `None` without one, or while Settings allow none.
    pub companion: Option<InlineChatDefaults>,
    /// Whether this discussion can have one, so whether to offer the control at all.
    pub may_add: bool,
    /// The providers whose models can take the part.
    pub providers: Vec<ProviderKind>,
    /// Its run in progress: it reads the latest answer, or answers a message sent to it.
    pub working_run_id: Option<String>,
    /// Whether that run answers the person, rather than reads.
    pub answering: bool,
    /// The newest failure to show: the second agent's latest answer to the person, its latest
    /// reading, or the main agent's failed automatic answer while the discussion shows it. Dismissed
    /// as any failed run ([`Workbench::dismiss_run_failure`]).
    pub failed_run: Option<CompanionFailure>,
    /// The agents' exchange waits for the person ([`Workbench::continue_exchange`]).
    pub can_continue: bool,
}

/// A failed run of the two agents ([`CompanionState::failed_run`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CompanionFailure {
    pub run_id: String,
    /// Whether [`Workbench::retry_failed_run`] takes it: only the second agent's answer to the
    /// person. What nobody asked for is continued ([`Workbench::continue_exchange`]).
    pub can_retry: bool,
}

/// Reads [`CompanionState`] of `conversation_id`.
pub(crate) fn state(
    connection: &Connection,
    conversation_id: &str,
) -> Result<CompanionState, WorkbenchError> {
    let may_add = can_have_one(connection, conversation_id)?;
    let providers = ProviderKind::all()
        .iter()
        .copied()
        .filter(|provider| takes_the_part(*provider))
        .collect();
    let companion = if allowed(connection)? {
        chosen(connection, conversation_id)?
    } else {
        None
    };
    let Some(companion) = companion else {
        return Ok(CompanionState {
            companion: None,
            may_add,
            providers,
            working_run_id: None,
            answering: false,
            failed_run: None,
            can_continue: false,
        });
    };
    let working: Option<(String, bool)> = connection
        .query_row(
            &format!(
                "SELECT r.id,q.kind='reply' FROM agent_runs r JOIN companion_runs q ON q.run_id=r.id
                 WHERE q.companion_id=?1 AND {ACTIVE_RUN} ORDER BY r.ordinal DESC LIMIT 1"
            ),
            [&companion.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let failed_run = connection
        .query_row(
            // Its answer to the person fails until it answers the person again; what nobody asked for
            // fails until any later run of its.
            &format!(
                "SELECT r.id,COALESCE(q.kind='reply',0)
                 FROM agent_runs r LEFT JOIN companion_runs q ON q.run_id=r.id
                 WHERE r.conversation_id=?2
                     AND json_extract(r.snapshot,'$.status') IN {ENDED_WITHOUT_RESULT}
                     AND NOT EXISTS(SELECT 1 FROM agent_run_dismissals d WHERE d.run_id=r.id)
                     AND (q.companion_id=?1
                         OR (EXISTS(SELECT 1 FROM exchange_turns x WHERE x.run_id=r.id)
                             AND NOT {UNSEEN_RUN}))
                     AND NOT EXISTS(SELECT 1 FROM companion_runs n JOIN agent_runs later ON later.id=n.run_id
                         WHERE n.companion_id=?1 AND later.ordinal>r.ordinal
                             AND (n.kind='reply' OR q.kind IS NOT 'reply'))
                 ORDER BY r.ordinal DESC LIMIT 1"
            ),
            [&companion.id, conversation_id],
            |row| {
                Ok(CompanionFailure {
                    run_id: row.get(0)?,
                    can_retry: row.get(1)?,
                })
            },
        )
        .optional()?;
    Ok(CompanionState {
        can_continue: may_add
            && working.is_none()
            && !asks::turn_reserved(connection, conversation_id)?
            && companion.state == ExchangeState::Paused,
        companion: Some(InlineChatDefaults {
            model: companion.model,
            reasoning_effort: companion.reasoning_effort,
        }),
        may_add,
        providers,
        answering: working.as_ref().is_some_and(|(_, answers)| *answers),
        working_run_id: working.map(|(run_id, _)| run_id),
        failed_run,
    })
}

impl Workbench {
    /// Brings a second agent into the discussion, or gives its part to another model or level.
    /// What it was doing stops. It first reads the main agent's next answer. Another model of the
    /// same provider continues its session.
    ///
    /// Errors: `InvalidInput` for a provider that cannot take the part, `Conflict` where the
    /// discussion cannot have one, and the refusals of a model choice.
    pub fn set_companion(
        &self,
        conversation_id: &str,
        choice: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        if !takes_the_part(choice.model.provider) {
            return Err(WorkbenchError::InvalidInput(
                "A second agent runs with Codex or Claude Code.".into(),
            ));
        }
        PreparedChoice::prepare(
            &self.core,
            Some(AgentChoice {
                model: choice.model.clone(),
                reasoning_effort: choice.reasoning_effort.clone(),
                integrations: None,
            }),
            None,
        )?
        .resolve(None, None)?;
        self.decide_companion(conversation_id, |transaction| {
            if !can_have_one(transaction, conversation_id)? {
                return Err(WorkbenchError::Conflict(
                    "This discussion cannot have a second agent.".into(),
                ));
            }
            let id = || uuid::Uuid::new_v4().to_string();
            let model = serde_json::to_string(&choice.model)?;
            let Some(now) = chosen(transaction, conversation_id)? else {
                transaction.execute(
                    "INSERT INTO discussion_companions(id,conversation_id,model,reasoning_effort,context_id,exchange)
                     VALUES(?1,?2,?3,?4,?5,?6)",
                    params![id(), conversation_id, model, choice.reasoning_effort, id(), id()],
                )?;
                return Ok(None);
            };
            if now.model == choice.model && now.reasoning_effort == choice.reasoning_effort {
                return Ok(None);
            }
            stop_working(transaction, conversation_id)?;
            transaction.execute(
                "UPDATE discussion_companions SET model=?2,reasoning_effort=?3 WHERE id=?1",
                params![now.id, model, choice.reasoning_effort],
            )?;
            if now.model.provider == choice.model.provider {
                return Ok(None);
            }
            transaction.execute(
                "UPDATE discussion_companions SET context_id=?2,provider_thread_id=NULL WHERE id=?1",
                [&now.id, &id()],
            )?;
            Ok(Some(now.context_id))
        })
    }

    /// Takes the second agent out of the discussion at once, with whatever the two were doing and
    /// its session. A failed automatic answer no longer matters. Its messages stay, and the next
    /// message goes to the person's own agent if it was to go to the second one.
    pub fn remove_companion(&self, conversation_id: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        self.decide_companion(conversation_id, |transaction| {
            withdraw(transaction, conversation_id)?;
            forget(transaction, conversation_id)
        })
    }

    /// Whether discussions may have a second agent.
    pub fn second_agent_allowed(&self) -> Result<bool, WorkbenchError> {
        allowed(&*self.core.reads()?)
    }

    /// Allows a second agent in discussions, or none. Where one takes part it stops at once and does
    /// nothing until it is allowed again; its discussion keeps it, with its model and session.
    /// Publishes `SettingsChanged { SecondAgent }`.
    pub fn set_second_agent_allowed(&self, enabled: bool) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let changed = transaction.execute(
            "UPDATE second_agent_settings SET enabled=?1 WHERE id=1 AND enabled<>?1",
            [enabled],
        )?;
        if changed == 0 {
            return Ok(());
        }
        let discussions: Vec<String> = transaction
            .prepare("SELECT conversation_id FROM discussion_companions")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for conversation_id in &discussions {
            if !enabled {
                withdraw(&transaction, conversation_id)?;
            }
            crate::agent::run_summaries::turn_changed(&transaction, conversation_id)?;
        }
        transaction.commit()?;
        for conversation_id in &discussions {
            crate::conversations::publish_changed(&state, conversation_id)?;
        }
        state.publish_settings_changed(crate::SettingsArea::SecondAgent)
    }

    /// Whether a message to the second agent of `conversation_id` would reach none.
    pub(in crate::agent) fn second_agent_missing(
        &self,
        conversation_id: Option<&str>,
    ) -> Result<bool, WorkbenchError> {
        Ok(match conversation_id {
            Some(id) => taking_part(&*self.core.reads()?, id)?.is_none(),
            None => true,
        })
    }

    /// Runs `decide` in one writer transaction on a live discussion and announces the change; the
    /// process and folder of the context it ended go afterwards.
    fn decide_companion(
        &self,
        conversation_id: &str,
        decide: impl FnOnce(&Connection) -> Result<Option<String>, WorkbenchError>,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        crate::conversations::deletion::require_live(&transaction, conversation_id)?;
        let ended = decide(&transaction)?;
        crate::agent::run_summaries::turn_changed(&transaction, conversation_id)?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, conversation_id)?;
        drop(state);
        if let Some(context_id) = ended {
            crate::agent::workspace::remove_closed_files(&self.core, &context_id);
        }
        Ok(())
    }
}

/// Ends the second agent's part in the discussion: whatever the two do stops, no failure of
/// an automatic answer matters, also of one still ending, and the next message goes to the person's
/// own agent if it was to go to the second one.
fn withdraw(connection: &Connection, conversation_id: &str) -> Result<(), WorkbenchError> {
    stop_working(connection, conversation_id)?;
    preferences::forget_second_agent(connection, conversation_id)?;
    connection.execute(
        "INSERT INTO agent_run_dismissals(run_id)
         SELECT r.id FROM agent_runs r JOIN exchange_turns x ON x.run_id=r.id
         WHERE r.conversation_id=?1 AND json_extract(r.snapshot,'$.status')<>'Completed'
         ON CONFLICT(run_id) DO NOTHING",
        [conversation_id],
    )?;
    Ok(())
}

/// Requests the stop of whatever the second agent does, and of what follows from it.
fn stop_working(connection: &Connection, conversation_id: &str) -> Result<(), WorkbenchError> {
    person_acts(connection, conversation_id, PersonAct::Interrupted)?;
    connection.execute(
        "UPDATE agent_reservations SET cancel_requested=1
         WHERE conversation_id=?1 AND companion_id IS NOT NULL",
        [conversation_id],
    )?;
    Ok(())
}

/// Removes the discussion's second agent and returns the context whose process and folder
/// its caller removes after the commit.
pub(crate) fn forget(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "DELETE FROM discussion_companions WHERE conversation_id=?1 RETURNING context_id",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Whether `provider` can be a second agent: it offers PeerSpec's tools and an enforced read-only
/// turn.
fn takes_the_part(provider: ProviderKind) -> bool {
    match provider {
        ProviderKind::Codex | ProviderKind::ClaudeCode => true,
        ProviderKind::OpenCode | ProviderKind::Antigravity => false,
        #[cfg(test)]
        ProviderKind::Fake => true,
    }
}
