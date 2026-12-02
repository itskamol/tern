# Agents and the vault

When you give an Agent a job and walk away, the vault still follows its own lock rules. This page
explains what happens when an Agent needs a vault secret while you are away, and what choices you
have.

## When the vault locks

While you type or click in a tern window within the idle time, the vault stays open. An Agent's
requests do not count as your input and never open the vault.

Once the idle time passes with no input to a tern window, the vault locks on its own, whether a
tern window is open or closed. In **Settings → Vault**, **Lock vault after idle** defaults to
**15 min** and can be set to **Off**, **5 min**, **15 min**, **30 min**, or **60 min**. After the
idle time has passed, tern also stops reading the login Keychain automatically under **Unlock with
the Keychain**; you have to unlock it yourself.

**Lock the vault when the Mac sleeps or the screen locks** is on by default in **Settings → Vault**
(it also locks when another user takes over the session). Locking the vault never closes open
Sessions.

## What an Agent's command meets when the vault is locked

If the Agent does not already have a Grant for the Host, tern first raises an approval Decision and
waits up to **60 seconds** for your answer, telling the Agent `"Waiting for approval in tern..."`.
The 60 seconds start when that Decision is the one in front: a Decision queued behind others does
not run out before you can see it.

Once the request is approved, what happens next depends on how the Host logs in:

- **Host needs a vault secret (saved password or vault SSH key):** tern raises a vault-unlock
  Decision (`"Unlock vault for <host>"`), bounces the Dock icon and sends a macOS notification if
  tern is not active, and waits up to **60 seconds** once the Decision reaches the front. While
  waiting, the Agent receives `"Waiting for vault unlock in tern..."`. If you unlock the vault in
  time (with your PIN, passphrase, or **Unlock with Keychain**), waiting requests wake up and retry
  once. If nobody answers in 60 seconds, the request fails with
  `"timed out waiting for vault unlock in tern"`; if cancelled, it fails with
  `"vault unlock cancelled in tern"`.
- **Host logs in without the vault:** the command still runs while the vault is locked. That covers
  `ssh-agent`, an unencrypted SSH key on disk, and an already-approved password command or proxy
  command. Anything that needs interactive input (an unapproved command, an unknown host key, a
  password prompt, or two-factor authentication) still fails and asks for user action.

## What ends a Grant

A Grant lives only in memory and ends regardless of whether the vault is open or used:

- the Mac sleeps, the screen locks, or another user switches into the session;
- tern quits;
- you turn on **Pause agents**, turn off **Enable MCP**, or revoke the Grant;
- the Host's saved connection (or a ProxyJump Host it depends on) is edited, renamed, or deleted.

Closing the tern window on macOS while tern is listening for Agents (**Enable MCP** on) leaves
tern running, so active Grants stay.

## Letting an Agent run while you are away

Each way to keep an Agent working unattended trades away a protection:

| Choice | What it does | What it gives up |
| --- | --- | --- |
| Turn on **Bypass approval Decisions** (**Settings → Agents**) | Lets Agents run commands on all Saved connections without approval Decisions, including after sleep or screen lock. Stored locally in `agents.json` (`0o600`, never synced). **Pause agents**, Saved-connections-only scope, host-key checks, and Vault lock rules still apply. | Per-Host click approval and automatic Grant clearing on sleep or screen lock. |
| Raise **Lock vault after idle** (to **30 min**, **60 min**, or **Off**) and/or turn off **Lock the vault when the Mac sleeps or the screen locks** | Keeps the vault open longer (or across sleep/screen lock) without window input. | Vault secrets stay unlocked in memory for that period. |
| Log in to the Host without the vault (`ssh-agent`, unencrypted key, or approved password command) | Lets the Agent connect even after the vault locks. | That Host's credential is no longer gated by tern's vault lock; protection depends on `ssh-agent`, the key file, or the external password manager. |
| Keep the Mac awake and unlocked | Prevents sleep and screen lock from clearing Grants and locking the vault. | Physical and screen-lock protection on the Mac. |
| Leave the defaults on and unlock when notified | Alerts you for 60 seconds when an Agent hits a locked vault. | Unattended runs on vault-backed Hosts stop once the 15-minute idle timer expires. |
