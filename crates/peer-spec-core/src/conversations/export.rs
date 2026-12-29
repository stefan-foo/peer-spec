//! Compact Markdown exports read complete posted history without rendering HTML or changing drafts.
use super::*;
use std::fmt::Write;

impl Workbench {
    /// Exports all current message versions in submission order and original inline source evidence.
    /// Each message's excerpt replies precede its text as Markdown quotes with their notes.
    /// A consistent read transaction on a read-pool connection excludes unposted input; limits fail
    /// instead of copying a partial thread. The writer is not taken.
    pub fn export_discussion(&self, conversation_id: &str) -> Result<String, WorkbenchError> {
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        deletion::require_live(&transaction, conversation_id)?;
        // A specification discussion names its specification; a project discussion its project.
        let (kind, location): (&str, String) = match conversation.owner()? {
            DiscussionOwner::Specification { specification_id } => (
                "Specification",
                transaction.query_row(
                    "SELECT CASE WHEN relative_path='' THEN title ELSE relative_path END
                     FROM specifications WHERE id=?1",
                    [&specification_id],
                    |row| row.get(0),
                )?,
            ),
            DiscussionOwner::Project { project_id } => (
                "Project",
                transaction.query_row(
                    "SELECT label FROM projects WHERE id=?1",
                    [&project_id],
                    |row| row.get(0),
                )?,
            ),
        };
        let mut output = format!(
            "# {}\n\n{kind}: {}\n\n",
            conversation.title.replace(['\r', '\n'], " "),
            location.replace(['\r', '\n'], " ")
        );
        if conversation.scope == DiscussionScope::Inline {
            let anchor = crate::discussions::original_anchor(
                &transaction,
                self.core.directory(),
                conversation_id,
            )?;
            writeln!(output, "Original passage in {}:\n", anchor.relative_path()).unwrap();
            for line in anchor.selected_source().split('\n') {
                writeln!(output, "> {}", line.trim_end_matches('\r')).unwrap();
            }
            output.push('\n');
        }
        let mut query = transaction.prepare(
            "SELECT v.actor,v.body,p.label,p.is_self,m.id,m.companion_id IS NOT NULL FROM messages m
            JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
            JOIN people p ON p.id=v.person_id
            WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT 2001",
        )?;
        let mut rows = query.query([conversation_id])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            count += 1;
            let author: Actor = row.get(0)?;
            let body: String = row.get(1)?;
            let person: String = row.get(2)?;
            let by_self: bool = row.get(3)?;
            let message_id: String = row.get(4)?;
            let second_agent: bool = row.get(5)?;
            let quoted = excerpt_replies::markdown(&excerpt_replies::list(
                &transaction,
                crate::attachments::Holder::Message(&message_id),
            )?);
            if count > 2000 || output.len() + quoted.len() + body.len() + 64 > 8 * 1024 * 1024 {
                return Err(WorkbenchError::Limit(
                    "Discussion export exceeds 2,000 messages or 8 MiB. Nothing was copied.".into(),
                ));
            }
            // The own person's messages keep the unattributed headings; a remote person is named.
            let person = person.replace(['\r', '\n'], " ");
            let label = match (&author, by_self) {
                (Actor::PeerSpec, _) => "PeerSpec".to_owned(),
                (Actor::LocalHuman, true) if second_agent => {
                    "Comment to the second agent".to_owned()
                }
                (Actor::Provider { .. }, true) if second_agent => "Second agent".to_owned(),
                (Actor::LocalHuman, true) => "Comment".to_owned(),
                (Actor::Provider { .. }, true) => "Agent".to_owned(),
                (Actor::LocalHuman, false) => format!("Comment · {person}"),
                (Actor::Provider { .. }, false) => format!("Agent · {person}'s agent"),
            };
            let text = format!("{quoted}{body}");
            writeln!(output, "## {label}\n\n{}\n", text.trim_end_matches('\n')).unwrap();
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn export_includes_all_pages_and_anchor_but_no_draft_or_runtime_metadata() {
        let fixture = ProposalFixture::new_inline();
        let app = fixture.app();
        for index in 0..55 {
            let draft = app.read_draft(&fixture.draft_id).unwrap();
            let saved = app
                .save_draft(
                    &draft.id,
                    draft.revision,
                    &draft.title,
                    &format!("Comment {index}"),
                )
                .unwrap();
            app.submit_message(&saved.id, saved.revision, &uuid::Uuid::new_v4().to_string())
                .unwrap();
        }
        let draft = app.read_draft(&fixture.draft_id).unwrap();
        app.save_draft(&draft.id, draft.revision, &draft.title, "UNPOSTED")
            .unwrap();
        let output = app.export_discussion(&fixture.conversation_id).unwrap();
        assert!(output.contains("Original passage in README.md:"));
        assert!(output.contains("> Café 🚀"));
        assert!(output.contains("Comment 54"));
        assert!(!output.contains("UNPOSTED"));
        assert!(!output.contains(&fixture.run_id));
        assert_eq!(output.matches("## Comment\n").count(), 56);
    }
}
