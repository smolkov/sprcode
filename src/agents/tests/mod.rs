use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::config::Pattern;

const CONFIG: &str = r#"
default_model = "anthropic/sonnet"

[providers.anthropic]
api = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.models.sonnet]
id = "claude-sonnet-5-5"
context_window = 200000

[providers.local]
api = "openai-compatible"
base_url = "http://127.0.0.1:1/v1"

[providers.local.models.qwen]
id = "qwen3"
context_window = 32000
"#;

struct Places {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    ws: PathBuf,
    config: Config,
}

impl Places {
    fn user_dir(&self) -> PathBuf {
        self.home.join(".config/opencode/agents")
    }

    fn project_dir(&self) -> PathBuf {
        self.ws.join(".opencode/agents")
    }

    fn sprcode_user_dir(&self) -> PathBuf {
        self.home.join(".config/sprcode/agents")
    }

    fn sprcode_project_dir(&self) -> PathBuf {
        self.ws.join(".sprcode/agents")
    }

    fn find_with(&self, agents: &Agents) -> Found {
        let models = models(&self.config);
        find(&Context {
            config: agents,
            workspace: &self.ws,
            home: Some(&self.home),
            xdg_config_home: None,
            models: &models,
            permissions: &self.config.permissions,
        })
    }

    fn find(&self) -> Found {
        self.find_with(&Agents::default())
    }
}

fn places() -> Places {
    places_with("")
}

fn places_with(extra: &str) -> Places {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&ws).unwrap();
    Places {
        _tmp: tmp,
        home,
        ws,
        config: crate::config::load_for_test(&format!("{CONFIG}{extra}")),
    }
}

/// Writes `<dir>/<name>.md` with that frontmatter (without the `---`
/// lines) and body.
fn agent_file(dir: &Path, name: &str, front: &str, body: &str) -> PathBuf {
    let path = dir.join(format!("{name}.md"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("---\n{front}\n---\n{body}\n")).unwrap();
    path
}

fn simple(dir: &Path, name: &str, description: &str) -> PathBuf {
    agent_file(dir, name, &format!("description: {description}"), "Body")
}

fn get<'a>(found: &'a Found, name: &str) -> &'a Agent {
    found
        .get(name)
        .unwrap_or_else(|| panic!("no agent {name}: {:?}", found.names()))
}

fn rules(agent: &Agent) -> Vec<String> {
    agent.rules.iter().map(|r| r.to_string()).collect()
}

mod chosen;
mod finding;
mod keys;
mod rules;
mod trust;
