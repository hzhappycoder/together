use super::{Controller, Desk, focus};
use crate::desktop::{TextFile, model};
use anyhow::{Context, Result, ensure};
use slint::Model;
use together::{
    domain::{Attachment, Draft},
    tr,
};

fn pick_path(
    title: &str,
    pick: fn(rfd::FileDialog) -> Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let show = || pick(rfd::FileDialog::new().set_title(title));
    #[cfg(target_os = "macos")]
    return crate::desktop::window::with_file_dialog_menu(show);
    #[cfg(not(target_os = "macos"))]
    show()
}

impl Controller {
    pub(super) fn choose_data_dir(&mut self, d: &Desk) -> Result<()> {
        self.runtime.check_migration_idle()?;
        let Some(parent) = pick_path(
            tr!("Choose where to create the Together folder"),
            rfd::FileDialog::pick_folder,
        ) else {
            return Ok(());
        };
        let target = self.runtime.migration_target(&parent)?;
        let answer = rfd::MessageDialog::new()
            .set_title(tr!("Change data folder?"))
            .set_description(tr!(
                "New folder: {}\n\nTogether will copy and verify your settings, chats and managed workspaces, then switch immediately. External workspaces will stay in place.\n\nThe original data will be kept at {}.",
                target.display(), self.runtime.root().display()
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if answer == rfd::MessageDialogResult::Ok {
            self.begin_migration(d, target)?;
        }
        Ok(())
    }

    pub(super) fn attach(d: &Desk) -> Result<()> {
        let Some(path) = pick_path(
            tr!("Attach a UTF-8 text file (up to 256 KiB)"),
            rfd::FileDialog::pick_file,
        ) else {
            return Ok(());
        };
        ensure!(
            path.is_file() && path.metadata()?.len() <= 262144,
            tr!("Choose a regular text file up to 256 KiB")
        );
        let content = std::fs::read_to_string(&path)
            .context(tr!("Only UTF-8 text attachments are supported"))?;
        ensure!(
            !content.contains('\0'),
            tr!("This attachment contains binary data. Choose a text file.")
        );
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ensure!(
            content.len() <= 262144,
            tr!("Choose a regular text file up to 256 KiB")
        );
        let mut files = d.get_attachments().iter().collect::<Vec<_>>();
        files.push(TextFile::new(&name, &content));
        d.set_attachments(model(files));
        focus(d);
        Ok(())
    }

    pub(super) fn draft(d: &Desk) -> Draft {
        Draft {
            text: d.get_draft().to_string(),
            attachments: d
                .get_attachments()
                .iter()
                .map(|f| Attachment {
                    name: f.name.to_string(),
                    content: f.content.to_string(),
                })
                .collect(),
        }
    }

    pub(super) fn save_draft(&mut self, d: &Desk) -> Result<()> {
        self.draft_dirty = None;
        self.runtime.save_draft(super::current(d), Self::draft(d))
    }

    pub(super) fn restore_draft(&self, d: &Desk) {
        let draft = self.runtime.profile().drafts.get(&super::current(d));
        d.set_draft(draft.map(|v| v.text.as_str()).unwrap_or_default().into());
        d.set_attachments(model(
            draft
                .into_iter()
                .flat_map(|v| &v.attachments)
                .map(|f| TextFile::new(&f.name, &f.content))
                .collect(),
        ));
        d.set_file_open(false);
    }

    pub(super) fn append_text(d: &Desk, text: &str) {
        if !text.is_empty() {
            let draft = d.get_draft();
            d.set_draft(if draft.is_empty() {
                text.into()
            } else {
                format!("{draft}\n\n{text}").into()
            });
        }
        focus(d);
    }

    pub(super) fn recover_message(&mut self, d: &Desk, id: usize) -> Result<()> {
        let t = self.runtime.chat(super::current(d))?;
        if t.members[&together::domain::HOST].skipped.contains(&id)
            && let Some(m) = t
                .entry(id)
                .and_then(|e| e.chat())
                .filter(|m| m.from == together::domain::USER)
        {
            Self::append_text(d, m.body());
            let mut files = d.get_attachments().iter().collect::<Vec<_>>();
            files.extend(m.files().map(|(n, c)| TextFile::new(n, c)));
            d.set_attachments(model(files));
            self.save_draft(d)?;
        }
        Ok(())
    }

    pub(super) fn choose_workspace(&mut self, d: &Desk) {
        if let Some(dir) = pick_path(tr!("Choose a workspace"), rfd::FileDialog::pick_folder) {
            d.set_directory(dir.display().to_string().into());
            self.config.change(&self.runtime, d, "config");
        }
    }
}
