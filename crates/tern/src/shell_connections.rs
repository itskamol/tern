//! Adding, editing and removing connections: the form, its vault step, and the list changes.

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Subscription, Window,
};
use tern_ssh::SecretString;
use tern_vault::{Key, Vault};

use super::vault_ui::VaultUnlockFields;
use super::{Alert, Shell};
use crate::connections::{self, Connection, DEFAULT_KEEP_ALIVE, Draft};
use crate::host_description::marks_prod;
use crate::keeper::{Answer, Keeper, Typed};
use crate::session::Session;
use crate::text_input::TextInput;

#[path = "shell_connection_advanced.rs"]
mod advanced;
#[path = "shell_connection_view.rs"]
mod view;

pub(super) use view::row;
pub(crate) use view::{action_button, button, button_on, note};

/// Space kept free around the form sheet, per side.
const FORM_MARGIN: f32 = 24.;
const FORWARD_HINT: &str = "-L 8080:db:5432   (-R and -D too)";

pub(super) struct ConnectionForm {
    /// Index into the shell's connections when editing; `None` for a new one.
    editing: Option<usize>,
    name: Entity<TextInput>,
    host: Entity<TextInput>,
    port: Entity<TextInput>,
    user: Entity<TextInput>,
    key: Entity<TextInput>,
    group: Entity<TextInput>,
    tags: Entity<TextInput>,
    proxy_jump: Entity<TextInput>,
    keep_alive: Entity<TextInput>,
    forward_agent: bool,
    /// Whether the collapsed "Advanced" section is showing its fields.
    advanced_open: bool,
    /// Kept from an import; the form has no field for these.
    proxy_command: Option<String>,
    vault_key: Entity<TextInput>,
    password_command: Entity<TextInput>,
    sudo_password_command: Entity<TextInput>,
    agent_socket: Option<String>,
    /// One input per port forward, as `-L`/`-R`/`-D` text; blank rows are ignored on save.
    forwards: Vec<Entity<TextInput>>,
    password: Entity<TextInput>,
    /// The vault's PIN and passphrase fields; with no vault yet, the passphrase starts one.
    unlock: VaultUnlockFields,
    vault_repeat: Entity<TextInput>,
    error: Option<String>,
    busy: bool,
    _repaint: Vec<Subscription>,
}

/// What the form hands to the vault so the typed password can be stored.
enum VaultInput {
    Nothing,
    Unlock(Typed),
    Create(SecretString),
}

/// What the vault needs before a typed password can be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VaultStep {
    None,
    Unlock,
    Create,
}

impl ConnectionForm {
    pub(super) fn first_focus(&self, cx: &gpui::App) -> FocusHandle {
        self.name.focus_handle(cx)
    }

    /// Whether what is typed in the Group and Tags fields makes the Host prod, as the sidebar
    /// will say it once saved.
    fn is_prod(&self, cx: &gpui::App) -> bool {
        let group = read(&self.group, cx);
        let group = group.trim();
        marks_prod(
            (!group.is_empty()).then_some(group),
            &connections::parse_tags(&read(&self.tags, cx)),
        )
    }

    fn fields(&self) -> Vec<&Entity<TextInput>> {
        let mut all = vec![
            &self.name,
            &self.host,
            &self.port,
            &self.user,
            &self.key,
            &self.group,
            &self.tags,
            &self.proxy_jump,
            &self.keep_alive,
            &self.vault_key,
            &self.password_command,
            &self.sudo_password_command,
            &self.password,
            &self.unlock.pin,
            &self.unlock.passphrase,
            &self.vault_repeat,
        ];
        all.extend(&self.forwards);
        all
    }
}

fn read(input: &Entity<TextInput>, cx: &gpui::App) -> String {
    input.read(cx).text().to_owned()
}

impl Shell {
    /// Opens the form: empty for a new connection, filled for an edit or a duplicate.
    pub(crate) fn open_form(
        &mut self,
        editing: Option<usize>,
        draft: Option<Connection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open_overlay(crate::main_area::Overlay::ConnectionForm, cx) {
            return;
        }
        let t = self.theme;
        let colors = t.input_colors_on(crate::theme::Surface::POPUP_FIELD);
        let unlock = VaultUnlockFields::new(colors, cx);
        let mut field = |placeholder: &str, masked: bool, value: String| {
            cx.new(|cx| {
                let mut input = TextInput::new(placeholder.to_owned(), masked, colors, cx);
                if !value.is_empty() {
                    input.set_text(value, cx);
                }
                input
            })
        };
        let d = draft.unwrap_or(Connection {
            port: 22,
            user: std::env::var("USER").unwrap_or_default(),
            ..Connection::default()
        });
        let password_hint = if editing.is_some() {
            "Unchanged"
        } else {
            "Optional, saved to the vault"
        };
        let advanced_open = advanced::in_use(&d);
        let form = ConnectionForm {
            editing,
            advanced_open,
            name: field("production-web", false, d.name),
            host: field("10.0.0.5 or example.com", false, d.host),
            // A default port stays blank so the field looks like its neighbours; blank saves as 22.
            port: field(
                "22",
                false,
                if d.port == 22 {
                    String::new()
                } else {
                    d.port.to_string()
                },
            ),
            user: field("deploy", false, d.user),
            key: field(
                "~/.ssh/id_ed25519 (optional)",
                false,
                d.identity_file.unwrap_or_default(),
            ),
            group: field("No group", false, d.group.unwrap_or_default()),
            tags: field("comma separated, e.g. eu, db", false, d.tags.join(", ")),
            proxy_jump: field("bastion, or user@host:port (optional)", false, d.proxy_jump),
            keep_alive: field(
                "30",
                false,
                d.keep_alive.unwrap_or(DEFAULT_KEEP_ALIVE).to_string(),
            ),
            forward_agent: d.forward_agent,
            proxy_command: d.proxy_command,
            vault_key: field(
                "Name of a key in the vault (optional)",
                false,
                d.vault_key.unwrap_or_default(),
            ),
            password_command: field(
                "Prints the password, e.g. gopass show -o …",
                false,
                d.password_command.unwrap_or_default(),
            ),
            sudo_password_command: field(
                "e.g. gopass show -o …",
                false,
                d.sudo_password_command.unwrap_or_default(),
            ),
            agent_socket: d.agent_socket,
            forwards: d
                .forwards
                .iter()
                .map(|f| field(FORWARD_HINT, false, f.clone()))
                .collect(),
            password: field(password_hint, true, String::new()),
            unlock,
            vault_repeat: field("Repeat vault passphrase", true, String::new()),
            error: None,
            busy: false,
            _repaint: Vec::new(),
        };
        // Typing changes which vault fields show, so the shell re-renders on every edit.
        let mut repaint: Vec<_> = form
            .fields()
            .into_iter()
            .map(|f| cx.observe(f, |_, _, cx| cx.notify()))
            .collect();
        // The vault is first needed when a password is typed; the Keychain gets its one try then.
        repaint.push(cx.observe(&form.password, |shell, password, cx| {
            if wants_keychain(password.read(cx).text()) {
                shell.unlock_from_keychain(cx);
            }
        }));
        self.form = Some(ConnectionForm {
            _repaint: repaint,
            ..form
        });
        self.apply_focus(window, cx);
    }

    pub(crate) fn connection(&self, ix: usize, cx: &App) -> Option<Connection> {
        Self::saved(cx).list().get(ix).cloned()
    }

    pub(super) fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.take().is_some() {
            self.close_overlay(crate::main_area::Overlay::ConnectionForm);
            self.apply_focus(window, cx);
        }
    }

    fn vault_step(&self, cx: &gpui::App) -> VaultStep {
        let Some(form) = &self.form else {
            return VaultStep::None;
        };
        if read(&form.password, cx).is_empty() {
            VaultStep::None
        } else if Keeper::locked(cx) {
            VaultStep::Unlock
        } else if Keeper::exists(cx) {
            VaultStep::None
        } else {
            VaultStep::Create
        }
    }

    fn visible_fields(&self, cx: &gpui::App) -> Vec<FocusHandle> {
        let Some(form) = &self.form else {
            return Vec::new();
        };
        let step = self.vault_step(cx);
        let mut fields = vec![
            &form.name,
            &form.host,
            &form.port,
            &form.user,
            &form.key,
            &form.group,
            &form.tags,
            &form.password,
        ];
        // A collapsed section is skipped; its fields are not on screen to land on.
        if form.advanced_open {
            fields.extend([&form.proxy_jump, &form.keep_alive]);
            fields.extend(&form.forwards);
            fields.extend([
                &form.vault_key,
                &form.password_command,
                &form.sudo_password_command,
            ]);
        }
        match step {
            VaultStep::None => {}
            VaultStep::Unlock => fields.push(form.unlock.selected(cx).1),
            VaultStep::Create => fields.extend([&form.unlock.passphrase, &form.vault_repeat]),
        }
        fields.into_iter().map(|f| f.focus_handle(cx)).collect()
    }

    fn on_form_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close_form(window, cx),
            "enter" => self.submit_form(window, cx),
            "tab" => {
                let fields = self.visible_fields(cx);
                let at = fields
                    .iter()
                    .position(|f| f.is_focused(window))
                    .unwrap_or(0);
                let delta = if event.keystroke.modifiers.shift {
                    -1
                } else {
                    1
                };
                let next = crate::tabs::step(at, fields.len(), delta);
                if let Some(f) = fields.get(next) {
                    window.focus(f, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.vault_step(cx);
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if form.busy {
            return;
        }
        if let Some(e) = Self::saved(cx).store_error() {
            form.error = Some(e.to_owned());
            return cx.notify();
        }
        let draft = Draft {
            name: read(&form.name, cx),
            host: read(&form.host, cx),
            port: read(&form.port, cx),
            user: read(&form.user, cx),
            identity_file: read(&form.key, cx),
            group: read(&form.group, cx),
            tags: read(&form.tags, cx),
            vault_key: read(&form.vault_key, cx),
            password_command: read(&form.password_command, cx),
            sudo_password_command: read(&form.sudo_password_command, cx),
            proxy_jump: read(&form.proxy_jump, cx),
            forward_agent: form.forward_agent,
            keep_alive: read(&form.keep_alive, cx),
            forwards: form.forwards.iter().map(|f| read(f, cx)).collect(),
        };
        let editing = form.editing;
        let current = Self::saved(cx).list();
        let others: Vec<&str> = current
            .iter()
            .enumerate()
            .filter(|(ix, _)| Some(*ix) != editing)
            .map(|(_, c)| c.name.as_str())
            .collect();
        let connection = match connections::validate(&draft, &others, current) {
            Ok(c) => Connection {
                proxy_command: form.proxy_command.clone(),
                agent_socket: form.agent_socket.clone(),
                clipboard_always: editing
                    .and_then(|ix| current.get(ix))
                    .is_some_and(|c| c.clipboard_always),
                ..c
            },
            Err(e) => {
                form.error = Some(e);
                return cx.notify();
            }
        };
        let password = read(&form.password, cx);
        let vault = match step {
            VaultStep::None => VaultInput::Nothing,
            VaultStep::Unlock => match form.unlock.read(cx) {
                Ok((typed, _)) => VaultInput::Unlock(typed),
                Err(message) => {
                    form.error = Some(message.into());
                    return cx.notify();
                }
            },
            VaultStep::Create => {
                let passphrase = read(&form.unlock.passphrase, cx);
                if passphrase.is_empty() {
                    form.error = Some("Enter the vault passphrase to save the password.".into());
                    return cx.notify();
                }
                if passphrase != read(&form.vault_repeat, cx) {
                    form.error = Some("The vault passphrases differ.".into());
                    return cx.notify();
                }
                VaultInput::Create(SecretString::from(passphrase))
            }
        };
        let key = Key::Password {
            user: connection.user.clone(),
            host: connection.host.clone(),
            port: connection.port,
        };
        match Self::update_saved(cx, |saved, cx| {
            saved.save(
                editing,
                connection,
                crate::saved_connections::Origin::Local,
                cx,
            )
        }) {
            Ok(_) => {}
            Err(e) => {
                if let Some(form) = self.form.as_mut() {
                    form.error = Some(e.to_string());
                }
                return cx.notify();
            }
        }
        if password.is_empty() {
            self.activity(format!("Saved {}", draft.name.trim()), cx);
            return self.close_form(window, cx);
        }
        if let Some(form) = self.form.as_mut() {
            form.busy = true;
            // The connection itself is saved; from here on the form stays open only for the
            // vault, and can be re-submitted after a wrong passphrase.
            form.editing = Self::saved(cx)
                .list()
                .iter()
                .position(|c| c.name == read(&form.name, cx).trim());
        }
        cx.notify();
        self.save_password(key, SecretString::from(password), vault, cx);
    }

    /// Unlocks or creates the vault as needed, stores the password and saves, the scrypt work
    /// off the UI thread (about a second each). An open vault never leaves the keeper, so other
    /// tabs keep reading it while this writes, and the write is ordered with every other one.
    fn save_password(
        &mut self,
        key: Key,
        password: SecretString,
        vault: VaultInput,
        cx: &mut Context<Self>,
    ) {
        let unlocking = match vault {
            VaultInput::Unlock(typed) if Keeper::locked(cx) => {
                Some(Keeper::attempt(Some(typed), cx))
            }
            VaultInput::Create(passphrase) if !Keeper::exists(cx) => {
                Keeper::adopt(Vault::new(passphrase), cx);
                None
            }
            _ => None,
        };
        cx.spawn(async move |this, cx| {
            let answer = match unlocking {
                Some(task) => task.await,
                None => Answer::Opened,
            };
            let result = if answer == Answer::Opened {
                match this.update(cx, |_, cx| Keeper::store(key, password, cx)) {
                    Ok(Some(task)) => task.await,
                    Ok(None) => Err("Vault: it was locked before the password was saved.".into()),
                    Err(_) => return,
                }
            } else {
                let why = answer.message().unwrap_or_default();
                Err(format!(
                    "{why} The connection is saved; the password is not."
                ))
            };
            let next = answer.ask();
            let _ = this.update_in(cx, |shell, window, cx| match result {
                Ok(()) => {
                    shell.activity("Password saved in the vault", cx);
                    shell.close_form(window, cx);
                }
                Err(message) => {
                    if let Some(form) = shell.form.as_mut() {
                        form.busy = false;
                        form.error = Some(message);
                        form.unlock.follow(next);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// First click asks, second click removes. Saved passwords stay in the vault.
    pub(crate) fn delete_connection(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.confirm_delete != Some(ix) {
            self.confirm_delete = Some(ix);
            return cx.notify();
        }
        self.confirm_delete = None;
        match Self::update_saved(cx, |saved, cx| saved.remove(ix, cx)) {
            Ok(Some((name, _))) => {
                // The same step as ⌘Z, so the Alert and Edit → Undo never disagree.
                self.alert(
                    Alert::new(format!("Removed {name}"))
                        .action("Undo", |s, w, cx| s.undo_hosts(w, cx)),
                    cx,
                );
            }
            Ok(None) => {}
            Err(e) => self.alert_failed(e.to_string(), cx),
        }
        cx.notify();
    }

    /// "Always for this host": every open session of the host stops asking and its waiting
    /// write goes through. A saved connection keeps it across relaunches; a `~/.ssh/config`
    /// host has none, so there it lasts while those sessions do.
    pub(super) fn keep_clipboard_always(
        &mut self,
        session: &Entity<Session>,
        cx: &mut Context<Self>,
    ) {
        let alias = session.read(cx).alias().to_owned();
        match Self::update_saved(cx, |saved, cx| saved.set_clipboard_always(&alias, cx)) {
            Ok(_) => {}
            Err(e) => self.alert_failed(format!("Could not save {alias}: {e}"), cx),
        }
        let others: Vec<Entity<Session>> = self
            .tabs
            .iter()
            .flat_map(|t| t.panes())
            .filter_map(|p| p.session())
            .filter(|s| *s != session && s.read(cx).alias() == alias)
            .cloned()
            .collect();
        for other in others {
            other.update(cx, |s, cx| {
                s.allow_clipboard_always();
                s.answer_clipboard(crate::clipboard::Answer::Once, cx);
            });
        }
        self.forget_decisions_of(&alias, cx);
        cx.notify();
    }
}

/// A typed password is what makes the form need the vault; an empty field never asks the Keychain.
fn wants_keychain(password: &str) -> bool {
    !password.is_empty()
}

#[cfg(test)]
mod keychain_tests {
    use super::wants_keychain;

    #[test]
    fn only_a_typed_password_makes_the_form_ask_the_keychain() {
        assert!(!wants_keychain(""));
        assert!(wants_keychain("x"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    //! The connection form's own idea of prod: it follows what is typed, before anything is saved.

    use crate::connections::Connection;
    use crate::shell::testing::TestShell;

    /// Whether the form, once `typed` (group, tags) is in its fields, says its Host is prod.
    fn says_prod(group: &str, tags: &str) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        shell.update(|s, window, cx| {
            let draft = Connection {
                name: "web".into(),
                host: "10.0.0.5".into(),
                port: 22,
                user: "deploy".into(),
                ..Connection::default()
            };
            s.open_form(None, Some(draft), window, cx);
            let form = s.form.as_ref().unwrap();
            form.group
                .update(cx, |i, cx| i.set_text(group.to_owned(), cx));
            form.tags
                .update(cx, |i, cx| i.set_text(tags.to_owned(), cx));
            s.form.as_ref().unwrap().is_prod(cx)
        })
    }

    #[test]
    fn the_form_says_prod_as_soon_as_a_tag_or_the_group_typed_makes_the_host_one() {
        assert!(!says_prod("", ""));
        assert!(says_prod("", "eu, prod"));
        assert!(says_prod("", "Production"));
        assert!(says_prod("PROD", ""));
        assert!(says_prod("  production ", "eu"));
    }

    #[test]
    fn the_form_does_not_say_prod_for_a_name_that_only_contains_it() {
        assert!(!says_prod("", "preprod, prod-eu"));
        assert!(!says_prod("preprod", "eu"));
        assert!(!says_prod("staging", ""));
    }
}
