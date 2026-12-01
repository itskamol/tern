// Adapted from zeron crates/ui/src/lib.rs (window options) (MIT).
//! The main window: frosted shell, titlebar with tabs, host sidebar and the main panel.

use std::path::PathBuf;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseUpEvent, SharedString, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions, actions, div,
    point, px, size,
};
#[cfg(debug_assertions)]
use tern_ssh::ConnectSpec;
use tern_ssh::HostEntry;

use crate::chrome::{self, DragGhost, SidebarResize, WidthTween};
use crate::main_area::{FocusTarget, MainArea, OpenOverlay, Overlay, Route};
use crate::picker::Picker;
use crate::saved_connections::{CatalogChanged, SavedConnections};
use crate::session::{Launch, Session, Status};
use crate::settings::{self, SIDEBAR_DEFAULT, Settings};
use crate::split::{self, PaneId};
use crate::statusline;
use crate::tab_set::{TabSet, TabStore};
use crate::tabs;
use crate::tabs_store::DiskTabs;
use crate::theme::Theme;

actions!(
    tern,
    [
        ToggleSidebar,
        OpenFiles,
        ToggleFilesPanel,
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        NewConnection,
        SplitRight,
        SplitDown,
        SplitRightWithHost,
        SplitDownWithHost,
        ResizePaneLeft,
        ResizePaneRight,
        ResizePaneUp,
        ResizePaneDown,
        EqualizePanes,
        ZoomPane,
        ClosePane,
        FocusPaneLeft,
        FocusPaneRight,
        FocusPaneUp,
        FocusPaneDown,
        OpenSettings,
        ShowAbout,
        CheckForUpdates,
        OpenPortForwards,
        ToggleBroadcast,
        ToggleSessionLogging,
        RenameTab,
        OpenThemePicker
    ]
);

#[path = "shell_agent_vault.rs"]
mod agent_vault_ui;
#[path = "shell_agents.rs"]
mod agents_ui;
#[path = "shell_broadcast.rs"]
mod broadcast_ui;
#[path = "shell_files_panel.rs"]
mod files_panel_ui;
#[path = "shell_files.rs"]
mod files_ui;
#[path = "shell_pane.rs"]
mod pane_ui;
use pane_ui::{Content, Pane, Tab, TermPane};
#[path = "shell_forwards.rs"]
mod forwards_ui;
pub(crate) use forwards_ui::{ClearTerminal, FillPassword};
pub(crate) use history_ui::ToggleCommandHistory;
#[path = "shell_history.rs"]
mod history_ui;
#[path = "shell_look.rs"]
mod look;
#[path = "shell_menu.rs"]
mod menu;
#[path = "shell_messages.rs"]
mod messages_ui;
#[path = "shell_open.rs"]
mod open;
#[path = "shell_overlay.rs"]
mod overlay_ui;
#[path = "shell_sample.rs"]
mod sample_ui;
#[path = "shell_settings.rs"]
mod settings_ui;
#[path = "shell_split.rs"]
mod split_ui;
#[path = "shell_start_page.rs"]
mod start_page_ui;
#[path = "shell_sync.rs"]
mod sync_ui;
#[path = "shell_tabs.rs"]
mod tabs_ui;
#[path = "shell_term_options.rs"]
mod term_options;
#[path = "shell_update.rs"]
mod update_ui;
#[path = "shell_vault_page.rs"]
mod vault_page_ui;
#[path = "shell_vault.rs"]
mod vault_ui;
#[path = "shell_view.rs"]
mod view;

pub(crate) use messages_ui::{Alert, CubicBezier};
#[path = "shell_themes.rs"]
mod themes_ui;

pub(crate) use crate::theme_picker::ThemeTarget;

#[cfg(test)]
#[path = "shell_command_tests.rs"]
mod command_tests;
#[cfg(test)]
#[path = "shell_connect_tests.rs"]
mod connect_tests;
#[path = "shell_connections.rs"]
pub(crate) mod connections_ui;
#[path = "shell_hostlist.rs"]
mod hostlist;
#[path = "shell_import.rs"]
mod import_ui;
#[cfg(test)]
#[path = "shell_pane_host_tests.rs"]
mod pane_host_tests;
#[cfg(test)]
#[path = "shell_pane_names_tests.rs"]
mod pane_names_tests;
#[cfg(test)]
#[path = "shell_prod_marks_tests.rs"]
mod prod_marks_tests;
#[path = "shell_snippets.rs"]
mod snippets_ui;
#[cfg(test)]
#[path = "shell_testing.rs"]
pub(crate) mod testing;
#[cfg(test)]
#[path = "shell_window_tests.rs"]
mod window_tests;

pub(crate) use agents_ui::route_vault_transitions;
pub(crate) use hostlist::{FocusHostSearch, RedoHosts, UndoHosts};
pub(crate) use snippets_ui::ToggleSnippets;

pub(crate) fn main_window(cx: &App) -> Option<WindowHandle<Shell>> {
    cx.windows().into_iter().find_map(|w| w.downcast::<Shell>())
}

pub(crate) fn show_main_window(window: &Window, cx: &mut Context<Shell>) {
    window.activate_window();
    cx.activate(true);
    cx.notify();
}

/// Brings the open main window to the front, or opens a fresh one if the user closed it while the
/// local Agent broker kept running in the background.
pub(crate) fn ensure_main_window(cx: &mut App) -> anyhow::Result<WindowHandle<Shell>> {
    if let Some(handle) = main_window(cx) {
        let _ = handle.update(cx, |_, window, cx| show_main_window(window, cx));
        return Ok(handle);
    }
    let handle = open_main_window(cx)?;
    cx.activate(true);
    Ok(handle)
}

/// Opens the main window on the real configuration folder: the one place the window is handed
/// the folder, so every store it creates reads and writes there.
pub fn open_main_window(cx: &mut App) -> anyhow::Result<WindowHandle<Shell>> {
    let dir = settings::dir();
    open_main_window_in(cx, dir.clone(), Box::new(DiskTabs::new(dir)))
}

/// Opens the main window on the configuration folder it is given (`None`: there is none) and
/// the store that keeps the open tabs. It reads the real outside inputs (`Outside::real`): the
/// person's `~/.ssh/config`, log directory and `known_hosts`.
pub(crate) fn open_main_window_in(
    cx: &mut App,
    config_dir: Option<PathBuf>,
    tab_store: Box<dyn TabStore>,
) -> anyhow::Result<WindowHandle<Shell>> {
    open_main_window_with(cx, config_dir, tab_store, Outside::real())
}

/// What the window reads from outside its configuration folder. The opener takes it, so it
/// holds from the first Tab the last run left, and a test hands in its own.
#[derive(Debug, Clone)]
pub(crate) struct Outside {
    /// How a name that is no Saved connection's is read as an address.
    pub(crate) read_address: fn(&str) -> tern_ssh::Result<ConnectSpec>,
    /// Where a session log is written, one the person starts or one "log every session" starts;
    /// `None` when there is no home directory.
    pub(crate) session_logs: Option<PathBuf>,
    /// The `known_hosts` file every Session and Files tab panel the window dials looks a server up
    /// in, ahead of any a Saved connection names; `None`: the person's own.
    pub(crate) known_hosts: Option<PathBuf>,
}

impl Outside {
    /// The person's `~/.ssh/config` and `known_hosts`, and the log directory. A debug build takes
    /// `TERN_KNOWN_HOSTS` for the `known_hosts` file, to keep scripted logins out of the real one.
    pub(crate) fn real() -> Self {
        Self {
            read_address: ConnectSpec::parse,
            session_logs: crate::session_log::directory(),
            known_hosts: Self::dev_known_hosts(),
        }
    }

    #[cfg(debug_assertions)]
    fn dev_known_hosts() -> Option<PathBuf> {
        std::env::var_os("TERN_KNOWN_HOSTS").map(Into::into)
    }

    #[cfg(not(debug_assertions))]
    fn dev_known_hosts() -> Option<PathBuf> {
        None
    }
}

/// [`open_main_window_in`] over `outside`, for a test whose window must read nothing of the
/// person's.
pub(crate) fn open_main_window_with(
    cx: &mut App,
    config_dir: Option<PathBuf>,
    tab_store: Box<dyn TabStore>,
    outside: Outside,
) -> anyhow::Result<WindowHandle<Shell>> {
    let bounds = open::start_bounds(cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(900.), px(600.))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(14.))),
        }),
        app_owns_titlebar_drag: true,
        window_background: if crate::theme::BLURS_BEHIND {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        },
        app_id: Some("tern".into()),
        ..Default::default()
    };
    let recent = config_dir
        .as_deref()
        .map(hostlist::Recent::load)
        .unwrap_or_default();
    let window = cx.open_window(options, |_, cx| {
        cx.new(|cx| {
            let theme = Theme::zeron_dark();
            let settings = config_dir
                .as_deref()
                .map(Settings::load)
                .unwrap_or_default();
            let mut shell = Shell {
                focus: cx.focus_handle(),
                tabs: TabSet::new(tab_store, settings.reopen_tabs),
                drop_hint: None,
                settings,
                theme,
                form: None,
                confirm_delete: None,
                renaming: None,
                pane_numbers: false,
                broadcast: None,
                broadcast_picker: None,
                panels: Default::default(),
                transfers: cx.new(|cx| {
                    crate::transfers::Transfers::new(crate::platform::SshRuntime::handle(cx), cx)
                }),
                main_area: MainArea::new(),
                _subs: Vec::new(),
                error: None,
                picker: None,
                history: Default::default(),
                sidebar_tween: None,
                sample: None,
                theme_picker: None,
                recording: None,
                record_notice: None,
                record_interceptor: None,
                sync_ui: None,
                vault_ui: None,
                activity: messages_ui::ActivityUi::default(),
                agents: agents_ui::AgentsUi::default(),
                tab_scroll: tabs::StripScroll::default(),
                context_menu: None,
                hostlist: hostlist::HostList::new(&theme, recent, cx),
                settings_search: settings_ui::SettingsSearch::new(&theme, cx),
                snippets: snippets_ui::SnippetsUi::load_in(config_dir.as_deref()),
                import: None,
                frame: look::FrameState::default(),
                system_light: false,
                update_subs: Vec::new(),
                _clock: None,
                config_dir,
                outside,
            };
            shell._subs = vec![
                cx.subscribe(
                    &shell.transfers,
                    |s, _, done: &crate::transfers::Finished, cx| s.on_transfer_finished(done, cx),
                ),
                cx.observe(&shell.transfers, |s, _, cx| s.on_transfers_changed(cx)),
                cx.subscribe(
                    &SavedConnections::global(cx),
                    |s, _, _: &CatalogChanged, cx| s.on_catalog_changed(cx),
                ),
            ];
            shell
        })
    })?;
    window.update(cx, |_, window, cx| {
        let shell = cx.entity();
        window.on_window_should_close(cx, move |_, cx| {
            shell.update(cx, |s, cx| s.close_allowed(cx))
        });
    })?;
    window.update(cx, |shell, window, cx| {
        shell.reapply(settings::Reapply::all(), cx);
        shell.sync_display_preferences(cx);
        crate::drawables::apply(window);
        // Resize, full screen and display changes all move the bounds; re-apply is a no-op
        // while the count holds.
        cx.observe_window_bounds(window, |_, window, _| {
            crate::drawables::apply(window);
        })
        .detach();
        // macOS posts no notification gpui forwards, so re-read the preference whenever tern
        // comes to the front: the user changes it in System Settings, then switches back.
        cx.observe_window_activation(window, |shell, window, cx| {
            crate::platform::apply_reduce_motion(shell.settings.reduce_motion, cx);
            shell.sync_display_preferences(cx);
            if window.is_window_active() {
                for session in shell
                    .tabs
                    .iter()
                    .flat_map(|t| t.panes())
                    .filter_map(Pane::session)
                {
                    session.update(cx, |s, cx| s.nudge(cx));
                }
            }
        })
        .detach();
        shell.system_light = is_light(window.appearance());
        shell.retheme(cx);
        shell.install_input_colors(cx);
        shell.start_clock(cx);
        cx.observe_window_appearance(window, |shell, window, cx| {
            shell.system_light = is_light(window.appearance());
            shell.retheme(cx);
        })
        .detach();
        shell.attach_updates(cx);
        shell.tell_daily_check(cx);
        shell.tell_lock_rule(cx);
        shell.join_sync(window, cx);
        shell.attach_activity_log(cx);
        shell.attach_agents(cx);
    })?;
    // With no tab open nothing else holds focus, and gpui only dispatches key bindings along
    // the focused element's path, so the shell itself must be focused for ⌘T to work.
    window.update(cx, |shell, window, cx| window.focus(&shell.focus, cx))?;
    window.update(cx, |shell, window, cx| shell.restore_tabs(window, cx))?;
    Ok(window)
}

/// macOS's light appearances; the dark ones and anything new count as dark.
fn is_light(appearance: gpui::WindowAppearance) -> bool {
    matches!(
        appearance,
        gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
    )
}

pub struct Shell {
    focus: FocusHandle,
    /// The configuration folder this window and its stores were given; `None` when there is none.
    config_dir: Option<PathBuf>,
    /// What the window reads outside its configuration folder: how an address is read, where a
    /// session log is written and which `known_hosts` file it dials with.
    outside: Outside,
    settings: Settings,
    theme: Theme,
    form: Option<connections_ui::ConnectionForm>,
    confirm_delete: Option<usize>,
    tabs: TabSet<Pane>,
    /// A host being dragged over a pane: the pane and the side it would take.
    drop_hint: Option<(PaneId, split::Direction)>,
    /// The tab whose title is being edited in the strip.
    renaming: Option<tabs_ui::Rename>,
    /// ⌥⌘ is held: each pane of a split tab shows its number and host.
    pane_numbers: bool,
    /// Input typed in one tab also going to others, and the list that picks them.
    broadcast: Option<broadcast_ui::Broadcast>,
    broadcast_picker: Option<broadcast_ui::BroadcastPicker>,
    panels: forwards_ui::Panels,
    /// The copies in progress: the queue is the shell's, so closing a Files tab does not stop
    /// one.
    transfers: Entity<crate::transfers::Transfers>,
    /// Route (`ActiveTab` vs `Settings`), single overlay slot, and active rename tab id.
    main_area: MainArea<settings_ui::Section>,
    _subs: Vec<Subscription>,
    error: Option<String>,
    picker: Option<Picker>,
    history: history_ui::HistoryUi,
    sidebar_tween: Option<WidthTween>,
    /// The Settings sample terminal, alive only while a page showing it is open.
    sample: Option<Entity<tern_term::TerminalView>>,
    theme_picker: Option<overlay_ui::Mounted<crate::theme_picker::ThemePicker>>,
    /// The shortcut being recorded in Settings → Shortcuts, and why the last one was refused.
    recording: Option<crate::keymap::ShortcutId>,
    record_notice: Option<String>,
    record_interceptor: Option<Subscription>,
    sync_ui: Option<sync_ui::SyncUi>,
    vault_ui: Option<vault_ui::VaultUi>,
    /// Activity and Alerts raised so far, and the Activity list.
    activity: messages_ui::ActivityUi,
    agents: agents_ui::AgentsUi,
    tab_scroll: tabs::StripScroll,
    context_menu: Option<menu::ContextMenu>,
    hostlist: hostlist::HostList,
    settings_search: settings_ui::SettingsSearch,
    snippets: snippets_ui::SnippetsUi,
    import: Option<overlay_ui::Mounted<crate::import_sheet::ImportSheet>>,
    frame: look::FrameState,
    /// Whether macOS is in its light appearance; what `Appearance: System` follows.
    system_light: bool,
    /// This window's view of the app-owned [`crate::updates::Updates`].
    update_subs: Vec<gpui::Subscription>,
    _clock: Option<gpui::Task<()>>,
}

/// Debug builds: keep scripted logins out of the real ~/.ssh/known_hosts. The window reads this
/// once, in [`Outside::real`]; the broker, which has no window, asks for it here.
#[cfg(debug_assertions)]
pub(crate) fn with_dev_known_hosts(spec: ConnectSpec) -> ConnectSpec {
    ConnectSpec {
        known_hosts: Outside::dev_known_hosts().or(spec.known_hosts),
        ..spec
    }
}

impl Shell {
    /// `spec` as this window dials it: with the window's own `known_hosts` file when it has one,
    /// ahead of any `spec` names. Every Session and Files tab panel is dialled through this.
    pub(crate) fn dialled(&self, spec: ConnectSpec) -> ConnectSpec {
        ConnectSpec {
            known_hosts: self.outside.known_hosts.clone().or(spec.known_hosts),
            ..spec
        }
    }

    pub fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.is_overlay_open(Overlay::Picker);
        tracing::debug!(open, "picker_toggle");
        if open {
            return self.close_picker(window, cx);
        }
        if !self.open_overlay(Overlay::Picker, cx) {
            return;
        }
        self.picker = Some(Picker::new(cx));
        self.apply_focus(window, cx);
    }

    /// Closing hands focus back according to [`MainArea::focus_target`].
    pub fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            self.close_overlay(Overlay::Picker);
            self.apply_focus(window, cx);
        }
    }

    /// Applies a settings change and writes it out; a failed write is logged, not fatal.
    fn sidebar_target(&self) -> f32 {
        if self.settings.sidebar_collapsed {
            0.0
        } else {
            look::snap(self.settings.sidebar_width, self.frame.scale)
        }
    }

    /// The sidebar's width this frame: mid-tween while collapsing or expanding.
    fn sidebar_now(&self) -> f32 {
        self.sidebar_tween
            .and_then(|tween| tween.sample(std::time::Instant::now()))
            .map_or_else(
                || self.sidebar_target(),
                |w| look::snap(w, self.frame.scale),
            )
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let from = self.sidebar_now();
        self.update_settings(|s| s.sidebar_collapsed = !s.sidebar_collapsed, cx);
        self.sidebar_tween = Some(WidthTween::new(from, self.sidebar_target()));
    }

    /// Live drag: follows the pointer without writing the file on every move.
    fn on_sidebar_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        self.settings.sidebar_width = look::snap(chrome::dragged_width(x), self.frame.scale);
        self.settings.sidebar_collapsed = false;
        self.sidebar_tween = None;
        cx.notify();
    }

    fn resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(self.sidebar_now() - chrome::HANDLE_HALF_WIDTH))
            .w(px(chrome::HANDLE_HALF_WIDTH * 2.0))
            .occlude()
            .cursor_col_resize()
            .on_drag(SidebarResize, |_, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| DragGhost)
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|shell, event: &MouseUpEvent, _, cx| {
                    let reset = event.click_count == 2;
                    shell.update_settings(
                        |s| {
                            if reset {
                                s.sidebar_width = SIDEBAR_DEFAULT;
                            }
                        },
                        cx,
                    );
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|shell, _, _, _| shell.save_settings()),
            )
    }

    pub(super) fn settings_section(&self) -> Option<settings_ui::Section> {
        self.main_area.settings_section()
    }

    pub(super) fn in_settings(&self) -> bool {
        self.main_area.in_settings()
    }

    /// Moves the main area to `route`, clearing any Settings search query on the way out or when
    /// switching sections.
    pub(super) fn go_route(&mut self, route: Route<settings_ui::Section>, cx: &mut Context<Self>) {
        self.main_area.go(route);
        if !self.settings_search_input().read(cx).text().is_empty() {
            self.clear_settings_search(cx);
        }
    }

    pub(super) fn has_overlay(&self) -> bool {
        self.main_area.has_overlay()
    }

    pub(super) fn is_overlay_open(&self, overlay: Overlay) -> bool {
        self.main_area.is_overlay_open(overlay)
    }

    /// Claims the single overlay slot, dropping any replaced overlay's state. Returns `false` if a
    /// blocking overlay (such as `QuitAsk`) refused replacement.
    pub(super) fn open_overlay(&mut self, overlay: Overlay, cx: &mut Context<Self>) -> bool {
        match self.main_area.open_overlay(overlay) {
            OpenOverlay::Refused => false,
            OpenOverlay::Opened { replaced } => {
                if let Some(prev) = replaced
                    && prev != overlay
                {
                    self.drop_overlay_state(prev, cx);
                }
                true
            }
        }
    }

    pub(super) fn close_overlay(&mut self, overlay: Overlay) {
        self.main_area.close_overlay(overlay);
    }

    /// Dismisses any non-blocking overlay before switching route or moving focus to search.
    pub(super) fn dismiss_overlay_for_navigation(&mut self, cx: &mut Context<Self>) -> bool {
        match self.main_area.dismiss_overlay_for_navigation() {
            Ok(Some(prev)) => {
                self.drop_overlay_state(prev, cx);
                true
            }
            Ok(None) => true,
            Err(()) => false,
        }
    }

    fn drop_overlay_state(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        match overlay {
            Overlay::Picker => self.picker = None,
            Overlay::ConnectionForm => self.form = None,
            Overlay::Import => self.import = None,
            Overlay::SnippetPicker => self.snippets.clear_picker(),
            Overlay::SnippetForm => self.snippets.clear_form(),
            Overlay::History => self.history.clear_window(),
            Overlay::Theme => self.discard_theme_picker(cx),
            Overlay::Broadcast => self.discard_broadcast_picker(),
            Overlay::ContextMenu => self.context_menu = None,
            Overlay::QuitAsk => {}
        }
    }

    fn overlay_focus_handle(&self, overlay: Overlay, cx: &App) -> Option<FocusHandle> {
        match overlay {
            Overlay::Picker => self.picker.as_ref().map(|p| p.focus().clone()),
            Overlay::ConnectionForm => self.form.as_ref().map(|f| f.first_focus(cx)),
            Overlay::Import => self
                .import
                .as_ref()
                .map(|m| gpui::Focusable::focus_handle(&m.entity, cx)),
            Overlay::SnippetPicker => self.snippets.picker_focus(),
            Overlay::SnippetForm => self.snippets.form_focus(cx),
            Overlay::History => self.history.window_focus(cx),
            Overlay::Theme => self
                .theme_picker
                .as_ref()
                .map(|m| gpui::Focusable::focus_handle(&m.entity, cx)),
            Overlay::Broadcast | Overlay::ContextMenu | Overlay::QuitAsk => None,
        }
    }

    /// Applies [`MainArea::focus_target`]: overlay -> Settings -> focused pane -> window root.
    pub(super) fn apply_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .main_area
            .focus_target(self.tabs.active_tab().is_some());
        let focus = match target {
            FocusTarget::Overlay(overlay) => self
                .overlay_focus_handle(overlay, cx)
                .unwrap_or_else(|| self.focus.clone()),
            FocusTarget::Settings | FocusTarget::Root => self.focus.clone(),
            FocusTarget::FocusedPane => self
                .tabs
                .active_tab()
                .map_or_else(|| self.focus.clone(), |tab| tab.focus_handle(cx)),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Hands keyboard focus back according to [`MainArea::focus_target`].
    fn restore_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_focus(window, cx);
    }

    pub fn hosts<'a>(&self, cx: &'a App) -> &'a [HostEntry] {
        Self::saved(cx).hosts()
    }

    /// The app-owned Saved connections catalog (`hosts.json`), read through the window.
    fn saved(cx: &App) -> &SavedConnections {
        SavedConnections::global(cx).read(cx)
    }

    /// Changes the app-owned catalog through the window; its one write path is unchanged.
    fn update_saved<R>(
        cx: &mut App,
        f: impl FnOnce(&mut SavedConnections, &mut Context<SavedConnections>) -> R,
    ) -> R {
        SavedConnections::global(cx).update(cx, f)
    }

    pub fn picker_query(&self) -> String {
        self.picker
            .as_ref()
            .map(|p| p.query().to_string())
            .unwrap_or_default()
    }

    pub fn picker_mut(&mut self) -> Option<&mut Picker> {
        self.picker.as_mut()
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        tracing::warn!(error = %error, "connect_target_invalid");
        if self.tabs.active_tab().is_some() {
            self.alert_failed(
                format!("{}: {error}", crate::start_page::COULD_NOT_OPEN),
                cx,
            );
        } else {
            self.error = Some(error);
            cx.notify();
        }
    }
}

#[cfg(test)]
#[path = "shell_status_address_tests.rs"]
mod status_address_tests;
