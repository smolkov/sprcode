//! The rules in effect for a session, for `/permissions` and the
//! `permissions` request (RFC 0064): in the order they win, with their
//! sources.

use crate::config::{Action, Pattern, Rule, Source, Tool};
use crate::protocol::{PermissionsInfo, RuleInfo, SavedRuleInfo};

use super::Checker;
use super::saved::{SavedState, Scope};

/// The rules `checker` checks with: `deny`, `ask`, `allow`, each in the
/// order of their sources, then the default of each tool.
pub fn in_effect(checker: &Checker<'_>) -> Vec<RuleInfo> {
    let mut out = Vec::new();
    for action in [Action::Deny, Action::Ask, Action::Allow] {
        out.extend(
            checker
                .all_rules()
                .filter(|r| r.action == action)
                .map(rule_info),
        );
    }
    for tool in Tool::ALL {
        out.push(RuleInfo {
            action: checker.permissions.action(tool),
            rule: tool.name().to_owned(),
            source: "default".to_owned(),
            file: None,
            except: Vec::new(),
            saved: None,
        });
    }
    out
}

fn rule_info(rule: &Rule) -> RuleInfo {
    let file = match &rule.source {
        Source::File { path, .. } => Some(path.clone()),
        Source::Agent { file, .. } => file.clone(),
        _ => None,
    };
    let saved = match &rule.source {
        Source::Saved { everywhere, added } => Some(SavedRuleInfo {
            scope: if *everywhere {
                Scope::Everywhere
            } else {
                Scope::Workspace
            },
            added: added.clone(),
        }),
        _ => None,
    };
    RuleInfo {
        action: rule.action,
        rule: rule.notation(),
        source: rule.source.to_string(),
        file,
        except: rule
            .except
            .iter()
            .map(Pattern::text)
            .map(str::to_owned)
            .collect(),
        saved,
    }
}

/// The answer to `permissions` for a session checked with `env`.
pub fn info(env: &crate::tools::Env) -> PermissionsInfo {
    let SavedState {
        rules,
        error,
        left_out,
    } = env.saved.state();
    let checker = Checker {
        permissions: &env.permissions,
        session: &env.session,
        workspace: &env.workspace,
        saved: &rules,
    };
    PermissionsInfo {
        workspace: env.workspace.root().to_path_buf(),
        rules: in_effect(&checker),
        saved_file: env.saved.file().map(std::path::Path::to_path_buf),
        saved_error: error,
        left_out,
    }
}
