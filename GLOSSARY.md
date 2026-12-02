# tern

An SSH terminal for macOS: the servers a person connects to, the live connections to them, and
how those are laid out on screen.

## Hosts and connections

**Host**:
A server the person can connect to, from a saved connection or a `~/.ssh/config` entry.
_Avoid_: server (in the UI), machine, target

**Saved connection**:
The settings tern keeps for one host in `hosts.json`: address, user, key, group, commands.
_Avoid_: connection (alone), profile, bookmark

**Session**:
One live login to one host, with its terminal.
_Avoid_: connection, shell (for the whole thing)

**Prod**:
A Host whose tag or group is named `prod` or `production`, ignoring case.
_Avoid_: live, critical

**Host description**:
What the window says of one Host wherever it names it: its name, its address, its group and
tags, whether it is prod, and its state.
_Avoid_: host info, host label

**Host live state**:
A Host's state taken from every Pane whose name is its Saved connection's, in any Tab: the most
urgent of their Sessions' states, and the Pane it comes from.
_Avoid_: host status, connection state

## Layout

**Tab**:
A part of the window holding one or more panes; one tab is in front at a time.
_Avoid_: window, workspace

**Active tab**:
The tab in front.
_Avoid_: current tab, focused tab

**Pane**:
The place in a tab where one session's terminal is shown.
_Avoid_: view, split (for the pane itself), frame

**Focused pane**:
The pane in a tab that the keyboard goes to.
_Avoid_: active pane, current pane

**Split**:
Dividing a pane in two, and the divider between the two panes that results.
_Avoid_: splitter, separator

**Main area**:
The region of the window right of the sidebar, showing the active tab or Settings.
_Avoid_: main pane

**Start page**:
What the Main area shows when no Tab is open.
_Avoid_: empty state, home, dashboard

**Status dot**:
The small dot that shows a Session's or a Host's state, drawn alike on a sidebar row, a Tab and
the status line; the Sync pill's marker shows a sync's state the same way.
_Avoid_: indicator, light, badge

**Sync pill**:
The sidebar footer's Sync button, with a Status dot after its word while a sync runs, waits for a
choice or has failed.
_Avoid_: sync button, sync badge

**Side panel**:
A panel beside the main area.
_Avoid_: right pane

**Files tab**:
A tab showing two file panels side by side, each the Mac's own files or one host's, for copying between them.
_Avoid_: SFTP browser, file manager

**Login ladder**:
The one order in which a host's login question is answered, for a Session and a Files tab login alike: the password command, then the vault, then the person.
_Avoid_: login chain, auth flow

**Files panel**:
A side panel showing one host's files: the host of the focused pane, starting at its shell folder.
_Avoid_: drawer, SFTP sidebar

**Shell folder**:
The folder a session's shell says it is in, when the shell says so; the Files panel follows it.
_Avoid_: cwd, working directory (in the UI)

## Messages

**Activity**:
A message that needs nothing from the person ("Copied 3 files"): shown quietly and kept in a list.
_Avoid_: toast, snackbar, notification

**Alert**:
A message the person should see now: a failure, or one with a single action such as Undo.
_Avoid_: toast, snackbar, error popup

**Decision**:
A question tern cannot go on without, such as letting a host set the clipboard or an Agent act on a Host; it stays until answered, cancelled, or expired.
_Avoid_: modal, prompt, confirm dialog

## At the prompt

**Command history**:
The command lines a person ran on a host, kept on this Mac only, with lines that look like secrets left out.
_Avoid_: shell history (that is the server's own `~/.bash_history`), log

**Fill**:
Typing a saved password into the remote's prompt, once, when the person presses the key for it.
_Avoid_: autofill, auto-type

## Vault

**Unlock attempt**:
Opening the locked vault with what the person typed, or with nothing typed yet. It answers with what to do next: the vault is open, ask for the PIN (with the tries left), ask for the passphrase (and why), or the vault cannot be opened. Every place that opens the vault asks it, so the order of questions and the words are the same everywhere.
_Avoid_: unlock flow, vault prompt

## Agents

**Agent**:
A local external caller that asks tern to operate on a Host.
_Avoid_: MCP client, integration, bot

**Grant**:
An in-memory approval letting Agents run commands on a Host without raising a Decision again until the Mac locks, sleeps, or tern quits.
_Avoid_: permission, rule, allowance
