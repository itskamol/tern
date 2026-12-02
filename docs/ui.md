# UI spec

tern's UI is modeled on zeron (https://github.com/zeronsh/zeron, MIT). Its feature list,
`docs/research/feature-inventory.md`, and its native GPUI code (`crates/ui/src/`) are the reference.
Reference screenshot: `apps/landing/public/assets/app-screenshot.jpg`.

## No-slop rules

- **Every number names its source, never eyeballing.** In order: zeron's source; then another named
  design system, adapted with an attribution header (the snackbar is from seed-design); then a value
  worked out from tern's own tokens, written as the sum (the Files panel width is the sidebar's,
  224–400, default 256). A number picked in a prototype is not a source. Each value below names
  where it came from. When the inventory (written for the old Electron app) and the native code
  disagree, the native code wins.
- **Nothing generic.** No stock gradients, no emoji in chrome, no default gpui-component look left
  untouched, no placeholder buttons that do nothing. A control ships working or doesn't ship.
- **Copy the implementation, not just the look.** Motion, sizing and the theme layer stack are taken
  from zeron's `motion.rs` / `theme.rs` / `shell.rs` and adapted, with the attribution header.
- **Checked by eye.** Each feature is accepted only after a screenshot of the running app is put next to
  zeron's (or the named source's) and looked at. Numbers that matter are measured from the running app.

## Window shell

| Feature | Value | Source |
| --- | --- | --- |
| Default / min size | 1320×880, min 900×600 | inventory §1.1 |
| Titlebar | transparent, custom-drawn strip, app owns drag | `crates/ui/src/lib.rs:393` |
| Traffic lights | at (14, 14), 38px titlebar row | `lib.rs:398` (code wins over inventory's 14,15) |
| Fullscreen | traffic lights hidden → chrome cluster reflows left | inventory §1.1 |
| Window background | macOS `Blurred` (material `Selection`), frosted shell, no picture; opaque under Reduce transparency and elsewhere | `theme.rs:1130`, `lib.rs:423` |
| Glass | blur 44, saturate 1.8, brightness 1.18 | inventory §1.12 |
| Type | Geist (UI), Geist Mono (terminal) | inventory §1.12 |
| Surfaces | `bg` → `surface` (+1 step) → `surface_raised` → `overlay`; hairline white borders | `theme.rs:610-640` |
| Text surfaces | The theme lists each opaque surface a text or a mark is drawn on (window, popup, terminal background; field, hover, filled row, active fill, the solid danger and accent fills, Settings card and a card's row under the pointer, buttons and the picked cursor-shape segment, each laid on the card (muted cannot hold there, so a button's words are main), Settings nav, Sync pill hover, a titlebar control's hover, a Tab badge on the active or hovered Tab or on a drop target and a Tab's close button under the pointer (main only), a menu row's key chip under the pointer, the Send to… button on a Files row and under the pointer on a picked one, a transfer's name conflict and a button on it under the pointer, each also under the Files panel's upload tint, the Files clipboard row, a Settings search hit on a card or on a card's row under the pointer, the vault's Delete under the pointer, a drop target, the Files panel under an upload and on it a picked row, the shell-folder line's box, the clipboard row and a control on it under the pointer; a status wash at 0.14 over any of them, LOG 0.18 and BCAST 0.22 over a Tab at rest, under the pointer, active or under a drag, and a field's selection 0.35 over each surface a text field is built on) and the texts and marks each may carry. Grounds and fills are each declared once with the list the walk goes over, so a new fill does not build until what it carries is listed; a site asks `Theme::text_on(text, surface)` or `Theme::mark_on(mark, surface)` | tern: `theme_surface.rs` (`Fill`, `Wash`), `theme_listing.rs` (`TAB`, `FIELD`) |
| Text at a draw site | Every text in the chrome on a surface of tern's palette asks `Theme::text_on` on the surface it is drawn on, and a mark `Theme::mark_on`; a fill that comes under the pointer names both surfaces (`text_on_hover`, `mark_on_hover`), a Files row that also lies under an upload all three (`text_on_each`); a debug build refuses a pairing the list does not name. The list is held to the draw sites by convention: a site names the surface it paints, and a listed surface it does not paint passes the walk and the debug build alike; `fill_layer_tests.rs` holds three sites (the sidebar's filled row, a Settings card, a Settings button at rest) to what they paint. A text field asks on its own surface each time it paints. Two places keep colours of their own, outside the list: an Alert (seed-design's inverted surface, `shell_toast.rs`) and the pill that follows a drag of files (`drag_ghost`); the Agents' screens (the Agent Decision card, the Agent vault card, Settings → Agents) are outside it too. An element's own opacity is outside it as well, and outside rule 10: an unfocused Pane's terminal in a split (`UNFOCUSED_OPACITY`; the Pane's badges are drawn over it at full strength), an import row already in tern (its box at 0.4), and motion (a connecting dot's breath, an Alert coming and going, a switch's thumb). The craft check (rule 10) is a pattern check, not a proof: it skips `theme.rs` and `theme_surface.rs`, and refuses in every other file a text colour or a colour the theme hands out (`text_on`, `mark_on`) given an opacity, and a `text_color(` that reads a palette colour off the theme whatever its receiver is called, the Agents' screens and the Alert's own colours outside that half; a colour put in a variable first, or a literal colour such as the drag pill's, is not seen; it is run on its samples (`scripts/craft-fixtures/`) each time | tern: `theme_surface.rs`, `text_input_colors.rs`, `shell_split.rs`, `scripts/check-craft.py` rule 10 |
| Marks | Not text, held to 3:1 and asked apart from text (`Theme::mark_on`), so no word takes a mark's colour: an icon is muted, a status icon or a dot is the status colour's mark shade (not its text shade), a faint mark (the idle dot, a close mark, a chevron, the connection form's Advanced chevron among them, at rest and under the pointer) is faint, a picked tick box's edge the accent mark; each at full strength. A menu's icons are marks too, the icon colour, picked or not; a Settings section's icon is the icon colour at rest and brightens with its label to main as the section is picked or pointed at (main holds 4.5:1 on each of the tab's surfaces). The faint colour is no text's colour and no draw site reads it | tern: `theme_surface.rs` `Mark::Icon`, `Mark::Status`, `Mark::Faint`, `shell_settings_nav.rs` `icon_ends` |
| Drop target | A Tab or a group's header a drag would land on: accent at 0.25; muted and secondary cannot hold on it in light, so its words, its count and `zoomed` badges and its close mark are main while the drag is over it, and an idle dot on it, faint at 2.68:1 in light, takes the icon colour. The Files panel under files from Finder: accent at 0.08; a picked row's size and date are main there (muted holds 4.30:1 on the active fill over the tint in light), and so is a name field's placeholder while anything is dragged (a field cannot tell a drag over the tint from another) | tern: `Fill::DropTarget`, `Fill::Upload`, `Fill::UploadPicked`, `Fill::UploadHover`, `Fill::UploadClipboard`, `indicator.rs` `Dot::color`, `files_panel_colors.rs` |
| Text contrast | Every text drawn in tern's palette on its own opaque surfaces 4.5:1 (main on the window 7:1), every mark (a dot, an icon, a close mark) 3:1: composited, rounded to 8 bits, WCAG ratio; in light and dark, at both densities (1× with Sharper text and 2×), with and without Increase contrast. Outside it: an Alert and the pill that follows a drag of files keep colours of their own, a Host's terminal scheme is its own (under the status line, and under the Files panel while a Session is in front), and the Agents' screens (the Agent Decision card, the Agent vault card, Settings → Agents) are outside it | tern: `theme_tests.rs` |
| Active fill | Light ink 0.09 (was 0.10), dark 0.10 | tern: `theme.rs` `row_active` |
| Secondary, placeholder | The dimmest 5 % step of muted that holds on every surface listing it; full muted under Increase contrast; secondary also at 1× with Sharper text. Light: both are muted. Dark: secondary #929296, placeholder #8a8a8e | tern: `theme_surface.rs` `shades` |
| Status text shade | A status colour as plain text, mixed toward main in 5 % steps by the fewest that hold everywhere it is listed: light danger 5 steps (a Settings button under the pointer, on its card, is its darkest surface), warning and success 2; accent and every dark colour 0 | tern: `theme_surface.rs` `shades` |
| Status mark shade | A status colour as a mark, mixed toward main in 5 % steps by the fewest that hold 3:1 everywhere it is listed: light danger 1 step (the vault's Delete under its own pointer, ink 0.10 over a card's row under the pointer, holds the palette's danger at 2.98:1); every other colour, light and dark, 0 | tern: `theme_surface.rs` `shades`, `mark_holds` |
| Files panel name field | No fill of its own on the active fill (a picked row being renamed, or the new-folder row), accent outline only; it had the field fill before (a field fill over the active fill held muted placeholder at 4.41 in light). Its text is asked on the active fill and on it over the upload tint, its placeholder main during a drag | tern: `files_panel_view.rs` `edit_field`, `files_panel_colors.rs` `edit_field`, `Theme::input_colors_tinted` |
| Named strengths | Sidebar title, row name, Sync word: main at 0.8 (0.9 at 1× with Sharper text); menu row: main at 0.9; each drawn as main at that strength, and checked laid on every surface that lists it | tern: `theme_surface.rs` |

## Sidebar (hosts instead of sessions)

| Feature | Value | Source |
| --- | --- | --- |
| Width | drag-resize 224–400px, default 256, persisted (inventory §1.3 says 208; native code wins) | `settings.rs` `SIDEBAR_MIN`/`MAX`/`DEFAULT` |
| Collapse | width → 0 over 200ms ease-out; main area goes full-bleed (radius/border melt) | inventory §1.3 |
| Separator | double-click resets width; arrow keys nudge ±16px | inventory §1.3 |
| Rows | name, host at the end, status dot | §1.6, adapted |
| Row address | the short address at the end: the host, `:port` only when not 22, none when it is the name; whole, else the host without its port, else nothing, never cut | counted at 0.6 em a character (`CHAR_EM`: in Geist lower case averages 0.53 em and a digit runs to 0.66); `host_description.rs` `HostDescription`, `chrome_list.rs` `fit_meta` |
| Row tip | the full address, `user@host` with `:port` only when not 22, whenever the row does not show its short address whole | `host_description.rs`, `chrome_list.rs` `tip` |
| Row name | shortened once, in the middle, to what the row has beside its address and to 26 at most; never also cut at its end; a name whose glyphs run wider than the estimate ends in an ellipsis | 26 the sidebar row's from before the chrome list (`NAME_MAX`); `host_description.rs` `shorten`, `chrome_list.rs` `fit_name` |
| Unsaved Host | a Host with no Saved connection behind it, a row of the import sheet, is described from its name and address: no group, never prod; a Pane under a name no Saved connection has lights no row | `host_description.rs` `HostDescription::unsaved`, `ChromeList::is_prod` |
| Grouping | flat or grouped (ssh config file / tag), persisted | §1.6 |
| Row width budget | sidebar width less list padding (2×8), row padding (2×8), status dot slot (13) and row gaps (2×8) = 61 px, plus 12 px group indent = 73 px for a grouped row; address takes at most 55 % | `chrome_list.rs` `row_inner_width` (`LIST_PAD_X`, `GROUP_INDENT`, `ROW_PAD_X`, `DOT_SLOT`, `ROW_GAP`, `META_SHARE`), which the sidebar draws with |
| Sidebar list | decided once outside drawing (ungrouped first, then groups A–Z with folded groups omitted, or ranked search matches); drawing and ↑/↓ movement read the same list | `chrome_list.rs` `SidebarList` |
| Row menu | Connect, Open in new tab, Edit…, Theme…, Remove | §1.6 Rename/Archive/Delete, adapted |
| Re-sort | rows glide to new position, 260ms cubic-bezier(0.22,1,0.36,1) | §1.6, `motion.rs` |
| PROD mark | solid badge: `PROD` on `danger`, white text in light (4.83:1) and near-black in dark (7.03:1) by the rule for text on an accent fill; 11 pt semibold, 6×1 padding, 4 radius, 6 gap from the name | the Decision details' `PROD` badge (11 pt, 6×1, 4); its room counted at 0.71 em a capital, the mean advance of P, R, O and D in Geist SemiBold (`CAP_WIDTH`); `theme_surface.rs` `Fill::Danger`, `Text::OnDanger`; `prod_mark.rs` |
| Row prod mark | after the name, fitted before the address: a row too narrow for both drops the address and keeps the mark; VoiceOver reads "production" straight after the name | `chrome_list.rs` `SidebarList` (`prod_mark::room`), `sidebar.rs` `row`, `sidebar_a11y.rs` |
| Form prod line | under the Tags field, in Settings' 12 pt description text: a tag or a group named `prod` or `production` marks the Host as prod; the `PROD` mark sits 6 after the form's title as soon as what is typed makes it one | `settings_widgets.rs` `description_text`; `shell_connection_view.rs`; `shell_connections.rs` `ConnectionForm::is_prod` |
| Edges | fade masks, no visible scrollbar | §1.6 |
| Row dot | the Host's own state, from every Pane whose name is the Saved connection's (never its address), in any Tab: waiting for input, then connecting, connected, closed, idle; no dot with no Session; the Files tab's Panes never count | `host_live.rs` `HostLive`, read through `chrome_list.rs` `ChromeList` |
| Row fill | the Host whose Pane is the Active tab's Focused pane (the keyboard's), or the row ↑/↓ reached; only the keyboard's row has full-strength text | `chrome_list.rs` `RowFill`, `sidebar.rs` `row` |
| Row fill value | ink 0.09 in light (was 0.11), 0.11 in dark; painted as the theme's layer for the filled row (translucent, so the window's blur shows through), which flattened onto the window colour is the surface the Host's address holds 4.5:1 on | `theme_surface.rs` `Fill::Filled`, `Theme::layer`, `sidebar_colors.rs` `row_fill` |
| Row texts | the name is main on the keyboard's row and the named row strength on the others; the address is secondary; each asked of the theme on the surface the row is drawn on (the filled row or the window colour) | `sidebar_colors.rs` `row_name`, `row_address`; `theme_surface.rs` `Text` |
| Sidebar texts | the title "Hosts" at the named title strength, the section and group labels in secondary, "No hosts match" in muted, each on the window colour | `sidebar_colors.rs` `title`, `section_label`, `no_match` |
| Row label (VoiceOver) | name, "production" when the Host is marked, address when it differs, then the words of the dot's state (none for idle) | `sidebar_a11y.rs` `row_label`, `HostDescription::label` |
| Sync pill marker | 6 pt status dot after "Sync" at the pill's 8 px gap: accent breathing while running, still warning ring while waiting for a choice, danger after failure until a sync succeeds (a wait for the vault keeps it), none otherwise; still under Reduce motion, nothing ticks when idle | `status_dot.rs` `draw`, `chrome_list.rs` `SyncPill`, `sidebar.rs` `footer` |
| Sync pill tip & label (VoiceOver) | "Sync" when no sync has run, else "Sync, <Settings → Sync sentence>": automatic sync waiting for the vault while it waits, else the last sync's sentence, which is also what the tip says while a sync runs (the marker breathes; the words are the last outcome's) | `sync_module.rs` `SyncState`, `chrome_list.rs` `SyncPill`, `hover.rs` `Tip` |

## Tabs and terminal

| Feature | Value | Source |
| --- | --- | --- |
| Tabs | in the titlebar strip; drag-reorder with 150ms sliding transforms (`TAB_SLIDE`) | §1.10, `motion.rs` |
| Tab status badges | `LOG` (danger at 0.18) and `BCAST` (accent at 0.22) washes with `Main` text; count and `zoomed` badges use `Main` text on the active or hovered Tab and under a drag that would land on it (`Fill::DropBadge`), `Muted` on an inactive resting Tab; close mark `×` uses `Mark` (`faint` at full strength, `Main` on hover and on a drop target) | `Theme::wash` in `theme_surface.rs` (LOG and BCAST as their washes were), `state_badge`, `badge_colors` and `tab_pill` in `tabs.rs` |
| Context menu text | regular rows ask the theme for `MenuRow` (main at 0.9), destructive rows for `Plain(Danger)`, on the popup and on `(Popup, Active)`; their icons are marks, the icon colour and the danger mark; a row's key chip is muted on its hover fill over the row at rest and over the active fill under the pointer (`(Popup, HoverOnActive)`); row hover uses `row_active` (light ink 0.09, dark 0.10) | `Fill::Active` and `Text::MenuRow` in `theme_surface.rs`, `MenuRowColors` in `shell_menu.rs`, `kbd` in `picker.rs` |
| Host picker text | active and hovered rows use `row_active` (light ink 0.09, dark 0.10); a row's name and address are asked at rest and under the pointer (`host_row`, on the ground it sits on); `Recent` asks for `Secondary` on `(Popup, Active)`; empty-query text asks for `Placeholder` on `(Popup, None)` | `Fill::Active` in `theme_surface.rs`, `render` in `picker.rs` |
| Tab actions | middle-click close, titlebar `+` opens the host picker, Cmd+1…9, Cmd+Shift+[ / ] | §1.10, adapted |
| Tab state | title from OSC title, status dot, "[disconnected: reason]" banner + Reconnect | §1.10 "[process exited N]", adapted |
| Status dot | one drawing for a sidebar row (13 pt slot, 6 pt dot), a Tab and the status line (6 pt): the state's tone at full strength, a ring while waiting for input, and no per-place opacity; its colour asked on the surface it is drawn on | `status_dot.rs` `draw`, `indicator.rs` `Dot::color` |
| Connecting dot | breathes 2.4 s, opacity 0.08→1, in the sidebar, on the Tab and in the status line together; still under Reduce motion; nothing ticks while no dot is connecting | `status_dot.rs` `draw`, §1.12 |
| Idle dot | the faint colour at full strength; holds 3:1 on every surface a dot is drawn on (the shell, a filled row, a Tab at rest, under the pointer or active, the Sync pill under the pointer, the status line), in every look; on a drop target, where faint holds 2.68:1 in light, the icon colour | `status_dot.rs`, `indicator.rs` `Dot::color` (`Mark::Faint`) |
| Input coalescing | 12ms | §1.10 |
| Resize debounce | 80ms | §1.10 |
| Terminal bg | #090909 + full ANSI palette from the theme | §1.10 |
| Pane theme | each Pane draws its own Host's terminal theme, whichever Host the Tab was opened on; applying themes again keeps that | each Host's terminal theme in Settings, `restyle_tabs` in `shell_look.rs` |
| Main area bg | the Focused pane's Host's terminal theme, so the background changes with the focus; the default behind a Files tab and with no Tab, so a Saved connection named Files lends nothing | the terminal theme as tern drew it behind one Pane, `panel_background` in `shell_look.rs` |
| Start page | with no Tab: the heading and detail line as before (the heading held to the lists' 420 pt column and centred in it; a failure's reason wraps inside it, held to two lines, ending in an ellipsis, as the count gives it, and the whole reason as the heading's tip; the title's line is 24 pt, what gpui gives 15 pt text), the two buttons when the page says nothing is saved, then the recent Hosts newest first, then four command rows; a centred column, 16 pt gaps, 16 pt kept clear above and below, lists 420 pt wide; never scrolls | the empty view's column and its 16 gap as tern drew it before the Start page; 420 the width of the sheets laid over the Main area (`shell_files.rs` quit and name-taken sheets); `start_page::size`, `Heading`, `render_start_page` in `shell_start_page.rs` |
| Start page recent row | a host picker row on the terminal background: name and address, 31 pt high (a 23 pt `text_sm` line with 4 pt above and below, never under 30), 12/4 pt padding, 10 pt radius, the active fill under the pointer; a click connects as a picker click does; names with no Saved connection are left out; only whole rows that fit, none when not one fits | the one row both draw (`host_row` and `row::PAD_X`, `PAD_Y`, `MIN_HEIGHT`, `RADIUS` in `picker.rs`), which `start_page::size` (`RECENT_MIN`, `RECENT_PAD_Y`, `RECENT_ROW`) reads for its count; `recent_row` in `shell_start_page.rs`, `StartPage::of` in `start_page.rs` |
| Start page command row | New tab (pick a host), New connection, Files tab, Open settings: the chord from the keymap and the name from the Commands table, in a 29 pt row with 8 pt padding and 8 pt radius, 8 pt apart as the hints were, the sidebar's filled-row layer (`Fill::Filled`) under the pointer, its chord main and name muted on that surface; a click dispatches the command's action; always shown | the sidebar Host row's height, padding and radius (`row` in `sidebar.rs`) around the empty view's hint row (12 gap, 44 chord column) and its 8 gap; `render_start_page` in `shell_start_page.rs`, `START_COMMANDS` in `start_page.rs` |
| Tab menu, host | "New tab to this host" and "Theme…" act on the Focused pane's Host | `Tab::front` in `tab_set.rs`, `open_tab_menu` in `shell_menu.rs` |
| Host picker for a split | a pick opens in the new Pane whether made with ↩ or a click; a click does not open a Tab | `pick_host` in `picker.rs` |
| PROD mark on a picker or recent row | the `PROD` mark 6 after the Host's name when the Host is prod; a name too long for the row ends in an ellipsis and the mark keeps its width; the row reads "name, production, address" to VoiceOver (a picker row had no label before) | the mark and its gap (`prod_mark::mark`, `prod_mark::GAP`), `HostDescription::label` in `host_description.rs`, `host_row` in `picker.rs` (which takes the ground it sits on), `recent_row` in `shell_start_page.rs` |
| PROD mark on a Tab | the mark after the title when the Focused pane's Host is prod, never cut; the title keeps the 18 characters any Tab keeps before its middle is cut, and when the Tab is short of room the title's own box shrinks first; a prod Tab is the mark's room wider at the narrowest and at the widest; the label reads "title, production". Limit: a Tab's width is known only after layout, so on a crowded strip a title already shortened in the middle can still be cut at its end | a Tab's 18 characters and 72 to 200 pt (`TITLE_CHARS`, `MIN_WIDTH`, `MAX_WIDTH` in `tabs.rs`) and the mark's room (`prod_mark::room`); `TabInfo::title`, `tab_label` and `tab_pill` in `tabs.rs`, `ChromeList::is_prod` |
| PROD mark in the status line | the mark 6 after the address, never cut: the address gives way to it. Limit: the mark is the Saved connection's, by name; a Session that outlives an edit of its Host shows the address it dialled with the mark the Host has now, until it is closed | the mark and its gap (`prod_mark::GAP`), `statusline::render`, `Shell::active_host_is_prod` |
| PROD mark on a broadcast row | lists every other open Session Pane (across Tabs and within a split Tab; duplicate hosts in a split carry `#N` in reading order); the mark 6 after the row's name, cut once in the middle to 18 characters as the Tab strip cuts it (`TITLE_CHARS`), so names that differ at their end stay apart; the popover is 340 pt wide so an 18-character name fits beside the mark and "not connected" without being cut a second time (a name of unusually wide letters still ends in an ellipsis); a row that can be picked is a check box that reads "name, production" and whether it is on; a row that is not connected is plain text that reads "name, not connected", with no toggle and no tick box drawn (its 14 pt place and 10 gap kept, so names start in one column) | the mark and its gap (`prod_mark::GAP`), `PICKER_WIDTH`, `BroadcastRow` and `render_broadcast_picker` in `shell_broadcast.rs` |
| Reconnect | backoff, keeps scrollback | §1.10 |
| Connect a Host with a closed or idle Session | a live Session is what it dialled; the row is the Saved connection's, and a dial from it uses what the Saved connection says now. The row goes to the Pane its state comes from; when that Pane's Session is closed or idle and its user, host, port, jump hosts or proxy command are no longer the Saved connection's, the Host is opened that way in that Pane's place (no second Pane), and the replaced Pane's terminal goes with it (a limit); otherwise the Session is dialled again. The Tab menu's "Reconnect" and Enter in a closed Pane are the Session's own: they dial what it dialled | `shell_open.rs` `Shell::connect_host`, `dials_the_same` |
| Status line address | The Session's dialled `user@host`, with the port when it differs from 22, retained when a Saved connection is edited | the address a Session dialled (`Session::label`), written as the Host description writes it (`host_description::format_address`) |
| Settings → Connections address | Each Saved connection's name and address from its Host description | the Host description (`GLOSSARY.md`), `HostDescription::saved` |
| Vault password entry title | Host name when the address and port match a Host, otherwise the host with the port when it differs from 22 | the Host description's port rule (`GLOSSARY.md`), `describe_entry` in `shell_vault.rs` |

## Overlays and motion

| Feature | Value | Source |
| --- | --- | --- |
| Menus / popovers | `menu-in` 0.14s, scale 0.96 + translateY −2, origin tracks anchor | §1.12 |
| Tabs menu | each Tab named by its strip heading (person's title, else Focused pane's Host), middle-ellipsised at 40 chars, active Tab marked with `✓` | `tab_set.rs` (`Tab::heading`), `shell_menu.rs` |
| Port forwards popover | 340 wide, 6 inset, 12 radius, 11 pt muted title `Port forwards on <Tab heading>` (person's title, else Focused pane's Host); opened from the menu bar or a chord at the Main area's top-left, 8 off its edges | zeron `popover_card`, `tab_set.rs` (`Tab::heading`); 8 the margin a popover keeps from the window's edges (`POPOVER_MARGIN`, `main_area_popover_origin` in `shell_tabs.rs`) |
| Dialogs (password, host key) | `dialog-in` 0.18s, scale 0.96→1 | §1.12 |
| Entrances | `fade-in` 0.5s cubic-bezier(0.16,1,0.3,1), translateY 4→0 | §1.12 |
| Quick fades | 0.15s | §1.12 |
| Reduced motion | honours the OS setting; all motion off | §1.12 |
| Connecting indicator | zeron-pulse cell wave, 2.4s, staggered opacity 0.08→1 | §1.12 |

## Files panel

| Feature | Value | Source |
| --- | --- | --- |
| Width | the sidebar's range and default, drag from the left edge, double-click resets, persisted as `filesPanelWidth` | the sidebar's, above |
| Header | 34px, host name 13px | the Files tab's panel header |
| Row | 26px, name 12px, icon 15px, padding 8px, gap 6px | the Files tab's row (`files_tab_view.rs`), padding and gap trimmed for the narrower panel |
| Size column | 52px, 11px text | the Files tab's 64px less 12px, so a name keeps 83px at the default width |
| Modified column | 72px, 11px text; left out below 256px of panel | the Files tab's 92px less 20px; 256 − 16 − 15 − 52 − 72 − 3×6 = 83px of name, and below that the name would have under 70px |
| Breadcrumb | 22px parts, 12px text, the front clips | worked out from the row height less 4px |
| Footer | 11px text, Download button 26px | the Files tab's footer |
| Picked count | in the Name column's title ("3 selected") while rows are picked, 11px; the footer keeps its row for Rename, Delete and Download | at the default 256 (`SIDEBAR_DEFAULT`) the footer's three buttons leave no room for it: "1 selected" was cut to "1 s…" |
| Send to… button | 20px, 13px arrow, over the row's end 4 from the edge and 3 from the top, on the row's own colour laid over the row's; shown while the row is hovered or picked; under the pointer the active fill, and on a picked row ink at 0.16 over the row's (it was the border colour, which leaves the icon short of 3:1 under Increase contrast); the arrow is the icon colour on each | the row's 26px less 3 above and below; Solar's arrow-up turned right (the set's arrow-right); `files_panel_send.rs` `send_button` (`Fill::Badge`, `Fill::HoverBadge`, `Fill::DoubleHover`, `Fill::ControlOnActive`) |
| Send to… menu | the shell's context menu: 216 wide, 4 inset, 2 gap, 12 radius, at most 480 high; items 8×6 padding, 7 radius, 16px icon, 13px name over an 11px folder; a 1px hairline above Move | `shell_menu.rs` (`render_menu`) |
| Dragged rows | the Files tab's drag ghost ("Copy notes.txt", "Move 3 items" while ⌥ is held); over a session pane, the host drop zone's 0.22 accent tint and 1px accent edge on a clear layer over the whole pane, so the terminal never reflows; over a tab, the tab drag's 0.25 accent tint | the Files tab's `Dragged`; `drop_zone` in `shell_split.rs`; the tab strip's drag-over |
| Clipboard banner | under the path bar, 8 from the panel's sides and 4 above and below, 8 gap, 8×6 padding, 7 radius, the Finder drop tint behind it; 14px copy icon, 12px name over an 11px route, Paste as the footer's 26px primary button, a 20px Forget button with a 12px cross on a 5 radius hover; Paste only where the rows are not already | the clash row's frame and gap; the Send to… button |
| Move and "for the rest" boxes | 12px, 3 radius, accent when on | the clash sheet's 14px box, less 2 to sit beside 11–12px text |
| Transfer list | the Files tab's: 26px header with Cancel all, rows 12×4 padding, a 3px bar, 11px detail and route; at most 180 high, then it scrolls; under the panel's footer | the Files tab's transfer list (moved to `transfer_rows.rs`, shared by both) |
| Clash in a row | 8 inset, 7 radius, warning at 0.08 behind it; Skip, Keep both, Replace as the footer's 26px buttons, wrapping when narrow, a plain one's hover laid over the warning; "for the rest" main (it was muted, which holds there, 5.21:1 in light: main is the one text the conflict lists) | the panel's Finder drop tint (accent at 0.08); the footer's buttons; `transfer_rows.rs` `conflict_prompt` (`Fill::ConflictControl`) |
| Files metadata and transfer detail | Size and modified date are muted, as they were, but main on a picked row under an upload (as the Drop target row says); the route and the transfer detail, faint before, use secondary. The conflict prompt uses main on a warning wash at 0.08, and in the Files panel on that wash over the upload tint too (`Fill::UploadConflict`), its buttons under the pointer on both and its picked tick box's edge the accent mark on both, and the clipboard row's name uses main and its route secondary on accent at 0.08 (listing secondary there leaves every derived shade as it was) | `files_panel_colors.rs` `Row`, `files_tab_view.rs`, `transfer_rows.rs`, `files_panel_clip.rs` |
| Settings navigation and search | Selected navigation uses main on ink at 0.06 in light and 0.11 in dark. A search hit is main (it was the row's own colour) on accent at 0.22 over the card, or over a card's row under the pointer | `shell_settings_nav.rs`, `settings_widgets.rs` `highlighted`, `Fill::SettingsSearchHit`, `Fill::CardFieldSearchHit` |
| Settings buttons and Sync hover | Settings button ink at 0.06 at rest, the active fill on hover (light ink 0.09, it was 0.10; dark 0.10) and ink at 0.18 when selected. Sync hover uses ink at 0.09 | `settings_widgets.rs` `button`, `shell_settings.rs`, `sidebar.rs` |
| Cursor shape buttons | The picked one ink at 0.16 over the card; every word main (the unpicked ones were muted, which cannot hold on a button laid on a card) | `shell_term_options.rs`, `Fill::SegmentPicked`, `Fill::Button` |
| Vault Delete | Shown while its row is under the pointer; ink at 0.10 over the row's fill under its own pointer, as it was; its trash mark the danger mark on the row and under its own pointer | `shell_vault_page.rs`, `Fill::CardControl` |
| Text fields | A field's colours are asked on the surface it sits on each time it paints: the search field, a field on a popup or a card, a Tab's title being typed, the Files tab's; its selection is a listed wash, accent at 0.35, its text asked over it too | `text_input_colors.rs`, `Theme::input_colors_on`, `Wash::Selection` |
| Secondary and placeholder labels | Broadcast availability, command history hints, off import rows and the Snippets shortcut hint use secondary. Empty queries in the Snippets and Theme pickers use placeholder | `shell_broadcast.rs`, `command_history_window.rs`, `import_sheet.rs`, `shell_snippets.rs`, `theme_picker.rs` |
| Status words | Notices, destructive actions and slow or bad latency use the theme’s status text shade. Each shade uses the fewest 5% steps toward main needed for 4.5:1 on all its listed surfaces | `theme_surface.rs`, `statusline.rs` |

## Messages (ADR 0002)

Every message is one of three kinds, and the code shows none without its kind: `Shell::activity`,
`Shell::alert` (an Alert shown as a snackbar; a failure raised in the Activity log, and what an
update check found, show as one too) and a Decision card.

| Feature | Value | Source |
| --- | --- | --- |
| Activity in the status line | the line's own 11 pt, beside the host, for 4 s | zeron `SESSION_FOOTER` text (`statusline.rs`); seed-design's snackbar time |
| Activity by the titlebar (Settings, Files tab, status line off, no tab) | 11 pt muted, at most the sidebar's default width (256), left of the Activity button | the status line's 11 pt; the sidebar's default width |
| Activity button | 24 pt control, 16 pt icon, at the titlebar's right end; held at the hover tint while its list is open | zeron's titlebar control (`chrome.rs`) |
| Activity list | 340 wide, 6 inset, 12 radius, 13 pt rows, 11 pt time; at most 320 high, newest first, 200 kept | tern's port forwards popover; the Files tab's source menu |
| Work in progress (update download, copies) | an Activity replaced in place until the work ends; never added to the list | — |
| Alert | seed-design snackbar: 464 wide (16 less than the window when narrower), at least 44 high, 10 inset, 8 radius, 4 s (paused while held), enter 150 ms / exit 100 ms, at most one action; top right under the titlebar, 8 from the edge | seed-design `snackbar.css` (`shell_toast.rs` header) |
| Decision | a card that stays until answered: 340 wide, 12 radius, 13 pt, inset and gap 8, the connection form's 28 pt buttons; above any snackbar | the Activity list's card; `SPACE_SM` |
| A name already taken by a copy | asked in the copy's row in the Files tab or the Files panel; a sheet over the window only while neither is on screen | issue #23, story 30 |

## Agents (ADR 0003, ADR 0004)

| Feature | Value | Source |
| --- | --- | --- |
| Decision meta row | 11 pt, queue pill 6×2 padding and 4 radius, `Geist Mono` countdown turning `danger` at ≤ 10 s | Activity list header/time (11 pt); connection form `group-chip` vertical inset (2) |
| Decision details | 12 pt, 4 gap between rows, 52 px label column, 6 gap between label and value; optional `PROD` danger badge beside Host uses 11 pt semibold `danger` on `danger` at 0.14, 6×1 padding, 4 radius | Settings row description (12 pt); connection form `row` gap (4); Files panel Size column (52) and row gap (6); Decision meta pill (`6`, `4` radius, 11 pt) and `settings_widgets` 0.14 wash |
| Decision command block | 8×6 padding, 6 radius (`CONTROL_RADIUS`), `row_hover` fill, `hairline` border, `Geist Mono` 11 pt / 16 pt line height | Activity list row inset (8×6); `CONTROL_RADIUS`; status line 11 pt on Settings description 16 pt leading |
| Agent vault unlock card | same 340 px top-right card frame as Decision (12 radius, 8 inset/gap, 11 pt meta + `Geist Mono` countdown), 30 px masked input (`8` radius, `row_hover` fill), 28 px `Unlock` / `Cancel` / optional PIN-passphrase toggle; shown only while an approved Agent request is waiting | Decision card (`shell_messages.rs`); Settings → Vault input (`shell_vault_page.rs`) |
| Settings → Agents snippet box | 16 side margin (`SPACE_LG`), 12 bottom margin, 12×8 padding, 8 radius (`SPACE_SM`), `ink(0.05)` fill, `hairline` border, `Geist Mono` 12 pt / 16 pt line height; 14 px Copy icon | `settings_widgets::row` margin (16), vertical rhythm (12), and description typography (12/16); `w::button` radius (8); Clipboard banner copy icon (14) |

## Keyboard

| Feature | Value | Source |
| --- | --- | --- |
| Toggle sidebar | ⌘B | §1.4 |
| Host picker / palette | ⌘T, fuzzy search over hosts | zeron `pickers.rs`, adapted |
| Customisable | click-to-record combo, conflict detection, per-row Reset, Restore defaults | §1.4 |
| Tip width | a tip wraps at 340 pt at most; a short tip is as wide as its text; it hangs 6 pt below the pointer's control | the Agent Decision card's width (`shell_decision_card.rs`), `TIP_WIDTH` and `Tip` in `hover.rs` |
| Command button tips | Commands table name followed by the current chord, e.g. New tab (pick a host) ⌘T and New connection ⌘N; the sidebar's gear is named Settings, not the table's Open settings: Settings ⌘, | the Commands table's name and the keymap's chord, `button_name`, `command_tip` and `command_button` in `command_button.rs`; the tip's look is `Tip` in `hover.rs` |
| Tab context menu chords | 216 wide, with the host picker's key chip at the trailing edge for a bound command, 10 px after the truncating name; the chip is shown in the Active tab's menu only, the Files tab's included; another Tab's menu has the same rows with no chip | the context menu's 216 width, the host picker's key chip (`kbd` in `picker.rs`), `render_menu` in `shell_menu.rs` |
| Fixed system chords | Quit, hide, minimise shows the three fixed chords from the Commands table | the Commands table's fixed rows, `system_command_chords` in `shell_settings.rs` |

## Later (not in the first version)

- Theme library with VS Code theme import (zeron `crates/theme/src/vscode.rs`).
