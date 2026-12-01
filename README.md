# Azure PIM TUI

Activate Azure PIM roles from your terminal. No portal clicking, no context switching.

![Rust](https://img.shields.io/badge/rust-2021-orange) ![License](https://img.shields.io/badge/license-MIT-blue)

## What it does

- Finds all your eligible PIM roles across subscriptions and groups
- Activate or deactivate roles, one at a time or in bulk
- Shows which roles are active and how long they have left
- Displays role permissions in a side-by-side detail panel
- Filter by name or switch between all/eligible/active views
- Reads justification and duration defaults from a config file

## Prerequisites

- A web browser to sign in. The TUI signs in on its own, so it can use a different account (for example your admin account) than the one your `az` CLI is logged in as.
- Optional: [Azure CLI](https://learn.microsoft.com/en-us/cli/azure/install-azure-cli), only if you set `auth_mode = "cli"` to reuse your `az login` session.

## Install

### Homebrew (macOS)

```bash
brew install stan-w-ispnext/tap/azure-pim-tui
```

### cargo install (build from source)

```bash
cargo install azure-pim-tui
```

### Pre-built binaries

Grab a binary for your platform from the [latest release](https://github.com/stan-w-ispnext/azure-pim-tui/releases/latest).

### Build from source

```bash
git clone https://github.com/stan-w-ispnext/azure-pim-tui.git
cd azure-pim-tui
cargo install --path .
```

## Usage

```bash
azure-pim-tui
```

## Keybindings

| Key | Action |
|-----|--------|
| `j` / `k` / arrows | Navigate |
| `g` / `G` | Jump to first / last |
| `a` / `Enter` | Activate role |
| `d` | Deactivate role |
| `Space` | Toggle selection for bulk ops |
| `A` | Bulk activate selected |
| `r` / `F5` | Refresh |
| `/` | Search by name |
| `v` | Cycle view: all / eligible / active |
| `Ctrl+d` / `Ctrl+u` | Scroll detail panel |
| `i` | Show / hide detail panel |
| `S` | Switch between saved accounts, add or remove one |
| `?` | Help |
| `q` / `Ctrl+C` | Quit |

In the activation modal: `Tab` switches fields, `Enter` confirms, `Esc` cancels.

## Configuration

A config file is created on first run at `~/.config/azure-pim-tui/config.toml`:

```toml
auth_mode = "browser"           # "browser": the TUI signs in itself; "cli": reuse your az/azd login
tenant_id = ""                  # tenant ID or domain; empty = your account's home tenant
arm_client_id = "04b07795-8ddb-461a-bbee-02f9e1bf7b46"      # app used for Azure sign-in (Azure CLI)
default_client_id = "14d82eec-204b-4c2f-b7e8-296a70dab67e"  # app used for Graph sign-in
default_justification = "Local development"
default_duration_hours = 8
auto_refresh_secs = 60
ticket_fields_enabled = false   # show ticket number/system in the activation modal
default_ticket_system = ""
jira_url = ""                   # e.g. https://your-org.atlassian.net — prefills ticket number
jira_email = ""
jira_api_token = ""             # or set JIRA_API_TOKEN env var
jira_jql = "assignee = currentUser() AND status = 'In Progress' ORDER BY updated DESC"
```

## How it works

1. Signs you in through your browser (or device code with `PIM_AUTH=device`) and caches the tokens in your config directory. Azure resources and PIM for Groups always use the same account, and both are signed in in a single browser tab. Every account you sign in with is remembered: press `S` to switch between them without signing in again, add another, or remove one with `x`. With `auth_mode = "cli"` it uses your `az login` session instead.
2. Queries eligible roles and active assignments across all your subscriptions
3. Fetches role permissions in the background so you can see what each role allows
4. Activations and deactivations hit the ARM or Graph API depending on the role type

API calls use scoped endpoints with `assignedTo()` filters, so group-based eligibility works correctly.

## License

MIT
