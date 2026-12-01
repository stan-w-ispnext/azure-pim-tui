use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{ActivationForm, ActiveModal, App, ModalField, Pane};
use crate::client::accounts::AccountStore;
use crate::client::jira_cache::JiraCache;
use crate::client::models::{ActivationRequest, PimRole};

pub fn handle_modal_key(app: &mut App, key: KeyEvent) -> Option<ModalAction> {
    match &mut app.modal {
        ActiveModal::Activate { form, .. } | ActiveModal::BulkActivate { form, .. } => {
            match key.code {
                KeyCode::Esc => {
                    app.modal = ActiveModal::None;
                    None
                }
                KeyCode::Tab => {
                    form.cycle_focus(true);
                    None
                }
                KeyCode::BackTab => {
                    form.cycle_focus(false);
                    None
                }
                KeyCode::Down => {
                    form.cycle_focus(true);
                    None
                }
                KeyCode::Up => {
                    form.cycle_focus(false);
                    None
                }
                KeyCode::Left | KeyCode::Right if form.focused == ModalField::TicketNumber => {
                    form.cycle_jira_issue(key.code == KeyCode::Right);
                    None
                }
                KeyCode::Enter => {
                    let request = form.to_request(app.config.default_duration_hours);
                    let keys = match &app.modal {
                        ActiveModal::Activate { role, .. } => vec![role.clone()],
                        ActiveModal::BulkActivate { roles, .. } => roles.clone(),
                        _ => return None,
                    };
                    let pane = app.active_pane;
                    let roles: Vec<PimRole> = keys
                        .iter()
                        .filter_map(|k| app.find_role(pane, k))
                        .filter(|r| r.status.can_activate())
                        .cloned()
                        .collect();
                    app.modal = ActiveModal::None;
                    (!roles.is_empty()).then_some(ModalAction::Activate {
                        pane,
                        roles,
                        request,
                    })
                }
                KeyCode::Char(c) => {
                    if form.focused != ModalField::Duration || c.is_ascii_digit() {
                        form.value_mut(form.focused).push(c);
                        after_edit(form, &app.jira_cache);
                    }
                    None
                }
                KeyCode::Backspace => {
                    form.value_mut(form.focused).pop();
                    after_edit(form, &app.jira_cache);
                    None
                }
                _ => None,
            }
        }
        ActiveModal::DeactivateConfirm { role } => match key.code {
            KeyCode::Enter => {
                let key = role.clone();
                let pane = app.active_pane;
                let role = app.find_role(pane, &key).cloned();
                app.modal = ActiveModal::None;
                role.map(|role| ModalAction::Deactivate { pane, role })
            }
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => {
                app.modal = ActiveModal::None;
                None
            }
            _ => None,
        },
        ActiveModal::Accounts { selected } => {
            // Saved accounts, then "sign in with another account".
            let count = app.accounts.len() + 1;
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    app.modal = ActiveModal::None;
                    None
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    *selected = (*selected + 1) % count;
                    None
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    *selected = (*selected + count - 1) % count;
                    None
                }
                KeyCode::Enter => {
                    let account = app.accounts.get(*selected).map(|a| a.oid.clone());
                    app.modal = ActiveModal::None;
                    let already_using =
                        account.is_some() && account == app.current_account && app.auth.is_some();
                    (!already_using).then_some(ModalAction::UseAccount(account))
                }
                KeyCode::Char('x') | KeyCode::Delete => {
                    let account = app.accounts.get(*selected)?;
                    if Some(&account.oid) == app.current_account.as_ref() {
                        app.status_message =
                            "Switch to another account before removing this one".to_string();
                        app.group_status_message = app.status_message.clone();
                    } else {
                        AccountStore::forget(&account.oid);
                        app.reload_accounts();
                        let count = app.accounts.len() + 1;
                        if let ActiveModal::Accounts { selected } = &mut app.modal {
                            *selected = (*selected).min(count - 1);
                        }
                    }
                    None
                }
                _ => None,
            }
        }
        ActiveModal::Help => {
            app.modal = ActiveModal::None;
            None
        }
        ActiveModal::None => None,
    }
}

fn after_edit(form: &mut ActivationForm, cache: &JiraCache) {
    match form.focused {
        ModalField::TicketNumber => {
            form.on_ticket_number_edited();
            // Answer from the cache immediately; only uncached keys wait for
            // typing to pause before a request is sent.
            if let Some(key) = form.pending_lookup_key() {
                if let Some(issue) = cache.peek_issue(&key) {
                    form.set_looked_up_issue(&key, issue);
                }
            }
        }
        ModalField::Justification => form.justification_edited = true,
        _ => {}
    }
}

pub enum ModalAction {
    Activate {
        pane: Pane,
        roles: Vec<PimRole>,
        request: ActivationRequest,
    },
    Deactivate {
        pane: Pane,
        role: PimRole,
    },
    /// Switch to a saved account (object ID), or sign in a new one (`None`).
    UseAccount(Option<String>),
}
