//! The keys of an agent file.

use super::*;

#[test]
fn keys_of_an_agent() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: >\n  Two\n  lines\nmode: primary\nmodel: anthropic/sonnet\ntemperature: 0.2\nsteps: 40\ncolor: \"#7aa2f7\"\nprompt: x.txt\ntop_p: 1",
        "\nInstructions\n",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(a.description, "Two lines");
    assert_eq!(a.model.as_ref().unwrap().to_string(), "anthropic/sonnet");
    assert_eq!(a.temperature, Some(0.2));
    assert_eq!(a.steps, Some(40));
    assert_eq!(a.color.as_deref(), Some("#7aa2f7"));
    assert_eq!(a.text, "Instructions");
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
}

#[test]
fn model_references() {
    let p = places();
    let models = models(&p.config);
    let m = |t: &str| parse::model_ref(t, &models).map(|m| m.to_string());
    assert_eq!(m("anthropic/sonnet").as_deref(), Some("anthropic/sonnet"));
    // OpenCode writes the provider and the model id.
    assert_eq!(
        m("anthropic/claude-sonnet-5-5").as_deref(),
        Some("anthropic/sonnet")
    );
    assert_eq!(m("local/qwen3#high").as_deref(), Some("local/qwen"));
    assert_eq!(m("qwen").as_deref(), Some("local/qwen"));
    // Only models of the user file.
    assert_eq!(m("openai/gpt-5"), None);
    assert_eq!(m("anthropic/claude-opus-9"), None);
    assert_eq!(m("local/claude-sonnet-5-5"), None);
}

#[test]
fn bad_keys_are_warnings_and_the_agent_loads() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\nmode: boss\nmodel: openai/gpt-5\ntemperature: 3\nmaxSteps: 0\ncolor: blue\nhidden: maybe",
        "",
    );
    let found = p.find();
    let a = get(&found, "a");
    assert_eq!(a.mode, Mode::Primary);
    assert_eq!(a.model, None);
    assert_eq!(a.temperature, None);
    assert_eq!(a.steps, None);
    assert_eq!(a.color, None);
    assert_eq!(
        a.warnings,
        [
            "~/.config/opencode/agents/a.md:3: mode: use primary, subagent or all; primary is used",
            "~/.config/opencode/agents/a.md:4: model `openai/gpt-5` is not in your config file; the agent runs on the session's model",
            "~/.config/opencode/agents/a.md:5: temperature: use a number from 0 to 2",
            "~/.config/opencode/agents/a.md:6: maxSteps: use a whole number of at least 1",
            "~/.config/opencode/agents/a.md:8: hidden: use true or false",
            "~/.config/opencode/agents/a.md:7: color: use #rrggbb",
        ]
    );
}

#[test]
fn steps_wins_over_max_steps() {
    let p = places();
    agent_file(
        &p.user_dir(),
        "a",
        "description: D\nmaxSteps: 9\nsteps: 3",
        "",
    );
    agent_file(&p.user_dir(), "b", "description: D\nmaxSteps: 9", "");
    let found = p.find();
    assert_eq!(get(&found, "a").steps, Some(3));
    assert_eq!(get(&found, "b").steps, Some(9));
}
