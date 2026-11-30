//! The shell's side of the import sheet: opening the overlay entity, reacting to its events,
//! and keeping its theme in sync.

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Subscription, Window,
};
#[cfg(test)]
use tern_ssh::HostEntry;

use super::Shell;
use crate::import_sheet::{ImportSheet, ImportSheetEvent};

pub(super) struct ImportHandle {
    entity: Entity<ImportSheet>,
    _sub: Subscription,
}

impl ImportHandle {
    pub(super) fn focus(&self, cx: &App) -> FocusHandle {
        self.entity.focus_handle(cx)
    }
}

impl Shell {
    pub(crate) fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = self.theme;
        self.mount_import(window, cx, |cx| ImportSheet::new(theme, cx));
    }

    #[cfg(test)]
    pub(crate) fn open_import_with_hosts(
        &mut self,
        config: Vec<HostEntry>,
        local_user: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme;
        self.mount_import(window, cx, |cx| {
            ImportSheet::with_hosts(config, local_user, theme, cx)
        });
    }

    fn mount_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        build: impl FnOnce(&mut Context<ImportSheet>) -> ImportSheet,
    ) {
        if !self.open_overlay(crate::main_area::Overlay::Import, cx) {
            return;
        }
        let entity = cx.new(build);
        let sub = cx.subscribe_in(&entity, window, |shell, _, event, window, cx| {
            shell.on_import_event(event, window, cx);
        });
        self.import = Some(ImportHandle { entity, _sub: sub });
        self.apply_focus(window, cx);
    }

    pub(super) fn import_sheet(&self) -> Option<Entity<ImportSheet>> {
        self.import.as_ref().map(|h| h.entity.clone())
    }

    pub(super) fn retheme_import(&self, cx: &mut Context<Self>) {
        if let Some(sheet) = self.import_sheet() {
            let theme = self.theme;
            sheet.update(cx, |s, cx| s.set_theme(theme, cx));
        }
    }

    fn close_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.import.take().is_some() {
            self.close_overlay(crate::main_area::Overlay::Import);
            self.apply_focus(window, cx);
        }
    }

    fn on_import_event(
        &mut self,
        event: &ImportSheetEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ImportSheetEvent::Close => self.close_import(window, cx),
            ImportSheetEvent::Imported { count } => {
                let plural = if *count == 1 { "" } else { "s" };
                self.close_import(window, cx);
                self.activity(format!("Imported {count} host{plural}"), cx);
            }
            ImportSheetEvent::Failed(reason) => self.alert_failed(reason.clone(), cx),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use tern_ssh::HostEntry;

    use crate::activity_log::ActivityLog;
    use crate::main_area::Overlay;
    use crate::saved_connections::SavedConnections;
    use crate::shell::testing::TestShell;

    fn entry(alias: &str, user: Option<&str>) -> HostEntry {
        HostEntry {
            alias: alias.into(),
            host_name: format!("{alias}.example.com"),
            port: 22,
            user: user.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn import_sheet_in_shell_imports_closes_logs_activity_and_undo_reverts() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());

        shell.update(|s, window, cx| {
            s.open_import_with_hosts(
                vec![entry("web", Some("deploy")), entry("db", None)],
                "me".into(),
                window,
                cx,
            );
        });
        assert_eq!(
            shell.read(|s, _| s.main_area.overlay()),
            Some(Overlay::Import)
        );
        assert!(shell.read(|s, _| s.import_sheet().is_some()));

        shell.dispatch_keystroke("enter");

        assert_eq!(shell.read(|s, _| s.main_area.overlay()), None);
        assert!(shell.read(|s, _| s.import_sheet().is_none()));
        let names: Vec<String> = shell.read(|_, cx| {
            SavedConnections::global(cx)
                .read(cx)
                .list()
                .iter()
                .map(|c| c.name.clone())
                .collect()
        });
        assert_eq!(names, ["web", "db"]);
        let activities: Vec<String> = shell.read(|_, cx| {
            ActivityLog::global(cx)
                .read(cx)
                .entries()
                .map(|e| e.text.clone())
                .collect()
        });
        assert_eq!(activities, ["Imported 2 hosts"]);

        // Undo reverts the import as a single step.
        shell.update(|s, window, cx| s.undo_hosts(window, cx));
        let after_undo: Vec<String> = shell.read(|_, cx| {
            SavedConnections::global(cx)
                .read(cx)
                .list()
                .iter()
                .map(|c| c.name.clone())
                .collect()
        });
        assert!(after_undo.is_empty());
    }

    #[test]
    fn escape_closes_import_sheet_in_shell_without_importing() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());

        shell.update(|s, window, cx| {
            s.open_import_with_hosts(vec![entry("web", Some("deploy"))], "me".into(), window, cx);
        });
        assert_eq!(
            shell.read(|s, _| s.main_area.overlay()),
            Some(Overlay::Import)
        );

        shell.dispatch_keystroke("escape");

        assert_eq!(shell.read(|s, _| s.main_area.overlay()), None);
        assert!(shell.read(|s, _| s.import_sheet().is_none()));
        assert!(shell.read(|_, cx| SavedConnections::global(cx).read(cx).list().is_empty()));
    }
}
