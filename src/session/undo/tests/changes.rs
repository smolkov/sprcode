//! What a command changed, as the conversation shows it (RFC 0065), with
//! real commands and `git`.

use super::commands::{fixture, with};
use super::*;
use crate::config::SecretsSettings;
use crate::secrets::Redactor;
use crate::tools::changes::{ChangeKind, FileChange};

impl Fx {
    /// Runs a command in a turn of its own.
    async fn changed(&mut self, command: &str) -> Vec<FileChange> {
        self.command(command).await;
        self.changes.take().map_or(Vec::new(), |c| c.files)
    }
}

/// `path kind +added -removed note`, one per file.
fn lines(files: &[FileChange]) -> Vec<String> {
    files
        .iter()
        .map(|f| {
            let diff = if f.diff.is_some() { " diff" } else { "" };
            format!("{}{diff}", f.title(" ", false))
        })
        .collect()
}

#[tokio::test]
async fn created_changed_deleted_renamed_and_modes() {
    let mut fx = fixture();
    fx.write("a", "one\ntwo\nthree\n");
    fx.write("gone", "g\n");
    fx.write("old", "moved\n");
    fx.write("run", "x\n");
    fx.write("same", "s\n");
    fx.chmod("run", 0o644);
    let command = "sed -i.bak s/two/2/ a; rm a.bak gone; mkdir d; mv old d/new; chmod 755 run; \
                   touch same; printf n > made; : > empty";
    let files = fx.changed(command).await;
    assert_eq!(
        lines(&files),
        [
            "a +1 -1 diff",
            "old -> d/new",
            "new empty",
            "deleted gone +0 -1 diff",
            "new made +1 -0 diff",
            "run (mode 644 → 755)",
        ]
    );
    let diff = "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n";
    assert_eq!(files[0].diff.as_deref(), Some(diff));
    let made = files[4].diff.as_deref().unwrap();
    assert!(made.contains("+n\n\\ No newline"), "{made}");
    // Nothing changed, so there is nothing to show.
    fx.command("touch same; true").await;
    assert_eq!(fx.changes, None);
}

#[tokio::test]
async fn failed_timed_out_and_cancelled_commands_show_theirs() {
    let mut fx = fixture();
    fx.write("a", "0\n");
    assert_eq!(
        lines(&fx.changed("echo 1 > a; exit 3").await),
        ["a +1 -1 diff"]
    );
    assert_eq!(
        lines(&fx.changed("echo 2 > a; sleep 30").await),
        ["a +1 -1 diff"]
    );
    fx.begin("go");
    let cancel = CancellationToken::new();
    let (stop, seen) = (cancel.clone(), fx.path("b"));
    tokio::spawn(async move {
        while !seen.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        stop.cancel();
    });
    fx.sh_with("echo 3 > a; echo b > b; sleep 30", "c", cancel)
        .await;
    fx.store_end();
    let files = fx.changes.take().unwrap().files;
    assert_eq!(lines(&files), ["a +1 -1 diff", "new b +1 -0 diff"]);
}

#[tokio::test]
async fn files_without_a_diff_say_why() {
    let mut fx = fixture();
    fx.write("bin", "a\0b");
    fx.write("secret.txt", "old\n");
    symlink("bin", fx.path("link")).unwrap();
    let command = "printf 'c\\0d' > bin; echo new > secret.txt; ln -sf secret.txt link; \
                   head -c 600000 /dev/zero | tr '\\0' x > large; \
                   head -c 9000000 /dev/zero > huge; mkfifo pipe";
    let files = fx.changed(command).await;
    assert_eq!(
        lines(&files),
        [
            "bin (binary)",
            "new huge (too large)",
            "new large (too large)",
            "link (link, now secret.txt)",
            "new pipe (not compared)",
            "secret.txt (protected file)",
        ]
    );
}

/// A file that may not be read stays so under another name.
#[tokio::test]
async fn a_protected_file_is_never_shown() {
    let mut fx = fixture();
    fx.write("secret.txt", "hunter2\n");
    fx.write("secret.two", "hunter2\n");
    let files = fx.changed("mv secret.txt open.txt; rm secret.two").await;
    assert!(files.iter().all(|f| f.diff.is_none()), "{files:?}");
    assert_eq!(
        lines(&files),
        [
            "new open.txt (protected file)",
            "deleted secret.two (protected file)",
            "deleted secret.txt (protected file)",
        ]
    );
}

#[tokio::test]
async fn a_changed_ignore_file_is_not_a_change_of_what_it_names() {
    let mut fx = fixture();
    fx.git(&["init", "-q"]);
    fx.write(".gitignore", "hidden\n");
    fx.write("hidden", "h\n");
    fx.write("seen", "s\n");
    let files = fx.changed("echo seen > .gitignore").await;
    assert_eq!(
        lines(&files),
        [
            ".gitignore +1 -1 diff",
            "new hidden (may be older than the command)",
        ]
    );
}

#[tokio::test]
async fn many_files_and_long_diffs_are_cut() {
    let mut fx = fixture();
    fx.write("a", "0");
    let command = "for i in $(seq 1000 1204); do echo $i > f$i; done";
    fx.command(command).await;
    let changes = fx.changes.take().unwrap();
    assert_eq!((changes.files.len(), changes.more), (200, 5));
    let files = fx
        .changed("for i in 1 2 3; do seq 20000 | tr 1 $i > long$i; done")
        .await;
    // 109 kB each: two fit, and the third still counts its lines.
    assert_eq!(
        lines(&files),
        [
            "new long1 +20000 -0 diff",
            "new long2 +20000 -0 diff",
            "new long3 +20000 -0 (diff too large)",
        ]
    );
}

#[tokio::test]
async fn nothing_is_shown_without_git() {
    let mut fx = with(|tree, commands| {
        tree.set_program(Path::new("/nonexistent/git"));
        *commands = crate::session::commands::Commands::new(tree.clone());
    });
    fx.write("a", "0");
    assert!(fx.changed("echo 1 > a").await.is_empty());
}

/// Each line of a key in a diff has a `+` before it, so it is hidden before
/// the comparison; and it is not put back in what the model writes.
#[tokio::test]
async fn secrets_are_hidden_also_over_several_lines() {
    let mut fx = fixture();
    let key = |c: &str| {
        format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{}\n{}\n-----END RSA PRIVATE KEY-----\n",
            c.repeat(64),
            c.repeat(64)
        )
    };
    fx.write("new.pem", &key("B"));
    fx.write("k", &key("A"));
    fx.begin("go");
    let secrets = Arc::new(Redactor::new(&SecretsSettings::default(), Vec::new()));
    let record = fx.env.record.clone();
    let cancel = CancellationToken::new();
    let command = "cp new.pem k; cp new.pem made";
    record.command_starts(&fx.env, "c", command, &cancel).await;
    fx.write("k", &key("B"));
    fx.write("made", &format!("name\n{}", key("B")));
    let changes = record
        .command_ended(&fx.env, Some(secrets.clone()))
        .await
        .unwrap();
    let shown = serde_json::to_string(&changes).unwrap();
    assert!(
        !shown.contains("BBBB") && !shown.contains("AAAA"),
        "{shown}"
    );
    let made = changes.files.iter().find(|f| f.path == "made").unwrap();
    assert_eq!(made.kind, ChangeKind::Created);
    let diff = made.diff.as_deref().unwrap();
    assert!(diff.contains("+name\n+[secret: "), "{diff}");
    let start = diff.find("[secret: ").unwrap();
    let end = start + diff[start..].find(']').unwrap() + 1;
    let placeholder = &diff[start..end];
    assert_eq!(secrets.restore(placeholder).text, placeholder);
}

/// By hand: what the diffs add to a command that changes much.
#[tokio::test]
#[ignore = "measures"]
async fn time_of_many_large_changes() {
    let mut fx = with(|tree, commands| {
        *commands = crate::session::commands::Commands::new(tree.clone());
    });
    let secrets = Arc::new(Redactor::new(&SecretsSettings::default(), Vec::new()));
    let cancel = CancellationToken::new();
    for (files, lines) in [(1, 20), (200, 200), (200, 10_000)] {
        let text = |word: &str| -> String {
            (0..lines)
                .map(|i| format!("let {word}_{} = compute({i});\n", i % 7))
                .collect()
        };
        for i in 0..files {
            fx.write(&format!("f{i}.rs"), &text("before"));
        }
        fx.begin("go");
        let record = fx.env.record.clone();
        // The first state is waited for two seconds only.
        record.command_starts(&fx.env, "c", "x", &cancel).await;
        for i in 0..files {
            fx.write(&format!("f{i}.rs"), &text("after"));
        }
        let start = std::time::Instant::now();
        let changes = record.command_ended(&fx.env, Some(secrets.clone())).await;
        let all = start.elapsed();
        fx.store_end();
        let named = changes.map_or(0, |c| c.files.iter().filter(|f| f.added > 0).count());
        println!("{files} files of {lines} lines: {all:?}, {named} compared");
    }
}

/// The security review of RFC 0065: a protected file moved or linked over
/// one that may be read.
#[tokio::test]
async fn a_protected_file_in_place_of_another_is_not_shown() {
    let mut fx = fixture();
    fx.write("secret.txt", "hunter2\n");
    fx.write("secret.two", "hunter2\n");
    fx.write("a", "open\n");
    fx.write("b", "open\n");
    let files = fx.changed("mv secret.txt a; ln -f secret.two b").await;
    let shown = serde_json::to_string(&files).unwrap();
    assert!(!shown.contains("hunter2"), "{shown}");
    assert_eq!(
        lines(&files),
        [
            "a (protected file)",
            "b (protected file)",
            "deleted secret.txt (protected file)",
        ]
    );
}
