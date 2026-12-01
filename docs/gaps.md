# Gaps

What tern lacks against zeron (look and feel), Termius and Tabby (features), and a shipping
macOS app. Found 2026-10-06 by using the app like a customer, comparing screenshots with
zeron, and checking the code. ✓ marks what is done; each open line names how it shows up.

## 1. Look and feel against zeron

| # | Gap | Today in tern | zeron |
| --- | --- | --- | --- |
| ✓ L1 | Icons | Unicode glyphs (◐ ✎ × ⧉ +) | Solar SVG icons everywhere (assets now bundled) |
| ✓ L2 | Sidebar rows | Two lines, ~56 px, address under the name | One line ~32 px: dot, icon, name, faint meta on the right |
| ✓ L3 | Hover actions | Three invisible buttons reserve width, so addresses truncate early | A single "…" on hover; actions in the right-click menu |
| ✓ L4 | Section headers | Plain "Hosts" and "~/.ssh/config" labels | "Sessions" with a collapse chevron |
| ✓ L5 | Sidebar footer | None | Account avatar + settings gear |
| ✓ L6 | Titlebar controls | None next to the traffic lights | Sidebar toggle, back/forward, + |
| ✓ L7 | Menus | Text only | 16 px icon per item, submenu chevrons |
| ✓ L8 | Settings nav | Text only | Icon per section |
| ✓ L9 | Light appearance | Dark only | Light, dark, follow system |
| ✓ L10 | Empty states | Text and shortcuts | Illustration-free but iconised, with primary action buttons — icon, one line and a button on: sidebar and ⌘K picker (no hosts, New connection), snippets page (New snippet) and snippet picker (Add in Settings), file browser empty folder (Upload files). Not connected stays a toast; no-match lines stay plain text |
| ✗ W1 | Wallpaper (asked 2026-10-06) | — | Built, then removed (#13, #19): the window is macOS's own blur |
| ✓ L11 | Status | Dot only | Status line under the panel (zeron: checkout, branch, usage) — tern: host, latency, session time |

## 2. Terminal

| # | Gap | Impact |
| --- | --- | --- |
| ✓ T1 | Find in scrollback (⌘F) | Cannot search output |
| ✓ T2 | Clickable URLs and OSC 8 links | Links must be copied by hand |
| ✓ T3 | Split panes (⌘D, ⌘⇧D) | One session per view |
| ✓ T4 | Font family choice | Geist Mono only |
| ✓ T5 | Cursor style and blink | Fixed block |
| ✓ T6 | Scrollback length setting | Fixed in code |
| ✓ T7 | Copy on select, paste on middle-click (option) | Common Linux habit missing |
| ✓ T8 | Bell: visual flash or Dock bounce | Bell is ignored |
| ✓ T9 | Tab rename and drag to reorder | Tabs fixed by open order |
| ✓ T10 | Broadcast input to several tabs | Cannot run one command on many hosts |
| ✓ T11 | Restore tabs on relaunch | Sessions lost on quit |
| ✓ T12 | Session logging to file | No transcript |
| ~~T13~~ | Local shell tab | Dropped 2026-10-06: tern is for SSH into servers only (owner) |

## 3. SSH

| # | Gap | Impact |
| --- | --- | --- |
| ✓ S1 | ProxyJump / jump host | Only ProxyCommand; bastion setups need ProxyCommand by hand |
| ✓ S2 | Port forwarding (local, remote, dynamic SOCKS) | No tunnels |
| ✓ S3 | Agent forwarding | git on the remote cannot use local keys |
| ✓ S4 | SFTP file browser, drag and drop upload | No file transfer |
| ✓ S5 | Auto-reconnect after network drop or sleep | Manual Enter only |
| ✓ S6 | Keep-alive interval per host | Fixed 30 s |
| ✓ S7 | Host groups / folders and tags | Flat list; poor with many hosts |
| ✓ S8 | Search in the sidebar | Only the ⌘K picker filters |
| ✓ S9 | Recent hosts | No history |
| ✓ S10 | Snippets (saved commands) | Termius core feature |
| S11 | Mosh / serial / telnet | SSH only (out of scope unless asked) |

## 4. Vault and keys

| # | Gap | Impact |
| --- | --- | --- |
| ✓ V1 | Keychain unlock (opt-in) | Passphrase every launch (#15) |
| ✓ V2 | Keys stored in the vault, key generation | Keys must be files on disk (#15) |
| ✓ V3 | List and delete saved secrets | Vault page shows a count only |
| ✓ V4 | Change vault passphrase | Not possible |
| ✓ V5 | Auto-lock after idle | Stays unlocked until quit |
| ✓ V6 | Lock when the Mac sleeps or the screen locks | An open vault stayed open behind a locked screen |

## 5. Sync

| # | Gap | Impact |
| --- | --- | --- |
| ✓ Y1 | Private git repo backend using the user's git (requested) | Gist only |
| ✓ Y2 | Automatic sync (on change, on launch) | Manual Sync now |
| ✓ Y3 | Per-file merge on conflict | Whole-bundle keep-this / use-GitHub |

## 6. Lifecycle states not yet walked

| # | State | Note |
| --- | --- | --- |
| ✓ F1 | Host key changed | Wording tested in tern-ssh; not seen in the app |
| ✓ F2 | Network drop mid-session, Mac sleep and wake | Keep-alive exists; UI not checked |
| ✓ F3 | Keyboard-interactive (2FA) in the app | Tested in tern-ssh only |
| ✓ F4 | Window at its 900×600 minimum, fullscreen | Not checked since tabs and settings |
| ✓ F5 | Many hosts (200+) in sidebar and picker | Scroll and speed not measured |
| ✓ F6 | Crash reported this morning | It was the forced-panic test (same binary UUID d0ce8089); no panic since |
| ✓ F7 | 153 MB start-up memory peak | Explained: it was the wallpaper decode (removed, W1); start-up peak without vault now measures 78–81 MB (docs/perf.md, "2026-10-06 — 0.1.0 release build, wallpaper on" and "2026-11-12 — memory budget check at release") |
| ✓ F8 | macOS Reduce motion | Follows the system setting via objc2-app-kit (safe), re-read on activation |

## 6b. Standard (1×) displays

| # | Gap | Impact |
| --- | --- | --- |
| ✓ D1 | Soft text and icons on 1080p monitors | Whole-pixel sizes, 1 px icon strokes, opaque fill and stronger muted text at 1× (Settings → Appearance → Sharper text) |
| ✓ D2 | Waiting-for-input state | A session at a password prompt shows the connecting dot |

## 7. Shipping

| # | Gap | Impact |
| --- | --- | --- |
| ✓ P1 | Signed, notarised .app with an icon (ad-hoc signed; notarising needs TERN_SIGN_ID + TERN_NOTARY_PROFILE) | Runs from Terminal only; not in Dock or Spotlight |
| ✓ P2 | Auto-update | Manual cargo install |
| ✓ P3 | Homebrew cask | No one-line install |
| ✓ P4 | Accessibility (VoiceOver labels) | Unlabelled controls |

## 8. The chrome

Found 2026-12-01 by an architecture review of the window's chrome and the UI critique it was
scoped by (spec #108).

| # | Gap | Impact |
| --- | --- | --- |
| ✓ C1 | A Host's row shows its own state | In a split Tab the row of the Host the Tab was opened on takes the other Host's dot and fill; the tabs menu, the port forwards popover and the disconnect Alert name that first Host |
| ✓ C2 | A Tab's menu, a Pane's theme, the Files tab and the saved Tab follow the Pane's Host | They follow the Host the Tab was opened on; a click in the host picker opened for a split opens a new Tab |
| ✓ C3 | `PROD` mark | Nothing in the window tells a prod Host from any other |
| ✓ C4 | One description of a Host | The address is written with two rules for the port, a long name is cut at three lengths, and the status dot is drawn by three pieces of code |
| ✓ C5 | Small text at 4.5:1 | Placeholder text, the address on a filled row, LOG and BCAST on an active Tab and small danger text are below it; one derived colour is tested |
| ✓ C6 | The sidebar's list decided once | A grouped row's address budget ignores its indent; folded groups are left out twice, for drawing and for ↑/↓ |
| ✓ C7 | Start page | An empty window says "No session open" and lists three shortcuts |
| ✓ C8 | Commands within reach | Port forwards, Broadcast input, Session logging, Rename tab and Theme have no menu bar item and no row in Settings → Shortcuts; no tip names a chord |
| ✓ C9 | Sync pill state | A sync that runs, waits for a choice or failed shows nothing on the pill |
| C10 | The documents and the chords | The README's screenshots show ⌘K and a wallpaper that was removed. The rest is done: the UI spec, the README's text, the site and the smoke script say ⌘T and ⌘B, and a test reads the keyboard document against the Commands table |
