mod support;

#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::process::Stdio;
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::time::{Duration, Instant};
use std::{fs, process::Command};

#[cfg(unix)]
#[test]
fn inventory_frames_follow_the_canvas_regions_at_wide_and_compact_sizes() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[providers.\"github.com\"]\npreset = \"github\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[[repositories]]\nurl = \"github.com/org/beta\"\n\n[[repositories]]\nurl = \"github.com/team/*\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        false,
    );
    init_repo(
        &root.join("archive/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(
        &root.join("team/dots"),
        "git@github.com:team/dots.git",
        true,
    );
    init_repo_without_origin(&root.join("experiments/scratch"));

    for (rows, cols, no_color) in [
        (32, 132, true),
        (32, 132, false),
        (24, 80, true),
        (24, 80, false),
    ] {
        let mut frames = Vec::new();
        let mut command = support::lager(&home, &config);
        command.arg("tui");
        if no_color {
            command.env("NO_COLOR", "1");
        }
        let transcript = run_inventory_pty_with_exit_observing(
            &mut command,
            &[
                (
                    vec!["absent: Scanning", "NORMAL · 5 rows", "1 modified"],
                    b"/alpha".to_vec(),
                ),
                (vec!["SEARCH · 2 rows", "/ alpha"], b"\r".to_vec()),
                // The filtered rows order by owner, so `alpha` in `org` is the second.
                (vec!["NORMAL · 2 rows"], b"ji".to_vec()),
                (
                    vec![
                        "INSPECT · 2 rows",
                        "Inspect / alpha",
                        "j/k scroll · y yank · Esc close",
                        "absent: q quit",
                    ],
                    b"?".to_vec(),
                ),
                (
                    vec![
                        "HELP · 2 rows",
                        "Keyboard / effective bindings",
                        "j/k scroll · Esc close",
                        "absent: Ctrl+r refresh",
                    ],
                    b"\x1b".to_vec(),
                ),
                (
                    vec!["INSPECT · 2 rows", "absent: Keyboard"],
                    b"\x1b".to_vec(),
                ),
                (vec!["NORMAL · 2 rows", "absent: Inspect / "], b"q".to_vec()),
            ],
            rows,
            cols,
            0,
            |action, _, frame| {
                if matches!(action, 0 | 1 | 3 | 4) {
                    frames.push(frame.to_owned());
                }
            },
        );
        let [main, search, inspect, help] = frames.as_slice() else {
            panic!("expected four frames: {frames:?}");
        };
        let (rows, cols) = (rows as usize, cols as usize);
        let compact = cols < 132;
        // Column starts of the grid at 132 and at 80 columns.
        let headings = [
            "repository",
            "owner",
            "local",
            "branch",
            "status",
            "registration",
        ];
        let narrow_headings = ["repository", "branch", "status"];
        let starts: &[usize] = if compact {
            &[2, 50, 68]
        } else {
            &[2, 24, 42, 88, 106, 118]
        };
        let shown = |wide: [&str; 6], narrow: [&str; 3]| -> Vec<String> {
            // The cases list registration before the observation cells.
            if compact {
                narrow.map(str::to_owned).to_vec()
            } else {
                [0, 1, 2, 4, 5, 3].map(|i| wide[i].to_owned()).to_vec()
            }
        };

        let screen = screen_text(main, rows, cols);
        let lines = screen.lines().collect::<Vec<_>>();
        assert!(
            lines[0].starts_with("  LAGER / inventory") && lines[0].ends_with("NORMAL · 5 rows"),
            "{screen}"
        );
        assert_eq!(lines[1], "  Local + registrations · remote off", "{screen}");
        assert_eq!(
            lines[2], "  / Search repositories, or paths with /…",
            "{screen}"
        );
        assert_eq!(lines[3], "", "{screen}");
        assert_eq!(
            lines[4].split_whitespace().collect::<Vec<_>>(),
            if compact {
                &narrow_headings[..]
            } else {
                &headings[..]
            },
            "{screen}"
        );
        let heading_starts = (if compact {
            &narrow_headings[..]
        } else {
            &headings[..]
        })
        .iter()
        .map(|heading| lines[4].find(heading).unwrap())
        .collect::<Vec<_>>();
        assert_eq!(heading_starts, starts, "{screen}");
        assert!(
            !screen.contains(" | ") && !screen.contains('│') && !screen.contains("generation"),
            "{screen}"
        );
        let (_, table) = inventory_grid(&screen);
        assert_eq!(table.len(), 5, "{table:?}\n{screen}");
        assert!(
            !screen.contains("team/*"),
            "a wildcard pattern is no row:\n{screen}"
        );
        for (wide, narrow) in [
            (
                [
                    "alpha",
                    "org",
                    "~/repos/org/alpha",
                    "explicit",
                    "main",
                    "1 modified",
                ],
                ["alpha", "main", "1 modified"],
            ),
            (
                [
                    "alpha (copy)",
                    "archive",
                    "~/repos/archive/alpha",
                    "explicit",
                    "main",
                    "clean",
                ],
                ["alpha (copy)", "main", "clean"],
            ),
            (
                ["beta", "org", "missing", "explicit", "—", "—"],
                ["beta", "—", "—"],
            ),
            (
                [
                    "dots",
                    "team",
                    "~/repos/team/dots",
                    "wildcard",
                    "main",
                    "clean",
                ],
                ["dots", "main", "clean"],
            ),
            (
                [
                    "scratch",
                    "experiments",
                    "~/repos/experiments/scratch",
                    "unregistered",
                    "main",
                    "clean",
                ],
                ["scratch", "main", "clean"],
            ),
        ] {
            let expected = shown(wide, narrow);
            assert!(
                table.contains(&expected),
                "missing {expected:?} in {table:?}\n{screen}"
            );
        }
        for line in &lines[5..10] {
            let characters = line.chars().collect::<Vec<_>>();
            assert!(
                characters[..3].iter().all(|character| *character == ' ') && characters[3] != ' ',
                "repository text must start after the row padding and mark slot:\n{screen}"
            );
            for start in &starts[1..] {
                assert_eq!(
                    characters[start - 1],
                    ' ',
                    "cell padding before column {start}:\n{screen}"
                );
            }
        }
        // At 80 columns the hint line stays one line and drops its least needed hint.
        let footer: &[&str] = if compact {
            &["  j/k rows  / search  i inspect  y yank  Ctrl+p palette  ? help  q quit"]
        } else {
            &[
                "  j/k rows  / search  Space mark  i inspect  y yank  d delete  Ctrl+p palette  ? help  q quit",
            ]
        };
        let status = rows - 1 - footer.len();
        assert!(
            lines[10..status].iter().all(|line| line.is_empty()),
            "{screen}"
        );
        assert_eq!(
            lines[status],
            if compact {
                "  Path and origin: i inspects, y yanks the full value"
            } else {
                "  No active operation · Ctrl+r refreshes local state, config and providers"
            },
            "{screen}"
        );
        assert_eq!(&lines[status + 1..], footer, "{screen}");
        let styled = styled_screen(main, rows, cols);
        assert_eq!(
            styled[0].iter().all(|(_, reversed)| *reversed),
            !no_color,
            "the header bar is reverse video only with color:\n{screen}"
        );
        assert_eq!(
            styled[rows - 1].iter().all(|(_, reversed)| *reversed),
            !no_color,
            "the hint footer is a bar only with color:\n{screen}"
        );
        // The selection follows the row it started on, which a re-sort may move down.
        assert!(
            table
                .iter()
                .any(|row| highlighted_inventory_row(main, rows, cols, &row[0]).is_some()),
            "{screen}"
        );

        let screen = screen_text(search, rows, cols);
        let lines = screen.lines().collect::<Vec<_>>();
        assert!(lines[0].ends_with("SEARCH · 2 rows"), "{screen}");
        assert_eq!(lines[2], "  / alpha█", "{screen}");
        assert_eq!(inventory_rows(&screen).len(), 2, "{screen}");
        assert_eq!(
            lines[rows - 2],
            "  Enter / Esc retain search · action letters are text",
            "{screen}"
        );
        assert_eq!(
            lines[rows - 1],
            "  Enter accept  Esc cancel  Backspace delete",
            "{screen}"
        );

        let screen = screen_text(inspect, rows, cols);
        let lines = screen.split('\n').collect::<Vec<_>>();
        assert!(lines[0].ends_with("INSPECT · 2 rows"), "{screen}");
        assert_eq!(lines[rows - 2], "  No active operation", "{screen}");
        assert_eq!(lines[rows - 1], "", "{screen}");
        assert_eq!(
            styled_screen(inspect, rows, cols)[rows - 1]
                .iter()
                .all(|(_, reversed)| *reversed),
            !no_color,
            "under a popup the hint bar stays, empty:\n{screen}"
        );
        let title = lines
            .iter()
            .position(|line| line.contains("│  Inspect / alpha  "))
            .unwrap_or_else(|| panic!("{screen}"));
        assert!(lines[title].contains("lager  │"), "{screen}");
        assert!(lines[title - 1].contains('┌'), "{screen}");
        let body = lines[title + 2..]
            .iter()
            .map(|line| {
                let inner = line.split('│').nth(1).unwrap_or_default();
                inner.strip_prefix("  ").unwrap_or(inner).trim_end()
            })
            .collect::<Vec<_>>();
        // A long value wraps at a space inside its value column; rejoin it to compare whole fields.
        let body = body.iter().fold(Vec::<String>::new(), |mut joined, line| {
            match joined.last_mut() {
                Some(previous) if line.starts_with(&" ".repeat(19)) && !line.trim().is_empty() => {
                    previous.push(' ');
                    previous.push_str(line.trim())
                }
                _ => joined.push((*line).to_owned()),
            }
            joined
        });
        let body = body.iter().map(String::as_str).collect::<Vec<_>>();
        let field = |name: &str, value: &str| format!("{name:<19}{value}");
        let expected = [
            field("Repository", "alpha"),
            field("Identity", "github.com/org/alpha"),
            field("Found path", "~/repos/org/alpha"),
            field("Configured path", "~/repos/org/alpha"),
            field("Registration", "explicit · satisfied by ~/repos/org/alpha"),
            field("Checkout", "cloned"),
            field("Origin", "git@github.com:org/alpha.git"),
            field("Branch", "main"),
            field("Changes", "1 modified"),
            "j/k scroll · y yank · Esc close".to_owned(),
        ];
        let visible = expected
            .iter()
            .take_while(|line| body.contains(&line.as_str()))
            .count();
        assert!(
            visible >= 8,
            "Inspect fields missing or out of board order:\n{screen}"
        );
        assert_eq!(
            &body[..visible],
            &expected[..visible]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()[..],
            "{screen}"
        );
        assert!(
            body.contains(&"j/k scroll · y yank · Esc close"),
            "{screen}"
        );

        let screen = screen_text(help, rows, cols);
        let lines = screen.split('\n').collect::<Vec<_>>();
        assert!(lines[0].ends_with("HELP · 2 rows"), "{screen}");
        assert_eq!(lines[rows - 2], "  No active operation", "{screen}");
        assert_eq!(lines[rows - 1], "", "{screen}");
        let title = lines
            .iter()
            .position(|line| line.contains("Keyboard / effective bindings"))
            .unwrap();
        let body = lines[title + 2..]
            .iter()
            .map(|line| {
                let inner = line.split('│').nth(1).unwrap_or_default();
                inner.strip_prefix("  ").unwrap_or(inner).trim_end()
            })
            .collect::<Vec<_>>();
        let descriptions = body
            .iter()
            .skip(1)
            .take_while(|line| !line.is_empty() && !line.starts_with("j/k scroll"))
            .map(|line| {
                line.split("  ")
                    .filter(|part| !part.is_empty())
                    .last()
                    .unwrap()
                    .trim()
            })
            .collect::<Vec<_>>();
        assert_eq!(body[0], "Inspect mode", "{screen}");
        assert_eq!(
            descriptions,
            [
                "scroll",
                "page up / down",
                "yank …",
                "close",
                "close",
                "help / quit"
            ],
            "{screen}"
        );
        assert!(
            screen_has_pair(&screen, "j/k ↑/↓ Tab/Shift+Tab scroll")
                || body[1].starts_with("j/k ↑/↓ Tab/Shift+Tab"),
            "{screen}"
        );
        assert!(body.contains(&"j/k scroll · Esc close"), "{screen}");

        let colored = transcript.contains("\x1b[38;5;2;");
        assert_eq!(colored, !no_color, "explicit registration tint");
        assert!(
            !transcript.contains("38;2;")
                && !transcript.contains("48;2;")
                && !transcript.contains("48;5;"),
            "palette must stay terminal-relative so light and dark themes both read"
        );
    }
}

/// 113 columns is the narrowest terminal that shows the owner beside every other column.
#[cfg(unix)]
#[test]
fn inventory_at_113_columns_shows_every_column_and_cuts_a_long_owner_to_its_head() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("black-atom-industries/lager"),
        "git@github.com:black-atom-industries/lager.git",
        true,
    );

    let transcript = run_inventory_pty_with_size(
        support::lager(&home, &config)
            .arg("tui")
            .env("NO_COLOR", "1"),
        &["NORMAL · 1 row", "absent: Scanning"],
        b"q",
        24,
        113,
    );
    let screen = screen_text(&transcript, 24, 113);
    let (headings, rows) = inventory_grid(&screen);
    assert_eq!(
        headings,
        [
            "repository",
            "owner",
            "local",
            "branch",
            "status",
            "registration"
        ],
        "{screen}"
    );
    assert!(!screen.contains("Path and origin"), "{screen}");
    let owner = &rows[0][1];
    assert!(
        owner.starts_with("black-atom-") && owner.ends_with('…') && owner.chars().count() <= 16,
        "an owner keeps its head: {owner:?}\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_and_status_order_rows_by_owner_then_name_while_json_keeps_key_order() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    // Owners and identities disagree on purpose: `Beta` sorts before `alpha` byte-wise.
    for (path, origin) in [
        ("gamma/kiwi", "git@github.com:aaa/kiwi.git"),
        ("Beta/pear", "git@github.com:x/pear.git"),
        ("alpha/mango", "git@github.com:zzz/mango.git"),
        ("Beta/apple", "git@github.com:x/apple.git"),
    ] {
        init_repo(&root.join(path), origin, true);
    }
    init_repo_without_origin(&root.join("scratch"));
    let expected = ["mango", "apple", "pear", "kiwi", "scratch"];

    let transcript = run_inventory_pty_with_size(
        support::lager(&home, &config)
            .arg("tui")
            .env("NO_COLOR", "1"),
        &["NORMAL · 5 rows", "absent: Scanning"],
        b"q",
        24,
        132,
    );
    let screen = screen_text(&transcript, 24, 132);
    let (_, rows) = inventory_grid(&screen);
    let names = rows.iter().map(|row| row[0].as_str()).collect::<Vec<_>>();
    assert_eq!(names, expected, "{screen}");
    let owners = rows.iter().map(|row| row[1].as_str()).collect::<Vec<_>>();
    assert_eq!(owners, ["alpha", "Beta", "Beta", "gamma", "—"], "{screen}");

    let status = output(support::lager(&home, &config).arg("status"));
    assert!(status.status.success(), "{status:?}");
    let printed = status_rows(&String::from_utf8(status.stdout).unwrap());
    let names = printed
        .iter()
        .map(|row| row[0].as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, expected, "{printed:?}");

    let json = output(support::lager(&home, &config).args(["status", "--json"]));
    assert!(json.status.success(), "{json:?}");
    let document: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let identities = document["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["identity"].as_str().unwrap_or("-").to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        identities,
        [
            "github.com/aaa/kiwi",
            "github.com/x/apple",
            "github.com/x/pear",
            "github.com/zzz/mango",
            "-"
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_keeps_long_named_copies_and_cross_host_rows_distinct_in_the_narrow_grid() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/a-long-repository-name\"\n",
    )
    .unwrap();
    for path in [
        "org/a-long-repository-name",
        "archive/a-long-repository-name",
        "backup/a-long-repository-name",
    ] {
        init_repo(
            &root.join(path),
            "git@github.com:org/a-long-repository-name.git",
            true,
        );
    }
    init_repo(
        &root.join("hub/shared-tooling"),
        "git@github.com:org/shared-tooling.git",
        true,
    );
    init_repo(
        &root.join("lab/shared-tooling"),
        "git@gitlab.com:org/shared-tooling.git",
        true,
    );

    let mut command = support::lager(&home, &config);
    command.arg("tui").env("NO_COLOR", "1");
    // 63 columns leave the repository column 28 cells of text in the narrow grid.
    let transcript = run_inventory_pty_with_size(
        &mut command,
        &["NORMAL · 5 rows", "(copy 2)", "absent: Scanning"],
        b"q",
        24,
        63,
    );
    let screen = screen_text(&transcript, 24, 63);
    let rows = inventory_rows(&screen);
    assert_eq!(rows.len(), 5, "{screen}");
    for (index, row) in rows.iter().enumerate() {
        assert!(
            !rows[..index].contains(row),
            "two rows render identically:\n{screen}"
        );
    }
    let names = rows.iter().map(|row| row[0].as_str()).collect::<Vec<_>>();
    let copies = |suffix: &str| {
        names
            .iter()
            .filter(|name| name.starts_with("a-lo") && name.ends_with(suffix))
            .count()
    };
    assert_eq!(
        (copies("name"), copies(" (copy)"), copies(" (copy 2)")),
        (1, 1, 1),
        "{screen}"
    );
    assert!(names.contains(&"github.com/org…hared-tooling"), "{screen}");
    assert!(names.contains(&"gitlab.com/org…hared-tooling"), "{screen}");
}

#[cfg(unix)]
#[test]
fn inventory_palette_uses_effective_hints_and_preserves_search_and_selection() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[[repositories]]\nurl = \"github.com/org/beta\"\n\n[inventory.keys.normal]\npalette = [\"Ctrl+k\"]\nsearch = [\"s\"]\ninspect = [\"I\"]\nsession_menu = [\"Ctrl+o\"]\n",
    )
    .unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["Path and origin:", "selected: alpha"],
                b"jsbeta\r\x0b".to_vec(),
            ),
            (
                vec![
                    "Actions · beta",
                    "pair: repository I",
                    "pair: keybindings ?",
                    "PALETTE ·",
                ],
                b"insp\r".to_vec(),
            ),
            (vec!["Inspect / beta"], b"\x1b".to_vec()),
            (
                vec!["NORMAL ·", "/ beta", "selected: beta"],
                b"\x0b".to_vec(),
            ),
            (vec!["Actions · beta"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "/ beta", "selected: beta"], b"q".to_vec()),
        ],
        26,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_lists_the_row_actions_with_their_keys_and_runs_the_chosen_one() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"\x10".to_vec(),
            ),
            (
                vec![
                    "PALETTE ·",
                    "Actions · alpha",
                    "> █",
                    "pair: lazygit g",
                    "Worktrees & branches …",
                    "pair: … w",
                    "pair: Local b",
                    "absent: Cancel active batch",
                    "↑/↓ select · Enter run · Esc close",
                ],
                b"\x1bOP".to_vec(),
            ),
            (
                vec!["Palette mode", "pair: ↑/↓ Ctrl+n/Ctrl+p"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Actions · alpha", "absent: Palette mode"],
                b"insp".to_vec(),
            ),
            (
                vec![
                    "Actions · alpha",
                    "> insp█",
                    "1 of",
                    "pair: repository i",
                    "absent: Open lazygit",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Inspect / alpha", "absent: Actions ·"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"\x10".to_vec()),
            (vec!["Actions · alpha", "> █"], b"\x0e".to_vec()),
            (vec!["Actions · alpha", "▸ Yank …"], b"\r".to_vec()),
            (vec!["YANK ·", "absent: Actions ·"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "absent: YANK"], b"\x10".to_vec()),
            (vec!["Actions · alpha"], b"\x1b".to_vec()),
            (
                vec!["NORMAL ·", "absent: Actions ·", "selected: alpha"],
                b"\x10".to_vec(),
            ),
            // A normal action without a row entry is a palette line with its key.
            (vec!["Actions · alpha", "> █"], b"dirty".to_vec()),
            (vec!["> dirty█", "pair: rows Ctrl+d"], b"\r".to_vec()),
            (
                vec!["NORMAL · 0 of 1 rows", "filter: dirty", "absent: Actions ·"],
                b"\x04".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: filter:", "selected: alpha"],
                b"q".to_vec(),
            ),
        ],
        40,
        100,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_answers_a_disabled_action_with_its_reason_and_stays_open() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"\x10".to_vec(),
            ),
            (vec!["Actions · alpha"], b"problems".to_vec()),
            (vec!["> problems█", "pair: Problems… none"], b"\r".to_vec()),
            (
                vec![
                    "Problems unavailable: none",
                    "Actions · alpha",
                    "> problems█",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Actions ·"], b"q".to_vec()),
        ],
        40,
        100,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_shows_the_remapped_keys_and_opens_on_its_own_key() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[inventory.keys.normal]\nlazygit = [\"G\"]\nclone = [\"x\"]\npalette = [\"Ctrl+k\"]\n\n[inventory.keys.palette]\ndown = [\"Ctrl+j\"]\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"\x0b".to_vec(),
            ),
            (
                vec![
                    "Actions · alpha",
                    "pair: lazygit G",
                    "pair: only x",
                    "absent: lazygit g",
                    "Ctrl+j/Up select · Enter run · Esc close",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Actions ·"], b"q".to_vec()),
        ],
        40,
        100,
    );
}

#[cfg(unix)]
#[test]
fn inventory_search_with_a_slash_matches_local_paths_and_keeps_text_and_filters_safe() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[providers.\"github.com\"]\npreset = \"github\"\n\n[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"alpha\"]\n",
    )
    .unwrap();
    init_repo(
        &root.join("hidden/zephyr-target"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(&root.join("other"), "git@github.com:org/beta.git", true);
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["alpha", "beta"], b"/hdn/".to_vec()),
            (
                vec!["SEARCH · 1 row", "/ hdn/", "alpha", "excluded"],
                b"raRq".to_vec(),
            ),
            (
                vec!["SEARCH ·", "/ hdn/raRq", "No matching repositories"],
                b"\x7f\x7f\x7f\x7f".to_vec(),
            ),
            (
                vec!["SEARCH ·", "/ hdn/", "selected: alpha"],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL ·", "/ hdn/", "selected: alpha"], b"/".to_vec()),
            (
                vec!["SEARCH ·", "/ hdn/", "selected: alpha"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "/ hdn/"], b"\x7f".to_vec()),
            (
                vec!["NORMAL · 2 rows", "/ Search repositories", "beta"],
                b"q".to_vec(),
            ),
        ],
        24,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_search_ranks_name_matches_first_and_ignores_status() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/aid/.github\"\n\n[[repositories]]\nurl = \"github.com/aid/node-tests\"\n\n[[repositories]]\nurl = \"github.com/aid/notes\"\n",
    )
    .unwrap();

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["No active operation"], b"/missing\r".to_vec()),
            (
                vec!["NORMAL · 0 rows", "/ missing", "No matching repositories"],
                b"\x7f/notes\r".to_vec(),
            ),
            (
                vec!["NORMAL · 2 rows", "/ notes", "selected: notes"],
                b"q".to_vec(),
            ),
        ],
        24,
        220,
    );
    let screen = screen_text(&transcript, 24, 220);
    let rows = inventory_rows(&screen);
    let names = rows.iter().map(|row| row[0].as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["notes", "node-tests"], "{screen}");
}

#[cfg(unix)]
#[test]
fn inventory_filter_pulls_the_scrolled_table_back_to_the_first_match() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let mut text = String::from("root = \"repos\"\n");
    for name in (1..=30)
        .map(|index| format!("r{index:02}"))
        .chain(["zphqxjvk1".to_owned(), "zphqxjvk2".to_owned()])
    {
        text.push_str(&format!(
            "\n[[repositories]]\nurl = \"github.com/aid/{name}\"\n"
        ));
    }
    fs::write(&config, text).unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL ·", "r01"], "j".repeat(60).into_bytes()),
            (vec!["zphqxjvk2"], b"/zphqxjvk\r".to_vec()),
            (
                vec!["NORMAL · 2 rows", "zphqxjvk1", "zphqxjvk2"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
}

#[test]
fn tui_is_the_only_command_that_opens_the_inventory() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();

    let help = output(support::lager(&home, &config).args(["tui", "--help"]));
    assert!(help.status.success(), "{help:?}");
    let text = String::from_utf8_lossy(&help.stdout);
    for line in [
        "Usage: lager tui",
        "Start with remote discovery on and fetch the configured providers",
        "Include archived repositories; requires --remote",
    ] {
        assert!(text.contains(line), "{text}");
    }

    for removed in ["inventory", "inv"] {
        let rejected = output(support::lager(&home, &config).arg(removed));
        let stderr = String::from_utf8_lossy(&rejected.stderr);
        assert_eq!(rejected.status.code(), Some(2), "{removed}: {rejected:?}");
        assert!(
            stderr.contains("unrecognized subcommand"),
            "{removed}: {stderr}"
        );
        assert!(!stderr.contains("requires a TTY"), "{removed}: {stderr}");
        assert!(rejected.stdout.is_empty());
    }
}

#[test]
fn inventory_aliases_reject_invalid_non_tty_entry_without_provider_requests() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();

    {
        let command_name = "tui";
        support::clear_outbound_requests();
        let archived =
            output(support::lager(&home, &config).args([command_name, "--include-archived"]));
        assert_eq!(
            archived.status.code(),
            Some(2),
            "{command_name}: {archived:?}"
        );
        assert!(String::from_utf8_lossy(&archived.stderr).contains("--remote"));
        assert!(archived.stdout.is_empty());
        assert!(
            support::outbound_requests().is_empty(),
            "{command_name} made provider requests"
        );

        support::clear_outbound_requests();
        let non_tty = output(support::lager(&home, &config).arg(command_name));
        assert_eq!(
            non_tty.status.code(),
            Some(2),
            "{command_name}: {non_tty:?}"
        );
        assert!(String::from_utf8_lossy(&non_tty.stderr).contains("requires a TTY"));
        assert!(non_tty.stdout.is_empty());
        assert!(
            support::outbound_requests().is_empty(),
            "{command_name} made provider requests"
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_keeps_an_origin_query_failure_when_a_later_probe_is_cancelled() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("later-probe-pids");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("checkout"),
        "git@github.com:org/checkout.git",
        true,
    );
    let tools = temp.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    fs::write(tools.join("git"), format!(
        "#!/bin/sh\nif [ \"$4\" = get-url ]; then echo 'origin query failed' >&2; exit 128; fi\n/bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait\n",
        shell_word(&marker),
    )).unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    let processes = FixtureProcesses(marker);
    let mut cancelled_at = None;
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(vec!["checkout", "pending"], b"q".to_vec())],
        24,
        200,
        1,
        |_| {
            processes.assert_running();
            cancelled_at = Some(Instant::now());
        },
    );
    processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn inventory_keeps_real_failures_when_cancelling_a_changed_target_or_config() {
    for change_config in [false, true] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let root = home.join("repos");
        let config = temp.path().join("config.toml");
        let checkout = root.join("checkout");
        let marker = temp.path().join("status-pids");
        fs::create_dir_all(&root).unwrap();
        fs::write(&config, "root = \"repos\"\n").unwrap();
        init_repo(&checkout, "git@github.com:org/checkout.git", true);
        let tools = temp.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        fs::write(tools.join("git"), format!(
            "#!/bin/sh\nif [ \"$3\" = symbolic-ref ]; then echo cancelled >&2; exit 1; fi\nif [ \"$3\" = status ]; then /bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait; fi\nexec {} \"$@\"\n",
            shell_word(&marker), shell_word(&support::real_tool("git")),
        )).unwrap();
        support::make_stub(&tools.join("git")).unwrap();
        let processes = FixtureProcesses(marker);
        let mut cancelled_at = None;
        run_inventory_pty_with_exit(
            support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
            &[(vec!["checkout", "pending"], b"q".to_vec())],
            24,
            200,
            1,
            |_| {
                processes.assert_running();
                if change_config {
                    fs::write(&config, "root = \"repos\"\n# edited\n").unwrap();
                } else {
                    run_git(
                        &checkout,
                        &[
                            "remote",
                            "set-url",
                            "origin",
                            "git@github.com:org/changed.git",
                        ],
                    );
                }
                cancelled_at = Some(Instant::now());
            },
        );
        processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
    }
}

#[cfg(unix)]
#[test]
fn inventory_refresh_reconciles_deleted_checkouts_without_turning_incomplete_into_missing() {
    for incomplete in [false, true] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let root = home.join("repos");
        let config = temp.path().join("config.toml");
        let checkout = root.join("org/checkout");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &config,
            "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/checkout\"\n",
        )
        .unwrap();
        init_repo(&checkout, "git@github.com:org/checkout.git", true);
        let transcript = run_inventory_pty_with_exit(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec!["main", "clean", "No active operation"], vec![0x12]),
                (
                    vec![
                        if incomplete { "unreadable" } else { "missing" },
                        if incomplete {
                            "Scan incomplete:"
                        } else {
                            "No active operation"
                        },
                    ],
                    b"q".to_vec(),
                ),
            ],
            24,
            300,
            i32::from(incomplete),
            |action| {
                if action == 0 {
                    if incomplete {
                        fs::set_permissions(&root, fs::Permissions::from_mode(0o000)).unwrap();
                    } else {
                        fs::remove_dir_all(&checkout).unwrap();
                    }
                }
            },
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        let rows = inventory_rows(&screen_text(&transcript, 24, 300));
        let row = rows.iter().find(|row| row[0] == "checkout").unwrap();
        if incomplete {
            assert!(row[1].ends_with(" · unreadable"), "{rows:?}");
        } else {
            assert_eq!(row[1], "missing", "{rows:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_bare_probe_failure_is_partial_even_when_stderr_says_cancelled() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    run_git(
        temp.path(),
        &["init", "--bare", root.join("bare.git").to_str().unwrap()],
    );
    let tools = temp.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    fs::write(tools.join("git"), "#!/bin/sh\necho cancelled >&2\nexit 1\n").unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(
            vec![
                "NORMAL · 0 rows · 1 problem",
                "! Scan incomplete: ~/repos/bare.git cancelled",
            ],
            b"q".to_vec(),
        )],
        24,
        300,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_detached_head_is_a_successful_observation() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let checkout = root.join("detached");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(&checkout, "git@github.com:org/detached.git", true);
    run_git(&checkout, &["checkout", "--detach", "-q"]);
    run_inventory_pty_with_size(
        support::lager(&home, &config).arg("tui"),
        &["detached HEAD", "clean", "No active operation"],
        b"q",
        24,
        220,
    );
}

#[cfg(unix)]
#[test]
fn inventory_cancels_an_active_originless_fallback_without_failure() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("fallback-pids");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo_without_origin(&root.join("originless"));
    let tools = temp.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    fs::write(&wrapper, format!(
        "#!/bin/sh\nif [ \"$3\" = remote ] && [ $# = 3 ]; then /bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait; fi\nexec {} \"$@\"\n",
        shell_word(&marker), shell_word(&support::real_tool("git")),
    )).unwrap();
    support::make_stub(&wrapper).unwrap();
    let processes = FixtureProcesses(marker);
    let mut cancelled_at = None;
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(vec!["originless", "pending"], b"q".to_vec())],
        24,
        180,
        |_| {
            processes.assert_running();
            cancelled_at = Some(Instant::now());
        },
    );
    processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn inventory_validates_both_terminal_streams_and_startup_before_raw_mode() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&home).unwrap();
    fs::write(&config, "invalid = [").unwrap();
    {
        let name = "tui";
        for tty_stdin in [false, true] {
            let pty = rustix_openpty::openpty(None, None).unwrap();
            let before = rustix_openpty::rustix::termios::tcgetattr(&pty.user).unwrap();
            let mut command = support::lager(&home, &config);
            command
                .arg(name)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            if tty_stdin {
                command.stdin(Stdio::from(pty.user.try_clone().unwrap()));
            } else {
                command.stdout(Stdio::from(pty.user.try_clone().unwrap()));
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert!(String::from_utf8_lossy(&output.stderr).contains("requires a TTY"));
            let after = rustix_openpty::rustix::termios::tcgetattr(&pty.user).unwrap();
            assert_eq!(termios_fingerprint(&before), termios_fingerprint(&after));
        }
        for flags in [vec!["--include-archived"], vec!["--invalid"]] {
            let archived = flags[0] == "--include-archived";
            let transcript = run_inventory_pty_with_exit(
                support::lager(&home, &config).arg(name).args(flags),
                &[],
                24,
                132,
                2,
                |_| {},
            );
            assert!(!transcript.contains("\u{1b}[?1049h"));
            if archived {
                assert!(
                    transcript.contains("--include-archived requires --remote"),
                    "{transcript}"
                );
            }
        }
        let transcript = run_inventory_pty_with_exit(
            support::lager(&home, &config).arg(name),
            &[],
            24,
            132,
            1,
            |_| {},
        );
        assert!(!transcript.contains("\u{1b}[?1049h"));
        assert!(transcript.contains("lager:"));
    }
}

#[cfg(unix)]
#[test]
fn inventory_observation_failures_set_exit_status_even_after_successful_refresh() {
    for operation in ["remote", "symbolic-ref", "status"] {
        for refresh in [false, true] {
            let temp = temp_dir();
            let home = temp.path().join("home");
            let root = home.join("repos");
            let config = temp.path().join("config.toml");
            fs::create_dir_all(&root).unwrap();
            fs::write(&config, "root = \"repos\"\n").unwrap();
            init_repo(
                &root.join("checkout"),
                "git@github.com:org/checkout.git",
                true,
            );
            let tools = temp.path().join("tools");
            fs::create_dir_all(&tools).unwrap();
            let failing = temp.path().join("fail");
            fs::write(&failing, "fail").unwrap();
            let wrapper = tools.join("git");
            fs::write(&wrapper, format!(
                "#!/bin/sh\nif [ \"$3\" = '{operation}' ] && [ -e {} ]; then echo 'injected probe failure' >&2; exit 1; fi\nexec {} \"$@\"\n",
                shell_word(&failing), shell_word(&support::real_tool("git")),
            )).unwrap();
            support::make_stub(&wrapper).unwrap();
            // A failed origin probe shows only in the inspect panel; the other failures
            // show in the grid.
            let in_grid = operation != "remote";
            let mut actions = if in_grid {
                vec![(vec!["injected probe failure"], vec![0x12])]
            } else {
                vec![
                    (vec!["checkout", "1 problem"], b"i".to_vec()),
                    (
                        vec!["Inspect / checkout", "injected probe failure"],
                        b"\x1b".to_vec(),
                    ),
                    (vec!["NORMAL ·", "absent: Inspect /"], vec![0x12]),
                ]
            };
            let refreshing = actions.len() - 1;
            if refresh {
                actions.push((
                    vec![
                        "absent: injected probe failure",
                        "No active operation",
                        "clean",
                        "main",
                    ],
                    b"q".to_vec(),
                ));
            } else {
                actions[refreshing].1 = b"q".to_vec();
            }
            let transcript = run_inventory_pty_with_exit(
                support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
                &actions,
                24,
                300,
                1,
                |action| {
                    if refresh && action == refreshing {
                        fs::remove_file(&failing).unwrap();
                    }
                },
            );
            if refresh {
                assert!(!screen_text(&transcript, 24, 300).contains("injected probe failure"));
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_discovery_failure_sets_exit_status_even_after_successful_refresh() {
    for refresh in [false, true] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let config = temp.path().join("config.toml");
        let root = home.join("repos");
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o000)).unwrap();
        let _restore = RestoreMode(root.clone());
        fs::write(&config, "root = \"repos\"\n").unwrap();
        let actions = if refresh {
            vec![
                (vec!["Scan incomplete:", "scan is incomplete"], vec![0x12]),
                (
                    vec!["absent: Scan incomplete:", "Scan complete · 0 repositories"],
                    b"q".to_vec(),
                ),
            ]
        } else {
            vec![(
                vec!["Scan incomplete:", "scan is incomplete"],
                b"q".to_vec(),
            )]
        };
        let transcript = run_inventory_pty_with_exit(
            support::lager(&home, &config).arg("tui"),
            &actions,
            24,
            180,
            1,
            |action| {
                if refresh && action == 0 {
                    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
                }
            },
        );
        if refresh {
            assert!(!screen_text(&transcript, 24, 180).contains("Scan incomplete:"));
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_missing_root_is_empty_with_a_note_until_it_exists_and_exits_zero() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&home).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 0 rows",
                    "~/repos does not exist yet",
                    "absent: problem",
                    "absent: Scan incomplete",
                ],
                vec![0x12],
            ),
            (
                vec!["NORMAL · 0 rows", "absent: does not exist yet"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        0,
        |action| {
            if action == 0 {
                fs::create_dir_all(home.join("repos")).unwrap();
            }
        },
    );
    assert!(!screen_text(&transcript, 24, 80).contains("does not exist yet"));

    fs::remove_dir(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[(
            vec![
                "NORMAL · 1 row",
                "  ~/repos does not exist yet",
                "missing",
                "absent: problem",
            ],
            b"q".to_vec(),
        )],
        24,
        100,
        0,
        |_| {},
    );
}

/// The Empty and Partial boards: an inventory with nothing in it, and one whose scan is still
/// running behind an unreadable directory while Git status is pending.
#[cfg(unix)]
#[test]
fn inventory_empty_and_partial_states_follow_the_canvas_at_both_sizes() {
    for (rows, cols) in [(32u16, 132u16), (24, 80)] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let config = temp.path().join("config.toml");
        fs::create_dir_all(home.join("repos")).unwrap();
        fs::write(&config, "root = \"repos\"\n").unwrap();
        let mut frame = String::new();
        support::clear_outbound_requests();
        run_inventory_pty_with_exit_observing(
            support::lager(&home, &config).arg("tui"),
            &[(vec!["NORMAL · 0 rows", "Scan complete"], b"q".to_vec())],
            rows,
            cols,
            0,
            |_, _, screen| frame = screen.to_owned(),
        );
        assert!(support::outbound_requests().is_empty());
        let screen = screen_text(&frame, rows.into(), cols.into());
        for unavailable in ["all actions", "Add to", "Navigation is ready"] {
            assert!(!screen.contains(unavailable), "{screen}");
        }
        let lines = screen.lines().collect::<Vec<_>>();
        let (rows, cols) = (usize::from(rows), usize::from(cols));
        assert!(
            lines[0].starts_with("  LAGER / inventory") && lines[0].ends_with("NORMAL · 0 rows"),
            "{screen}"
        );
        assert_eq!(lines[1], "  Local + registrations · remote off", "{screen}");
        assert_eq!(
            lines[2], "  / Search repositories, or paths with /…",
            "{screen}"
        );
        assert!(lines[4].trim_start().starts_with("repository"), "{screen}");
        assert_eq!(lines[6], "  No repositories yet.", "{screen}");
        assert_eq!(
            lines[8], "  ~/repos holds no Git repositories and nothing is registered.",
            "{screen}"
        );
        assert_eq!(
            lines[9..]
                .iter()
                .take_while(|line| !line.is_empty())
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join(" "),
            "a adds one by reference. t r lists your providers' repositories. \
             Nothing has been contacted.",
            "{screen}"
        );
        assert_eq!(
            lines[rows - 2],
            "  Scan complete · 0 repositories · 0 registrations",
            "{screen}"
        );
        assert_eq!(
            lines[rows - 1],
            "  c create  a add  Ctrl+r refresh  Ctrl+p palette  ? help  q quit",
            "{screen}"
        );

        let root = home.join("repos");
        init_repo(
            &root.join("org/alpha"),
            "git@github.com:org/alpha.git",
            true,
        );
        run_git(
            temp.path(),
            &[
                "init",
                "-q",
                "--bare",
                root.join("mirror.git").to_str().unwrap(),
            ],
        );
        let private = root.join("private");
        fs::create_dir(&private).unwrap();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o000)).unwrap();
        let _restore = RestoreMode(private);
        fs::write(
            &config,
            "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
        )
        .unwrap();
        let tools = temp.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        fs::write(
            tools.join("git"),
            format!(
                "#!/bin/sh\n/bin/sleep 1\nexec {} \"$@\"\n",
                shell_word(support::real_tool("git").as_path())
            ),
        )
        .unwrap();
        support::make_stub(&tools.join("git")).unwrap();
        let mut frames = Vec::new();
        run_inventory_pty_with_exit_observing(
            support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
            &[
                (
                    // Directory order decides whether `mirror.git` or `private` is listed first,
                    // and at 80 columns the second one is cut. Only `private` is a problem.
                    [
                        "· 1 problem",
                        "Local: incomplete, still scanning · status: ",
                        "! Scan incomplete: ",
                    ]
                    .into_iter()
                    .chain((cols >= 132).then_some("~/repos/private permission denied"))
                    .collect(),
                    Vec::new(),
                ),
                (
                    // At 80 columns the status line is cut; Problems lists the failure.
                    if cols < 132 {
                        vec!["Local: incomplete · remote off"]
                    } else {
                        vec![
                            "Local: incomplete · remote off",
                            "~/repos/mirror.git ignored: bare repository",
                        ]
                    },
                    b"q".to_vec(),
                ),
            ],
            rows as u16,
            cols as u16,
            1,
            |_, _, screen| frames.push(screen.to_owned()),
        );
        for (frame, source) in frames.iter().zip([
            "  Local: incomplete, still scanning · status: ",
            "  Local: incomplete · remote off",
        ]) {
            let screen = screen_text(frame, rows, cols);
            let lines = screen.lines().collect::<Vec<_>>();
            assert!(lines[0].ends_with("· 1 problem"), "{screen}");
            assert!(lines[1].starts_with(source), "{screen}");
            assert!(lines[2].starts_with("  / Search"), "{screen}");
            assert!(lines[4].trim_start().starts_with("repository"), "{screen}");
            assert!(
                lines[rows - 3].starts_with("  ! Scan incomplete: "),
                "{screen}"
            );
            assert!(lines[rows - 1].contains("q quit"), "{screen}");
        }
        let pending = screen_text(&frames[0], rows, cols);
        assert!(
            pending
                .lines()
                .nth(1)
                .unwrap()
                .ends_with("pending · remote off"),
            "{pending}"
        );
        assert!(pending.contains("pending"), "{pending}");
    }
}

#[cfg(unix)]
#[test]
fn inventory_root_that_is_a_file_is_a_session_problem() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("repos"), "not a directory\n").unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[(
            vec!["NORMAL · 0 rows · 1 problem", "root is not a directory"],
            b"q".to_vec(),
        )],
        24,
        80,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_refresh_cancels_delayed_probes_and_quit_remains_responsive() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/delayed\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/delayed"),
        "git@github.com:org/delayed.git",
        true,
    );

    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let real_git = support::real_tool("git");
    let wrapper = tools.join("git");
    let marker = temp.path().join("refresh-pids");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ ! -e {} ]; then /bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait; fi\nexec {} \"$@\"\n",
            shell_word(&marker), shell_word(&marker), shell_word(&real_git)
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    let processes = FixtureProcesses(marker);
    let mut cancelled_at = None;
    let transcript = run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["pending"], vec![0x12]),
            (vec!["fresh", "missing"], b"q".to_vec()),
        ],
        32,
        132,
        |action_index| {
            if action_index == 0 {
                processes.assert_running();
                fs::create_dir_all(home.join("fresh-repos")).unwrap();
                fs::write(
                    &config,
                    "root = \"fresh-repos\"\n\n[[repositories]]\nurl = \"github.com/org/fresh\"\n",
                )
                .unwrap();
                cancelled_at = Some(Instant::now());
            } else {
                processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
            }
        },
    );
    let plain = screen_text(&transcript, 32, 132);
    let rows = inventory_rows(&plain);
    assert!(
        rows.iter().any(|row| row[0] == "fresh"),
        "refresh did not install the new config:\n{plain}"
    );
    assert!(
        rows.iter().all(|row| row[0] == "fresh") && !plain.contains("delayed"),
        "stale result from the prior config generation was accepted:\n{plain}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_refresh_keeps_completed_observations_stale_until_reprobed() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let slow_marker = temp.path().join("slow-refresh");
    let target = root.join("org/stale");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/stale\"\n",
    )
    .unwrap();
    init_repo(&target, "git@github.com:org/stale.git", true);
    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    let real_git = support::real_tool("git");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ -e {} ]; then /bin/sleep 2; fi\nexec {} \"$@\"\n",
            shell_word(&slow_marker),
            shell_word(&real_git)
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    let transcript = run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["~/repos/org/stale", "main", "clean"], vec![0x12]),
            (vec!["stale: main", "stale: known clean"], b"q".to_vec()),
        ],
        24,
        160,
        |action| {
            if action == 0 {
                fs::write(&slow_marker, "slow").unwrap();
            }
        },
    );
    let plain = screen_text(&transcript, 24, 160);
    assert!(plain.contains("stale: main") && plain.contains("stale: known clean"));
}

#[cfg(unix)]
#[test]
fn inventory_quit_reaps_a_probe_descendant_that_is_actually_running() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("probe-started");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("active-probe"),
        "git@github.com:org/active-probe.git",
        true,
    );
    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n/bin/sleep 30 &\nprintf '%s %s' \"$$\" \"$!\" > {}\nwait\n",
            shell_word(&marker)
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    let processes = FixtureProcesses(marker);
    let mut cancelled_at = None;
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(vec!["active-probe", "pending"], b"q".to_vec())],
        24,
        132,
        |_| {
            processes.assert_running();
            cancelled_at = Some(Instant::now());
        },
    );
    processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn inventory_quit_reaps_a_traversal_child_while_traversal_is_active() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("traversal-started");
    fs::create_dir_all(root.join("slow-bare/objects")).unwrap();
    fs::create_dir_all(root.join("slow-bare/refs")).unwrap();
    fs::write(root.join("slow-bare/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    let real_git = support::real_tool("git");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--git-dir\" ]; then /bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait; fi\nexec {} \"$@\"\n",
            shell_word(&marker),
            shell_word(&real_git)
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    let processes = FixtureProcesses(marker);
    let mut cancelled_at = None;
    let transcript = run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(vec!["Scanning local repositories"], b"q".to_vec())],
        24,
        132,
        |_| {
            processes.assert_running();
            cancelled_at = Some(Instant::now());
        },
    );
    processes.assert_reaped_by(cancelled_at.unwrap() + Duration::from_secs(2));
    let first_draw = transcript.split("\u{1b}[?25l").next().unwrap();
    assert!(screen_text(first_draw, 24, 132).contains("Scanning repository roots"));
}

#[cfg(unix)]
#[test]
fn inventory_rejects_a_probe_result_after_same_path_checkout_replacement() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("probe-started");
    let target = root.join("changed-target");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(&target, "git@github.com:org/old-origin.git", true);
    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    let real_git = support::real_tool("git");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprintf started > {}\n/bin/sleep 1\nexec {} \"$@\"\n",
            shell_word(&marker),
            shell_word(&real_git)
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    let mut inspected = Vec::new();
    let transcript = run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["changed-target", "pending"], b" ".to_vec()),
            (
                vec!["changed-target", "· unknown", "stale: target"],
                b"i".to_vec(),
            ),
            (
                vec!["Inspect /", "stale: target changed during observation"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"q".to_vec()),
        ],
        24,
        132,
        0,
        |action, _, frame| {
            if action == 2 {
                inspected.push(frame.to_owned());
            }
            if action == 0 {
                wait_for_file(&marker);
                let old = temp.path().join("old-checkout");
                fs::rename(&target, &old).unwrap();
                init_repo(&target, "git@github.com:org/new-origin.git", true);
            }
        },
    );
    let inspect = screen_text(&inspected[0], 24, 132);
    assert!(
        inspect.contains("stale: target changed during observation")
            && !inspect.contains("old-origin"),
        "changed target remained forever pending instead of becoming stale:\n{inspect}"
    );
    let plain = screen_text(&transcript, 24, 132);
    assert!(
        !plain.contains("old-origin"),
        "stale probe result was accepted after target replacement:\n{plain}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_declared_rows_keep_wrong_corrupt_and_unreadable_facts_distinct() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/wrong\"\n\n[[repositories]]\nurl = \"github.com/org/corrupt\"\n\n[[repositories]]\nurl = \"github.com/org/unreadable\"\n",
    )
    .unwrap();
    let wrong = root.join("org/wrong");
    init_repo(&wrong, "git@github.com:other/wrong.git", true);
    let corrupt = root.join("org/corrupt");
    init_repo(&corrupt, "git@github.com:org/corrupt.git", true);
    fs::write(corrupt.join(".git/config"), "[remote \"origin\"\n").unwrap();
    let destination = root.join("org/unreadable");
    fs::create_dir_all(&destination).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o000)).unwrap();

    let mut frames = Vec::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["other/wrong", "org/corrupt", "unreadable", "error: git"],
                b"/corrupt\rji".to_vec(),
            ),
            (
                vec!["Inspect / org/corrupt", "origin error:"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"\x7f".to_vec()),
            (vec!["NORMAL · 5 rows"], b"/other\ri".to_vec()),
            (
                vec![
                    "Inspect / other/wrong",
                    "pair: Identity github.com/other/wrong",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"q".to_vec()),
        ],
        24,
        500,
        1,
        |action, _, frame| {
            if action == 0 {
                frames.push(frame.to_owned());
            }
        },
    );
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o755)).unwrap();
    let rows = inventory_rows(&screen_text(&frames[0], 24, 500));
    let wrong_row = rows
        .iter()
        .find(|row| row[0] == "other/wrong")
        .unwrap_or_else(|| panic!("wrong-origin checkout row; parsed rows: {rows:?}"));
    assert_eq!(wrong_row[1], "~/repos/org/wrong");
    assert_eq!(wrong_row[4], "unregistered");
    let declared_wrong = rows
        .iter()
        .find(|row| row[0] == "org/wrong")
        .unwrap_or_else(|| panic!("declared wrong-origin row; parsed rows: {rows:?}"));
    assert!(declared_wrong[1].ends_with(" · conflict"), "{rows:?}");
    let unreadable_row = rows
        .iter()
        .find(|row| row[0].ends_with("unreadable"))
        .unwrap_or_else(|| panic!("declared unreadable row; parsed rows: {rows:?}"));
    assert!(unreadable_row[1].ends_with(" · unreadable"), "{rows:?}");
    let corrupt_row = rows
        .iter()
        .find(|row| row[0] == "org/corrupt" && row[2].starts_with("error:"))
        .unwrap_or_else(|| panic!("corrupt-origin checkout row; parsed rows: {rows:?}"));
    assert_eq!(corrupt_row[1], "~/repos/org/corrupt");
}

#[cfg(unix)]
#[test]
fn inventory_keeps_partial_summary_visible_when_rows_overflow_the_viewport() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    for index in 0..30 {
        init_repo(
            &root.join(format!("overflow-{index:02}")),
            &format!("git@github.com:org/overflow-{index:02}.git"),
            true,
        );
    }
    let unreadable = root.join("definitely-unreadable");
    fs::create_dir_all(&unreadable).unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[(vec!["· 30 rows", "Scan incomplete:"], b"q".to_vec())],
        12,
        220,
        1,
        |_| {},
    );
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).unwrap();
    let plain = screen_text(&transcript, 12, 220);
    assert!(
        plain.contains("Scan incomplete:"),
        "summary was clipped:\n{plain}"
    );
    assert!(
        !plain.contains("overflow-29"),
        "viewport did not overflow:\n{plain}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_informational_git_file_exclusions_do_not_make_scan_partial() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let primary = root.join("primary");
    init_repo(&primary, "git@github.com:org/primary.git", true);
    run_git(
        &primary,
        &[
            "worktree",
            "add",
            "-q",
            root.join("linked").to_str().unwrap(),
        ],
    );
    run_git(
        temp.path(),
        &["init", "--bare", root.join("bare.git").to_str().unwrap()],
    );
    let transcript = run_inventory_pty_with_size(
        support::lager(&home, &config).arg("tui"),
        &[
            "ignored repositories:",
            "bare repository ignored",
            "linked worktree or submodule ignored",
        ],
        b"q",
        24,
        132,
    );
    let plain = screen_text(&transcript, 24, 132);
    assert!(plain.contains("ignored repositories:"));
    assert!(
        !plain.contains("Scan incomplete:"),
        "exclusions became partial:\n{plain}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_excludes_git_file_entries_reports_unreadable_paths_escapes_controls_and_restores_terminal()
 {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();

    let primary = root.join("primary");
    init_repo(&primary, "git@github.com:org/primary.git", true);
    let linked = root.join("linked-worktree");
    run_git(
        &primary,
        &["worktree", "add", "-q", linked.to_str().unwrap()],
    );
    let submodule_source = temp.path().join("submodule-source");
    init_repo(
        &submodule_source,
        "git@github.com:org/submodule-source.git",
        true,
    );
    // The superproject deliberately lives outside the scan root: the reachable submodule below
    // must be excluded for its own .git-file marker, not because parent-root pruning hid it.
    let submodule_parent = temp.path().join("submodule-parent");
    init_repo(
        &submodule_parent,
        "git@github.com:org/submodule-parent.git",
        true,
    );
    run_git(
        &submodule_parent,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            submodule_source.to_str().unwrap(),
            "nested-unique",
        ],
    );
    let original_git_dir =
        fs::canonicalize(submodule_parent.join(".git/modules/nested-unique")).unwrap();
    let reachable_submodule = root.join("reachable-submodule");
    fs::rename(submodule_parent.join("nested-unique"), &reachable_submodule).unwrap();
    fs::write(
        reachable_submodule.join(".git"),
        format!("gitdir: {}\n", original_git_dir.display()),
    )
    .unwrap();
    run_git(
        temp.path(),
        &[
            "--git-dir",
            original_git_dir.to_str().unwrap(),
            "--work-tree",
            reachable_submodule.to_str().unwrap(),
            "config",
            "core.worktree",
            reachable_submodule.to_str().unwrap(),
        ],
    );
    let inside = Command::new("git")
        .args([
            "-C",
            reachable_submodule.to_str().unwrap(),
            "rev-parse",
            "--is-inside-work-tree",
        ])
        .env_remove("GIT_DIR")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&inside.stdout).trim(), "true");
    let git_dir = Command::new("git")
        .args([
            "-C",
            reachable_submodule.to_str().unwrap(),
            "rev-parse",
            "--git-dir",
        ])
        .env_remove("GIT_DIR")
        .output()
        .unwrap();
    assert!(git_dir.status.success());
    assert_eq!(
        fs::canonicalize(String::from_utf8_lossy(&git_dir.stdout).trim()).unwrap(),
        original_git_dir
    );
    init_repo(
        &root.join("control\n\t\u{1b}[31mred"),
        "git@github.com:org/control.git",
        true,
    );
    let unreadable = root.join("unreadable");
    fs::create_dir_all(&unreadable).unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[(
            vec![
                "ignored: linked worktree or submodule",
                "reachable-submodule",
                "linked-worktree",
                "Scan incomplete:",
                "\\n",
                "\\t",
                "\\x1b",
            ],
            b"q".to_vec(),
        )],
        80,
        220,
        1,
        |_| {},
    );
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).unwrap();

    let plain = screen_text(&transcript, 80, 220);
    assert!(
        plain.contains("ignored: linked worktree or submodule")
            && plain.contains("reachable-submodule"),
        "reachable submodule was not independently excluded:\n{plain}"
    );
    assert!(
        plain.contains("linked-worktree"),
        "linked worktree was not independently excluded:\n{plain}"
    );
    assert!(
        plain.contains("Scan incomplete:"),
        "unreadable scan diagnostic was not counted in the persistent summary:\n{plain}"
    );
    assert!(
        plain.contains("\\n") && plain.contains("\\t") && plain.contains("\\x1b"),
        "control path injected terminal text:\n{plain}"
    );
    assert!(
        !plain.contains("nested-unique"),
        "scanner descended into the real submodule:\n{plain}"
    );
    assert!(
        transcript.contains("\u{1b}[?1049h"),
        "alternate screen was not entered"
    );
    assert!(
        transcript.contains("\u{1b}[?1049l"),
        "alternate screen was not restored"
    );
    assert!(
        transcript.contains("\u{1b}[?25h"),
        "cursor was not restored"
    );
}

#[cfg(unix)]
#[test]
fn status_prints_the_rows_the_inventory_screen_shows() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    fs::create_dir_all(&root).unwrap();
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        r#"root = "repos"

[providers."github.com"]
preset = "github"

[[repositories]]
url = "github.com/org/managed"

[[repositories]]
url = "github.com/org/missing"

[[repositories]]
url = "github.com/org/*"
exclude = ["skip"]
"#,
    )
    .unwrap();
    init_repo(
        &root.join("org/managed"),
        "git@github.com:org/managed.git",
        true,
    );
    init_repo(
        &root.join("elsewhere/managed"),
        "git@github.com:org/managed.git",
        true,
    );
    init_repo(
        &root.join("org/extra"),
        "git@github.com:org/extra.git",
        false,
    );
    init_repo(&root.join("org/skip"), "git@github.com:org/skip.git", true);
    init_repo(
        &root.join("other/stray"),
        "git@github.com:other/stray.git",
        true,
    );
    init_repo_without_origin(&root.join("local/no-origin"));

    let transcript = run_inventory_pty_with_size(
        support::lager(&home, &config).arg("tui"),
        &["7 rows", "No active operation"],
        b"q",
        40,
        220,
    );
    let (_, screen) = inventory_grid(&screen_text(&transcript, 40, 220));
    let status = output(support::lager(&home, &config).arg("status"));
    assert!(status.status.success(), "{status:?}");
    let printed = status_rows(&String::from_utf8(status.stdout).unwrap());
    assert_eq!(printed.len(), 7, "{printed:?}");
    assert_eq!(printed, screen);
    assert!(printed.iter().all(|row| row[0] != "org/*"), "{printed:?}");
}

/// Splits `lager status` table lines at the header's column starts.
fn status_rows(table: &str) -> Vec<Vec<String>> {
    let mut lines = table.lines();
    let header = lines.next().unwrap();
    let mut offsets = Vec::new();
    let mut from = 0;
    for heading in header.split_whitespace() {
        let start = header[from..].find(heading).unwrap() + from;
        offsets.push(start);
        from = start + heading.len();
    }
    lines
        .map(|line| {
            let characters = line.chars().collect::<Vec<_>>();
            (0..offsets.len())
                .map(|column| {
                    let end = offsets.get(column + 1).copied().unwrap_or(characters.len());
                    characters[offsets[column].min(characters.len())..end.min(characters.len())]
                        .iter()
                        .collect::<String>()
                        .trim()
                        .to_owned()
                })
                .collect()
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn offline_inventory_renders_discovery_identity_and_status_rows_in_a_pty() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    fs::create_dir_all(&root).unwrap();
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        r#"root = "repos"

[providers."github.com"]
preset = "github"

[[repositories]]
url = "github.com/org/managed"

[[repositories]]
url = "github.com/org/missing"

[[repositories]]
url = "github.com/org/*"
exclude = ["skip"]
"#,
    )
    .unwrap();

    init_repo(
        &root.join("org/managed"),
        "git@github.com:org/managed.git",
        true,
    );
    init_repo(
        &root.join("elsewhere/managed"),
        "git@github.com:org/managed.git",
        true,
    );
    init_repo(
        &root.join("org/extra"),
        "git@github.com:org/extra.git",
        false,
    );
    init_repo(&root.join("org/skip"), "git@github.com:org/skip.git", true);
    init_repo_without_origin(&root.join("local/no-origin"));
    init_repo(
        &root.join("deep/outer"),
        "git@github.com:org/outer.git",
        true,
    );
    init_repo(
        &root.join("deep/outer/ignored-nested"),
        "git@github.com:org/ignored.git",
        true,
    );
    run_git(
        temp.path(),
        &["init", "--bare", root.join("bare.git").to_str().unwrap()],
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("org"), root.join("linked-org")).unwrap();

    support::clear_outbound_requests();
    let mut frames = Vec::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "7 rows",
                    "ignored repositories: bare.git: bare repository ignored",
                    "No active operation",
                ],
                b"/no-origin\ri".to_vec(),
            ),
            (vec!["Inspect / no-origin", "No origin"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "absent: Inspect /"], b"\x7f".to_vec()),
            (vec!["NORMAL · 7 rows"], b"/extra\ri".to_vec()),
            (
                vec![
                    "Inspect / extra",
                    "pair: Identity github.com/org/extra",
                    "pair: Origin git@github.com:org/extra.git",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"q".to_vec()),
        ],
        80,
        220,
        0,
        |action, _, frame| {
            if action == 0 {
                frames.push(frame.to_owned());
            }
        },
    );
    let plain = screen_text(&frames[0], 80, 220);

    for header in [
        "repository",
        "owner",
        "local",
        "branch",
        "status",
        "registration",
    ] {
        assert!(plain.contains(header), "missing header {header}:\n{plain}");
    }
    let expected = "ignored repositories: bare.git: bare repository ignored";
    assert!(plain.contains(expected), "missing {expected}:\n{plain}");
    let rows = inventory_rows(&plain);
    let assert_row = |label: &str, expected: [&str; 5]| {
        assert!(
            rows.iter()
                .any(|row| { [0, 1, 4, 2, 3].map(|i| row[i].as_str()) == expected }),
            "missing exact {label} row {expected:?}; parsed rows: {rows:?}"
        );
    };
    assert!(rows.iter().all(|row| row[0] != "org/*"), "{rows:?}");
    assert_row(
        "missing declaration",
        ["missing", "missing", "explicit", "—", "—"],
    );
    assert_row(
        "exact managed checkout",
        [
            "managed",
            "~/repos/org/managed",
            "explicit",
            "main",
            "clean",
        ],
    );
    assert_row(
        "misplaced duplicate managed checkout",
        [
            "managed (copy)",
            "~/repos/elsewhere/managed",
            "explicit",
            "main",
            "clean",
        ],
    );
    assert_row(
        "wildcard checkout",
        [
            "extra",
            "~/repos/org/extra",
            "wildcard",
            "main",
            "1 modified",
        ],
    );
    assert_row(
        "excluded checkout",
        ["skip", "~/repos/org/skip", "excluded", "main", "clean"],
    );
    assert_row(
        "originless checkout",
        [
            "no-origin",
            "~/repos/local/no-origin",
            "unregistered",
            "main",
            "clean",
        ],
    );
    assert!(
        !plain.contains("ignored-nested"),
        "descended into a discovered Git root:\n{plain}"
    );
    assert!(
        !plain.contains("linked-org"),
        "followed a directory symlink:\n{plain}"
    );
    assert!(
        support::outbound_requests().is_empty(),
        "offline inventory made provider requests"
    );
}

#[cfg(unix)]
#[test]
fn inventory_navigates_every_row_without_shifting_columns() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let mut content = String::from("root = \"repos\"\n");
    for index in 0..30 {
        content.push_str(&format!(
            "\n[[repositories]]\nurl = \"github.com/org/repo-{index:02}\"\n"
        ));
    }
    fs::write(&config, content).unwrap();
    {
        let alias = "tui";
        let transcript = run_inventory_pty_actions(
            support::lager(&home, &config)
                .arg(alias)
                .env("NO_COLOR", "1"),
            &[
                (
                    vec!["selected: repo-00", "Path and origin:"],
                    vec![b'j'; 29],
                ),
                (vec!["selected: repo-29"], b"\x1b[A".to_vec()),
                (vec!["selected: repo-28"], b"k".to_vec()),
                (vec!["selected: repo-27"], b"\x1b[B".to_vec()),
                (vec!["selected: repo-28"], b"q".to_vec()),
            ],
            24,
            80,
        );
        let screen = screen_text(&transcript, 24, 80);
        for text in ["branch", "status", "—"] {
            assert!(screen.contains(text), "missing {text}:\n{screen}");
        }
        assert!(
            !screen.contains("repo-00"),
            "viewport failed to scroll:\n{screen}"
        );
        let selected = highlighted_inventory_row(&transcript, 24, 80, "repo-28").unwrap();
        let adjacent = screen
            .lines()
            .find(|line| line.contains("repo-27"))
            .unwrap();
        assert_eq!(selected.find("—"), adjacent.find("—"));
        assert!(transcript.contains("\x1b[?1049l"));
        assert!(transcript.contains("\x1b[?25h"));
    }
}

#[cfg(unix)]
#[test]
fn inventory_resizes_from_wide_to_compact_without_losing_whole_row_selection() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[[repositories]]\nurl = \"github.com/org/beta\"\n",
    )
    .unwrap();

    let mut frames = Vec::new();
    let transcript = run_inventory_pty_with_exit_observing(
        support::lager(&home, &config)
            .arg("tui")
            .env("NO_COLOR", "1"),
        &[
            (
                vec![
                    "repository",
                    "local",
                    "branch",
                    "registration",
                    "status",
                    "selected: alpha",
                    "No active operation",
                ],
                b"j".to_vec(),
            ),
            (vec!["selected: beta", "branch", "status"], b"q".to_vec()),
        ],
        24,
        132,
        0,
        |action, writer, frame| {
            if action == 0 {
                frames.push(frame.to_owned());
                resize_pty(writer, 24, 80);
            } else {
                frames.push(frame.to_owned());
            }
        },
    );

    let [wide_frame, compact_frame] = frames.as_slice() else {
        panic!("expected a wide and compact frame: {frames:?}");
    };
    let wide = screen_text(wide_frame, 24, 132);
    let compact = screen_text(compact_frame, 24, 80);
    let wide_header = wide
        .lines()
        .find(|line| line.trim_start().starts_with("repository"))
        .unwrap();
    assert_eq!(
        wide_header.split_whitespace().collect::<Vec<_>>(),
        [
            "repository",
            "owner",
            "local",
            "branch",
            "status",
            "registration"
        ],
        "{wide}"
    );
    assert!(
        highlighted_inventory_row(wide_frame, 24, 132, "alpha").is_some(),
        "{wide}"
    );
    assert!(
        highlighted_inventory_row(compact_frame, 24, 80, "beta").is_some(),
        "{compact}"
    );
    let compact_header = compact
        .lines()
        .find(|line| line.trim_start().starts_with("repository"))
        .unwrap();
    assert_eq!(
        compact_header.split_whitespace().collect::<Vec<_>>(),
        ["repository", "branch", "status"],
        "{compact}"
    );
    let selected = highlighted_inventory_row(compact_frame, 24, 80, "beta").unwrap();
    let adjacent = compact.lines().find(|line| line.contains("alpha")).unwrap();
    assert_eq!(
        selected.find("—"),
        adjacent.find("—"),
        "selection shifted a compact table column:\n{compact}"
    );
    assert!(transcript.contains("\x1b[?1049l") && transcript.contains("\x1b[?25h"));
}

#[cfg(unix)]
#[test]
fn inventory_navigation_remains_responsive_while_status_is_pending() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let marker = temp.path().join("status-pending");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[[repositories]]\nurl = \"github.com/org/beta\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    let tools = temp.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nif [ \"$3\" = status ]; then printf started > {}; while :; do /bin/sleep 30; done; fi\nexec {} \"$@\"\n",
            shell_word(&marker),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            // Rows run org/alpha twice, then org/beta twice: the top, then two down.
            (vec!["alpha", "beta", "pending"], b"kkjj".to_vec()),
            (vec!["selected: org/beta", "pending"], b"q".to_vec()),
        ],
        24,
        132,
        |action| {
            if action == 0 {
                wait_for_file(&marker);
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_shows_unknown_config_warnings_without_corrupting_the_terminal() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\nfuture_key = \"keep\"\n").unwrap();
    let transcript = run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "warning: unknown config key `future_key`",
                    "Scan complete · 0 repositories",
                ],
                vec![0x12],
            ),
            (
                vec!["warning: unknown config key `other_key`"],
                b"q".to_vec(),
            ),
        ],
        24,
        120,
        |index| {
            if index == 0 {
                fs::write(&config, "root = \"repos\"\nother_key = \"changed\"\n").unwrap();
            }
        },
    );
    assert!(!transcript.contains("lager: warning:"));
}

#[cfg(unix)]
#[test]
fn inventory_bindings_refresh_atomically_and_keep_failures_sticky() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let base = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[[repositories]]\nurl = \"github.com/org/beta\"\n";
    fs::write(
        &config,
        format!("{base}\n[inventory.keys.normal]\ndown = [\"n\"]\nrefresh = [\"x\"]\n"),
    )
    .unwrap();
    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["selected: alpha", "pair: n/k rows", "pair: x refreshes"],
                b"j?".to_vec(),
            ),
            (
                vec!["HELP", "n ↓ · k/Up ↑", "pair: x refresh"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "selected: alpha"], b"n".to_vec()),
            (vec!["selected: beta"], b"\x12x".to_vec()),
            (vec!["pair: o refreshes", "selected: beta"], b"o".to_vec()),
            (
                vec![
                    "! Config refresh failed: [inventory.keys.normal] binds j to down and to refresh",
                ],
                b"?".to_vec(),
            ),
            (vec!["HELP", "pair: o refresh"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: HELP"], b"o".to_vec()),
            (vec!["pair: z refreshes", "selected: beta"], b"q".to_vec()),
        ],
        24,
        100,
        1,
        |index| {
            let keys = match index {
                3 => "down = [\"n\"]\nrefresh = [\"o\"]",
                4 => "refresh = [\"j\"]",
                7 => "down = [\"n\"]\nrefresh = [\"z\"]",
                _ => return,
            };
            fs::write(
                &config,
                format!("{base}\n[inventory.keys.normal]\n{keys}\n"),
            )
            .unwrap();
        },
    );
    assert!(screen_has_pair(
        &screen_text(&transcript, 24, 100),
        "z refreshes"
    ));
}

#[cfg(unix)]
#[test]
fn inventory_search_bindings_override_accept_and_retain_the_previous_map_on_refresh_error() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let base = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(
        &config,
        format!(
            "{base}\n[inventory.keys.normal]\nrefresh = [\"x\"]\n\
             [inventory.keys.search]\naccept = [\"Ctrl+a\"]\ncancel = [\"Ctrl+e\"]\n"
        ),
    )
    .unwrap();

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL", "pair: x refreshes", "alpha"],
                b"/alpha".to_vec(),
            ),
            (
                vec![
                    "SEARCH ·",
                    "/ alpha",
                    "pair: Ctrl+a accept",
                    "pair: Ctrl+e cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["SEARCH ·", "/ alpha", "selected: alpha"],
                b"\x01".to_vec(),
            ),
            (
                vec!["NORMAL ·", "/ alpha", "pair: x refreshes"],
                b"x".to_vec(),
            ),
            (
                vec![
                    "refresh failed:",
                    "preserve ordinary input",
                    "NORMAL ·",
                    "/ alpha",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        100,
        1,
        |index| {
            if index == 3 {
                fs::write(
                    &config,
                    format!(
                        "{base}\n[inventory.keys.normal]\nrefresh = [\"x\"]\n\
                         [inventory.keys.search]\naccept = [\"a\"]\n"
                    ),
                )
                .unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_help_paging_overrides_scroll_and_resize_clamps_the_offset() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[inventory.keys.inspection]\npage_up = [\"z\"]\npage_down = [\"x\"]\n",
    )
    .unwrap();

    let mut frames = Vec::new();
    let transcript = run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["Scan complete · 0 repositories", "pair: ? help"],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inventory",
                    "absent: palette",
                ],
                b"x".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "pair: Ctrl+p palette",
                    "absent: Inventory",
                ],
                b"z".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inventory",
                    "absent: palette",
                ],
                b"x".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "pair: Ctrl+p palette",
                    "absent: Inventory",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inventory",
                    "pair: Ctrl+p palette",
                ],
                vec![17],
            ),
        ],
        13,
        100,
        0,
        |action, writer, frame| match action {
            4 => {
                frames.push(frame.to_owned());
                resize_pty(writer, 60, 100);
            }
            5 => frames.push(frame.to_owned()),
            _ => {}
        },
    );

    let [scrolled_frame, resized_frame] = frames.as_slice() else {
        panic!("expected a scrolled and resized help frame: {frames:?}");
    };
    let scrolled = screen_text(scrolled_frame, 13, 100);
    assert!(screen_has_pair(&scrolled, "Ctrl+p palette"), "{scrolled}");
    assert!(
        !scrolled.contains("Inventory"),
        "custom page-down did not scroll help: {scrolled}"
    );

    let resized = screen_text(resized_frame, 60, 100);
    assert!(
        resized.contains("Keyboard / effective bindings"),
        "{resized}"
    );
    for pair in ["Backspace clear", "Ctrl+p palette", "q quit"] {
        assert!(
            screen_has_pair(&resized, pair),
            "missing {pair}:\n{resized}"
        );
    }
    assert!(
        transcript.contains("\x1b[?1049l") && transcript.contains("\x1b[?25h"),
        "terminal was not restored: {transcript}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_selection_follows_a_pending_path_when_its_identity_arrives() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(&root.join("a-ready"), "git@github.com:org/zzz.git", true);
    // The pending row sorts after `zzz` by its path until its identity `aaa` arrives.
    let pending = root.join("zzzz-pending");
    init_repo(&pending, "git@github.com:org/aaa.git", true);
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    fs::create_dir_all(&tools).unwrap();
    fs::write(tools.join("git"), format!(
        "#!/bin/sh\ncase \"$*\" in *zzzz-pending*) while [ ! -f {} ]; do /bin/sleep 0.02; done;; esac\nexec {} \"$@\"\n",
        shell_word(&release), shell_word(&support::real_tool("git"))
    )).unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    let selected_pending = "selected: zzzz-pending".to_owned();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["selected: zzz", "pending", "zzzz-pending"],
                b"j".to_vec(),
            ),
            (vec![&selected_pending], b" ".to_vec()),
            (vec!["selected: aaa", "No active operation"], b"q".to_vec()),
        ],
        24,
        500,
        |index| {
            if index == 1 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_cursor_stays_on_the_top_row_while_the_scan_re_sorts_until_the_user_moves() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(&root.join("a-ready"), "git@github.com:org/zzz.git", true);
    init_repo(
        &root.join("zzzz-pending"),
        "git@github.com:org/aaa.git",
        true,
    );
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    fs::create_dir_all(&tools).unwrap();
    fs::write(tools.join("git"), format!(
        "#!/bin/sh\ncase \"$*\" in *zzzz-pending*) while [ ! -f {} ]; do /bin/sleep 0.02; done;; esac\nexec {} \"$@\"\n",
        shell_word(&release), shell_word(&support::real_tool("git"))
    )).unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    // The pending row is named by its path until its identity `aaa` arrives and sorts above
    // `zzz`; nothing is pressed, so the cursor moves with the top row.
    let transcript = run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["selected: zzz", "pending", "zzzz-pending"], Vec::new()),
            (vec!["selected: aaa", "No active operation"], b"q".to_vec()),
        ],
        24,
        500,
        |index| {
            if index == 0 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    let (_, rows) = inventory_grid(&screen_text(&transcript, 24, 500));
    let names = rows.iter().map(|row| row[0].as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["aaa", "zzz"]);
}

#[cfg(unix)]
#[test]
fn inventory_validates_all_binding_modes_before_entering_raw_mode() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[inventory.keys.normal]\nrefresh = [\"j\"]\n",
    )
    .unwrap();
    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[],
        24,
        80,
        1,
        |_| {},
    );
    assert!(
        transcript.contains("[inventory.keys.normal] binds j to down and to refresh"),
        "{transcript}"
    );
    assert!(
        !transcript.contains("\x1b[?1049h"),
        "raw terminal entered for invalid bindings"
    );
}

#[cfg(unix)]
#[test]
fn inventory_bindings_survive_symlinked_registration_and_show_direct_actions() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let target = temp.path().join("settings.toml");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let settings = "[inventory.keys.normal]\nrefresh = [\"x\"]\nclone = [\"e\"]\n[inventory.keys.inspection]\ncancel = [\"Backspace\"]\n";
    fs::write(&target, format!("root = \"repos\"\n{settings}")).unwrap();
    std::os::unix::fs::symlink(&target, &config).unwrap();
    for action in ["register", "unregister"] {
        let output = output(support::lager(&home, &config).args([action, "github.com/org/repo"]));
        assert!(output.status.success(), "{output:?}");
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("unknown config key `inventory`")
        );
        assert!(config.is_symlink());
        assert!(fs::read_to_string(&target).unwrap().contains(settings));
    }
    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["No repositories yet.", "pair: x refresh"],
                b"e".to_vec(),
            ),
            (vec!["Clone only unavailable: no row"], b"?".to_vec()),
            (
                vec!["HELP", "pair: Backspace close", "pair: e Clone"],
                vec![127],
            ),
            (vec!["NORMAL", "pair: x refresh"], b"q".to_vec()),
        ],
        40,
        100,
    );
    assert!(!screen_has_pair(
        &screen_text(&transcript, 40, 100),
        "e clone"
    ));
    assert!(
        !fs::read_to_string(&target)
            .unwrap()
            .contains("[[repositories]]")
    );
}

#[cfg(unix)]
#[test]
fn inventory_refresh_preserves_selection_across_checkout_and_declaration_rows() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let configured = root.join("org/same");
    let duplicate = root.join("other");
    init_repo(&root.join("alpha"), "git@github.com:org/alpha.git", true);
    init_repo(&configured, "git@github.com:org/same.git", true);
    init_repo(&duplicate, "git@github.com:org/same.git", true);
    let tools = temp.path().join("tools");
    let hold = temp.path().join("hold");
    fs::create_dir_all(&tools).unwrap();
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nif [ \"$2\" != {} ]; then while [ -e {} ]; do /bin/sleep 0.02; done; fi\nexec {} \"$@\"\n",
            shell_word(&root.join("alpha")),
            shell_word(&hold),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    let mut frames = Vec::new();

    run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["No active operation", "3 rows"],
                b"/~/repos/\rkk".to_vec(),
            ),
            (
                vec!["NORMAL · 3 rows", "/ ~/repos/", "selected: same"],
                vec![0x12],
            ),
            (
                vec![
                    "NORMAL · 3 rows",
                    "/ ~/repos/",
                    "absent: No active operation",
                ],
                Vec::new(),
            ),
            (
                vec!["No active operation", "explicit", "selected: same"],
                vec![0x12],
            ),
            (
                vec![
                    "NORMAL · 3 rows",
                    "/ ~/repos/",
                    "absent: No active operation",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "No active operation",
                    "unregistered",
                    "absent: explicit",
                    "selected: same",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        500,
        0,
        |index, _, frame| match index {
            1 => {
                fs::write(&hold, "hold").unwrap();
                fs::write(
                    &config,
                    "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/same\"\n",
                )
                .unwrap();
            }
            2 | 4 => fs::remove_file(&hold).unwrap(),
            3 => {
                frames.push(frame.to_owned());
                fs::write(&hold, "hold").unwrap();
                fs::write(&config, "root = \"repos\"\n").unwrap();
            }
            5 => frames.push(frame.to_owned()),
            _ => {}
        },
    );

    let [declaration_frame, checkout_frame] = frames.as_slice() else {
        panic!("expected declaration and checkout frames: {frames:?}");
    };
    for (representation, frame) in [
        ("declaration", declaration_frame),
        ("checkout", checkout_frame),
    ] {
        let screen = screen_text(frame, 24, 500);
        assert!(
            screen.contains("NORMAL · 3 rows") && screen.contains("  / ~/repos/"),
            "search did not survive refresh: {screen}"
        );
        let highlighted = highlighted_inventory_row(frame, 24, 500, "same")
            .unwrap_or_else(|| panic!("{representation} row was not selected:\n{screen}"));
        assert!(highlighted.contains("~/repos/org/same"), "{highlighted}");
        assert!(
            !highlighted.contains("~/repos/other"),
            "duplicate path took selection: {highlighted}"
        );
    }

    let declared_rows = inventory_rows(&screen_text(declaration_frame, 24, 500));
    let checkout_rows = inventory_rows(&screen_text(checkout_frame, 24, 500));
    let row_position = |rows: &[Vec<String>], path: &std::path::Path| {
        rows.iter()
            .position(|row| row[1] == format!("~/{}", path.strip_prefix(&home).unwrap().display()))
            .unwrap_or_else(|| panic!("missing {} in {rows:?}", path.display()))
    };
    // `same` has the owner `org` and `alpha` has none, in the declaration and checkout form alike.
    for rows in [&declared_rows, &checkout_rows] {
        assert!(
            row_position(rows, &configured) < row_position(rows, &root.join("alpha")),
            "owner order changed with the row form: {rows:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_terminal_equivalent_keys_share_reachability_and_collision_checks() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    // The terminal sends Ctrl+i as the Tab byte and Ctrl+] as 0x1D.
    for (binding, input) in [("Ctrl+i", b'\t'), ("Ctrl+]", 29)] {
        fs::write(
            &config,
            format!(
                "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n\
                 [inventory.keys.search]\naccept = [\"{binding}\"]\n"
            ),
        )
        .unwrap();
        run_inventory_pty_actions(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec!["No active operation"], b"/alpha".to_vec()),
                (vec!["SEARCH ·", "/ alpha", binding], vec![input]),
                (vec!["NORMAL ·", "/ alpha"], b"q".to_vec()),
            ],
            24,
            132,
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_interruptions_restore_the_controlling_terminal_and_reap_active_probes() {
    use std::os::fd::AsRawFd;
    for signal in [Some(libc::SIGINT), Some(libc::SIGTERM), None] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let root = home.join("repos");
        let config = temp.path().join("config.toml");
        let tools = temp.path().join("tools");
        let marker = temp.path().join("pids");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&tools).unwrap();
        fs::write(&config, "root = \"repos\"\n").unwrap();
        init_repo(&root.join("active"), "git@github.com:org/active.git", true);
        fs::write(tools.join("git"), format!(
            "#!/bin/sh\nif [ \"$3\" = status ]; then /bin/sleep 30 & printf '%s %s' \"$$\" \"$!\" > {}; wait; fi\nexec {} \"$@\"\n",
            shell_word(&marker), shell_word(&support::real_tool("git")),
        )).unwrap();
        support::make_stub(&tools.join("git")).unwrap();
        let processes = FixtureProcesses(marker);
        let mut interrupted_at = None;
        let transcript = run_inventory_pty_with_exit_observing(
            support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
            &[(
                vec!["pending"],
                if signal.is_none() {
                    vec![3]
                } else {
                    Vec::new()
                },
            )],
            24,
            132,
            128 + signal.unwrap_or(libc::SIGINT),
            |_, terminal, _| {
                processes.assert_running();
                interrupted_at = Some(Instant::now());
                if let Some(signal) = signal {
                    // SAFETY: the PTY descriptor is live; the foreground PID belongs to this fixture.
                    unsafe {
                        let foreground = libc::tcgetpgrp(terminal.as_raw_fd());
                        assert!(foreground > 0);
                        assert_eq!(libc::kill(foreground, signal), 0);
                    }
                }
            },
        );
        processes.assert_reaped_by(interrupted_at.unwrap() + Duration::from_secs(2));
        assert!(transcript.contains("\x1b[?1049l"));
        assert!(transcript.contains("\x1b[?25h"));
    }
}

#[cfg(unix)]
#[test]
fn inventory_palette_refresh_uses_effective_binding_and_preserves_filter() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let settings = |key: &str| {
        format!(
            "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[inventory.keys.normal]\nrefresh = [\"{key}\"]\n"
        )
    };
    fs::write(&config, settings("x")).unwrap();
    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["No active operation"], b"/alpha\r\x10refresh".to_vec()),
            (
                vec!["Actions · alpha", "> refresh█", "pair: all x"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "NORMAL ·",
                    "/ alpha",
                    "pair: o refreshes",
                    "selected: alpha",
                ],
                b"\x10refresh".to_vec(),
            ),
            (vec!["> refresh█", "pair: all o"], b"\r".to_vec()),
            (
                vec!["NORMAL ·", "/ alpha", "pair: z refreshes"],
                b"\x10".to_vec(),
            ),
            (vec!["Actions · alpha", "/ alpha"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "absent: Actions ·", "/ alpha"], vec![127]),
            (vec!["NORMAL ·", "/ Search repositories"], b"q".to_vec()),
        ],
        24,
        132,
        |action| match action {
            1 => fs::write(&config, settings("o")).unwrap(),
            3 => fs::write(&config, settings("z")).unwrap(),
            _ => {}
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_compact_hints_keep_actions_and_popup_exit_routes_visible() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "Path and origin:",
                    "pair: i inspect",
                    "pair: Ctrl+p palette",
                    "pair: / search",
                    "pair: ? help",
                    "pair: q quit",
                ],
                b"\x10".to_vec(),
            ),
            (
                vec!["Actions · alpha", "↑/↓ select · Enter run · Esc close"],
                b"insp\r".to_vec(),
            ),
            (
                vec!["Inspect / alpha", "j/k scroll · y yank · Esc close"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "pair: i inspect", "pair: Ctrl+p palette"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_holds_its_entries_and_one_hint_row_over_an_empty_hint_bar() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    for (rows, cols) in [(32, 132), (24, 80)] {
        let mut palette = String::new();
        run_inventory_pty_with_exit_observing(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec!["NORMAL · 1 row", "absent: Scanning"], b"\x10".to_vec()),
                (
                    vec![
                        "Actions · alpha",
                        "↑/↓ select · Enter run · Esc close",
                        "absent: q quit",
                    ],
                    b"\x1b".to_vec(),
                ),
                (vec!["NORMAL", "absent: Actions ·"], b"q".to_vec()),
            ],
            rows,
            cols,
            0,
            |action, _, frame| {
                if action == 1 {
                    palette = frame.to_owned();
                }
            },
        );
        let (rows, cols) = (rows as usize, cols as usize);
        let screen = screen_text(&palette, rows, cols);
        let lines = screen.split('\n').collect::<Vec<_>>();
        let body = lines
            .iter()
            .map(|line| line.split('│').nth(1).unwrap_or_default().trim())
            .collect::<Vec<_>>();
        for line in [
            "▸ Inspect repository",
            "Yank …",
            "↑/↓ select · Enter run · Esc close",
        ] {
            assert!(
                body.iter().any(|body| body.starts_with(line)),
                "{line}:\n{screen}"
            );
        }
        assert_eq!(lines[rows - 1], "", "{screen}");
        assert!(
            styled_screen(&palette, rows, cols)[rows - 1]
                .iter()
                .all(|(_, reversed)| *reversed),
            "the empty hint bar stays a bar:\n{screen}"
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_help_follows_its_board_with_one_hint_row_over_an_empty_hint_bar() {
    let (temp, home, config) = open_session_fixture("");
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    let mut help = String::new();
    run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: ● core"],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Batch progress",
                    "j/k scroll · Esc close",
                    "absent: q quit",
                ],
                b"\x1b[6~".to_vec(),
            ),
            // The last Batch progress lines and the keyless row actions follow, a scroll away.
            (
                vec![
                    "Keyboard / effective bindings",
                    "close when done",
                    "pair: unbound Remove",
                    "only, Clone only,",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"q".to_vec()),
        ],
        33,
        132,
        0,
        |action, _, frame| {
            if action == 1 {
                help = frame.to_owned();
            }
        },
    );
    let screen = screen_text(&help, 33, 132);
    let lines = screen.split('\n').collect::<Vec<_>>();
    let body = lines
        .iter()
        .filter_map(|line| line.split('│').nth(1))
        .map(|inner| inner.strip_prefix("  ").unwrap_or(inner).trim_end())
        .collect::<Vec<_>>();
    let at = |text: &str| {
        body.iter()
            .position(|line| line.starts_with(text))
            .unwrap_or_else(|| panic!("{text}:\n{screen}"))
    };
    // At 132×32 Inventory sits beside This row, Every popup and Batch progress.
    let top = at("Inventory");
    let columns = body[top..]
        .iter()
        .take_while(|line| !line.starts_with("j/k scroll"))
        .collect::<Vec<_>>();
    let split = columns[0]
        .find("This row")
        .map(|at| columns[0][..at].chars().count())
        .expect(&screen);
    let left = columns
        .iter()
        .map(|line| {
            line.chars()
                .take(split)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>();
    let right = columns
        .iter()
        .map(|line| {
            line.chars()
                .skip(split)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        left[..16],
        [
            "Inventory",
            "j/k ↑/↓       move",
            "/             search",
            "Esc           clear marks, then search",
            "Backspace     clear search",
            "f             filter",
            "Ctrl+s        only open sessions",
            "Ctrl+d        only dirty rows",
            "c             create repository …",
            "a             add …",
            "t             toggle display …",
            "Ctrl+r        refresh all",
            "p             problems",
            "Ctrl+p        palette",
            "?/F1          help",
            "q             quit",
        ],
        "{screen}"
    );
    assert_eq!(
        right[..24],
        [
            "This row",
            "Enter         open session",
            "Space         mark",
            "i             inspect",
            "R             register / unregister",
            "d             delete …",
            "y             yank …",
            "r             remote …",
            "g             lazygit",
            "s             session …",
            "w             worktrees & branches …",
            "b             … on Local",
            "",
            "Every popup",
            "j/k ↑/↓ Tab/Shift+Tab  move",
            "PageUp/PageDown        scroll",
            "Enter                  choose",
            "Space                  tick",
            "g                      Delete question: open lazygit",
            "y                      Delete question: delete anyway",
            "Esc/q                  close",
            "? / Ctrl+q             help / quit",
            "",
            "Batch progress",
        ],
        "{screen}"
    );
    assert!(
        !body
            .iter()
            .any(|line| line.contains("Other modes") || line.contains("Sessions")),
        "{screen}"
    );
    assert!(!screen.contains("No default key"), "{screen}");
    assert_eq!(lines[32], "", "{screen}");
    assert!(
        styled_screen(&help, 33, 132)[32]
            .iter()
            .all(|(_, reversed)| *reversed),
        "the empty hint bar stays a bar:\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_help_uses_the_invoking_mode_and_returns_to_it() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[inventory.keys.search]\naccept = [\"Ctrl+a\"]\ncancel = [\"Ctrl+e\"]\n").unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Path and origin:"], b"/alpha\x1bOP".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Search mode",
                    "Ctrl+a / Ctrl+e",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["SEARCH ·", "/ alpha"], vec![5]),
            (vec!["NORMAL ·", "/ alpha"], b"\x10\x1bOP".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Palette mode",
                    "↑/↓ Ctrl+n/Ctrl+p",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Actions · alpha"], b"insp\r?".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inspect mode",
                    "j/k ↑/↓ Tab/Shift+Tab",
                    "PageUp/PageDown",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Inspect / alpha"], vec![17]),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_inspect_shows_no_actions_and_typed_action_keys_change_nothing() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    let repository = home.join("repos/org/alpha");
    fs::create_dir_all(&repository).unwrap();
    let settings = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, settings).unwrap();
    init_repo(&repository, "git@github.com:org/alpha.git", true);
    let head = fs::read(repository.join(".git/HEAD")).unwrap();
    let git_config = fs::read(repository.join(".git/config")).unwrap();
    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Path and origin:"], b"i".to_vec()),
            (vec!["Inspect / alpha"], vec![b'j'; 40]),
            (
                vec![
                    "pair: Changes clean",
                    "absent: available",
                    "absent: no-op",
                    "absent: removes the found path",
                ],
                b"ad \x1b".to_vec(),
            ),
            (vec!["NORMAL", "selected: alpha"], b"q".to_vec()),
        ],
        24,
        80,
    );
    // Typed inside Inspect, `d` is no action: the Delete popup never opened.
    assert!(!transcript.contains("Delete · alpha"));
    assert_eq!(fs::read_to_string(&config).unwrap(), settings);
    assert_eq!(fs::read(repository.join(".git/HEAD")).unwrap(), head);
    assert_eq!(
        fs::read(repository.join(".git/config")).unwrap(),
        git_config
    );
    assert!(repository.is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_inspect_keeps_wildcard_relationships_on_exact_declarations() {
    for cloned in [false, true] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let config = temp.path().join("config.toml");
        let root = home.join("repos");
        fs::create_dir_all(&root).unwrap();
        fs::write(&config, "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"team/alpha\"]\n[[repositories]]\nurl = \"github.com/org/team/*\"\n[[repositories]]\nurl = \"github.com/org/team/alpha\"\n").unwrap();
        if cloned {
            init_repo(
                &root.join("org/team/alpha"),
                "git@github.com:org/team/alpha.git",
                true,
            );
        }
        run_inventory_pty_actions(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec!["Path and origin:"], b"i".to_vec()),
                (
                    vec!["Inspect / alpha", "pair: Registration explicit"],
                    vec![b'j'; 60],
                ),
                (
                    vec![
                        "excluded by github.com/org/*",
                        "covered by github.com/org/team/*",
                    ],
                    b"\x1b".to_vec(),
                ),
                (vec!["NORMAL", "selected: alpha"], b"q".to_vec()),
            ],
            24,
            80,
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_palette_scrolls_with_visible_title_and_hints_after_resize() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let mut frames = Vec::new();
    let mut last = b"\x0e".repeat(40);
    last.extend(b"\x1bOP");
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Scan complete · 0 repositories"], b"\x10".to_vec()),
            (vec!["Actions", "Inspect repository"], last),
            (vec!["Keyboard / effective bindings"], b"\x1b".to_vec()),
            (
                vec!["Actions", "pair: Enter run", "pair: Esc close"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Actions"], b"q".to_vec()),
        ],
        12,
        80,
        0,
        |action, terminal, frame| {
            if action == 3 {
                frames.push(frame.to_owned());
                resize_pty(terminal, 24, 80);
            }
        },
    );
    let small = screen_text(&frames[0], 12, 80);
    let popup = small
        .lines()
        .skip(1)
        .take(10)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        popup.contains("▸ Remote …"),
        "the palette did not scroll to its final item:\n{small}"
    );
    assert!(!popup.contains("Inspect repository"), "{small}");
}

#[cfg(unix)]
#[test]
fn inventory_search_and_inspection_remain_live_during_a_controlled_probe() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let marker = temp.path().join("started");
    let release = temp.path().join("release");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&tools).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("hidden/zephyr-target"),
        "git@github.com:org/alpha.git",
        true,
    );
    fs::write(tools.join("git"), format!(
        "#!/bin/sh\nif [ \"$3\" = status ]; then printf started > {}; while [ ! -f {} ]; do /bin/sleep 0.02; done; fi\nexec {} \"$@\"\n",
        shell_word(&marker), shell_word(&release), shell_word(&support::real_tool("git")),
    )).unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["pending"], b"/zphrtrgt".to_vec()),
            (
                vec!["SEARCH ·", "/ zphrtrgt", "1 row", "pending"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "/ zphrtrgt"], b"i".to_vec()),
            (vec!["INSPECT", "pair: Origin pending"], Vec::new()),
            (vec!["Inspect / unavailable"], b"\x1b".to_vec()),
            (
                vec!["Path and origin:", "NORMAL ·", "/ zphrtrgt"],
                b"\x7f/~/repos/hidden/zephyr-target\r".to_vec(),
            ),
            (
                vec!["NORMAL ·", "/ ~/repos/hidden/zephyr-target", "1 row"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        |action| {
            if action == 0 {
                wait_for_file(&marker);
            }
            if action == 1 {
                assert!(!release.exists());
            }
            if action == 3 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_during_a_scan_inspect_and_the_palette_keep_an_unobserved_destination_unknown() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let marker = temp.path().join("started");
    let release = temp.path().join("release");
    fs::create_dir_all(root.join("org/zphqxjvk")).unwrap();
    fs::write(root.join("org/zphqxjvk/notes"), "kept\n").unwrap();
    fs::create_dir_all(&tools).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/zphqxjvk\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("hold/zephyr"),
        "git@github.com:org/zephyr.git",
        true,
    );
    fs::write(tools.join("git"), format!(
        "#!/bin/sh\nif [ \"$3\" = status ]; then printf started > {}; while [ ! -f {} ]; do /bin/sleep 0.02; done; fi\nexec {} \"$@\"\n",
        shell_word(&marker), shell_word(&release), shell_word(&support::real_tool("git")),
    )).unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["pending"], b"/zphqxjvk".to_vec()),
            (vec!["SEARCH ·", "1 row"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "/ zphqxjvk"], b"i".to_vec()),
            (
                vec!["INSPECT", "pair: Checkout unknown", "absent: unavailable"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "/ zphqxjvk"], b"\x10only".to_vec()),
            (
                vec![
                    "Actions · zphqxjvk",
                    "> only█",
                    "checkout state is unknown until it is observed",
                    "absent: holds no observed checkout",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Actions ·"], b"d".to_vec()),
            (
                vec!["Delete unavailable: checkout state is unknown until it is observed"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
        |action| {
            if action == 0 {
                wait_for_file(&marker);
            }
            if action == 7 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_dialog_overrides_refresh_atomically_and_keep_all_exit_routes_reachable() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    let settings = |accept: &str, popup_accept: &str, refresh: &str| {
        format!(
            "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[inventory.keys.normal]\nrefresh = [\"{refresh}\"]\n[inventory.keys.popup]\naccept = [{popup_accept}]\ncancel = [\"Ctrl+e\"]\nhelp = [\"F1\"]\nquit = [\"Ctrl+q\"]\n[inventory.keys.inspection]\naccept = [\"{accept}\"]\ncancel = [\"Ctrl+e\"]\nhelp = [\"F1\"]\nquit = [\"Ctrl+q\"]\n"
        )
    };
    fs::write(&config, settings("Ctrl+b", "\"Ctrl+a\"", "X")).unwrap();
    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["No active operation"], b"y".to_vec()),
            (
                vec!["YANK ·", "pair: Ctrl+a copy", "pair: Ctrl+e close"],
                vec![5],
            ),
            (vec!["NORMAL", "absent: YANK"], b"i".to_vec()),
            (vec!["Inspect / alpha", "pair: Ctrl+e close"], vec![2]),
            (vec!["NORMAL", "absent: INSPECT"], b"X".to_vec()),
            (vec!["NORMAL ·", "pair: o refreshes"], b"y\x1bOP".to_vec()),
            (
                vec!["Keyboard / effective bindings", "pair: Ctrl+e close"],
                vec![4],
            ),
            (vec!["YANK ·", "absent: HELP"], vec![5]),
            (vec!["NORMAL", "absent: YANK"], b"i".to_vec()),
            (
                vec!["Inspect / alpha", "pair: Ctrl+e close"],
                b"\x1bOP".to_vec(),
            ),
            (
                vec!["Keyboard / effective bindings", "pair: Ctrl+d close"],
                vec![4],
            ),
            (vec!["INSPECT", "absent: HELP"], vec![5]),
            (vec!["NORMAL", "absent: INSPECT"], b"o".to_vec()),
            (
                vec!["refresh failed:", "must remain reachable"],
                b"y".to_vec(),
            ),
            (vec!["YANK ·", "pair: Ctrl+a copy"], vec![5]),
            (vec!["NORMAL", "absent: YANK"], b"i".to_vec()),
            (vec!["INSPECT", "pair: Ctrl+e close"], b"\x1bOP".to_vec()),
            (
                vec!["Keyboard / effective bindings", "pair: Ctrl+d close"],
                vec![17],
            ),
        ],
        24,
        100,
        1,
        |action| match action {
            4 => fs::write(&config, settings("Ctrl+d", "\"Ctrl+a\"", "o")).unwrap(),
            12 => fs::write(&config, settings("Ctrl+b", "", "z")).unwrap(),
            _ => {}
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_inspect_keeps_originless_conflict_and_unreadable_facts_distinct() {
    for (case, fact, exit) in [
        ("originless", ("Origin", "No origin"), 0),
        ("conflict", ("Checkout", "conflict"), 0),
        ("unreadable", ("Checkout", "unreadable"), 1),
    ] {
        let fact = format!("{:<19}{}", fact.0, fact.1);
        let temp = temp_dir();
        let home = temp.path().join("home");
        let config = temp.path().join("config.toml");
        let repository = home.join("repos/org/alpha");
        fs::create_dir_all(&repository).unwrap();
        fs::write(
            &config,
            if case == "originless" {
                "root = \"repos\"\n"
            } else {
                "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n"
            },
        )
        .unwrap();
        match case {
            "originless" => init_repo_without_origin(&repository),
            "conflict" => init_repo(&repository, "git@github.com:org/different.git", true),
            _ => fs::set_permissions(&repository, fs::Permissions::from_mode(0o000)).unwrap(),
        }
        let ready = if case == "unreadable" {
            "Scan incomplete:"
        } else {
            "Path and origin:"
        };
        run_inventory_pty_with_exit(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec![ready], b"i".to_vec()),
                (vec!["Inspect /", fact.as_str()], vec![17]),
            ],
            24,
            80,
            exit,
            |action| {
                if action == 1 && case == "unreadable" {
                    fs::set_permissions(&repository, fs::Permissions::from_mode(0o755)).unwrap();
                }
            },
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_no_color_applies_to_rows_and_popups() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config)
            .arg("tui")
            .env("NO_COLOR", "1"),
        &[
            (
                vec!["No active operation", "explicit", "missing"],
                b"\x10".to_vec(),
            ),
            (vec!["Actions · alpha"], b"\r".to_vec()),
            (vec!["Inspect / alpha"], b"?".to_vec()),
            (vec!["Keyboard / effective bindings"], vec![17]),
        ],
        24,
        132,
    );
    for sequence in transcript.split("\x1b[").skip(1) {
        if let Some((parameters, _)) = sequence.split_once('m')
            && parameters
                .chars()
                .all(|character| character.is_ascii_digit() || character == ';')
        {
            assert!(
                !parameters
                    .split(';')
                    .filter_map(|code| code.parse::<u16>().ok())
                    .any(|code| matches!(code, 30..=38 | 40..=48 | 90..=97 | 100..=107)),
                "NO_COLOR emitted color SGR {parameters}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_help_wraps_long_effective_binding_lists() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, r#"root = "repos"
[inventory.keys.normal]
down = ["Ctrl+a", "Ctrl+b", "Ctrl+e", "Ctrl+f", "Ctrl+g", "Ctrl+h", "Ctrl+j", "Ctrl+k", "Ctrl+l", "Ctrl+n", "Ctrl+o", "Ctrl+q", "Ctrl+t", "Ctrl+u", "Ctrl+v", "Ctrl+w", "Ctrl+x", "Ctrl+y"]
"#).unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Scan complete · 0 repositories"], b"?".to_vec()),
            (vec!["Keyboard / effective bindings", "Ctrl+y"], vec![17]),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_event_reader_preserves_input_ready_with_resize() {
    use crossterm::{event, terminal};

    let name = "inventory_event_reader_preserves_input_ready_with_resize";
    if let Some(release) = std::env::var_os("LAGER_TEST_EVENT_RELEASE") {
        terminal::enable_raw_mode().unwrap();
        assert!(!event::poll(Duration::from_millis(1)).unwrap());
        println!("\r\nREADY\x1b[0m\r");
        let deadline = Instant::now() + Duration::from_secs(5);
        while terminal::size().unwrap() != (80, 16) {
            assert!(Instant::now() < deadline, "resize was not delivered");
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("\r\nRESIZED\x1b[0m\r");
        while !std::path::Path::new(&release).exists() {
            assert!(Instant::now() < deadline, "input was not released");
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut resized = false;
        let mut escaped = false;
        for _ in 0..2 {
            if event::poll(Duration::from_millis(200)).unwrap() {
                match event::read().unwrap() {
                    event::Event::Resize(80, 16) => resized = true,
                    event::Event::Key(key) if key.code == event::KeyCode::Esc => escaped = true,
                    _ => {}
                }
            }
        }
        terminal::disable_raw_mode().unwrap();
        assert!(
            resized && escaped,
            "lost ready event: resize={resized}, escape={escaped}"
        );
        return;
    }

    let temp = temp_dir();
    let release = temp.path().join("release");
    run_inventory_pty_with_exit_observing(
        Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
            .env("LAGER_TEST_EVENT_RELEASE", &release),
        &[(vec!["READY"], vec![]), (vec!["RESIZED"], vec![])],
        24,
        80,
        0,
        |action, writer, _| match action {
            0 => resize_pty(writer, 16, 80),
            1 => {
                writer.write_all(b"\x1b").unwrap();
                writer.flush().unwrap();
                fs::write(&release, "ready").unwrap();
            }
            _ => unreachable!(),
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_popup_q_returns_to_the_previous_view() {
    let temp = tempfile::Builder::new().prefix("beta-").tempdir().unwrap();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[[repositories]]\nurl = \"github.com/org/beta\"\n").unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Path and origin:"], b"/org/beta\r".to_vec()),
            (
                vec!["NORMAL ·", "/ org/beta", "selected: beta"],
                b"t".to_vec(),
            ),
            (vec!["Toggle display"], b"?".to_vec()),
            (vec!["Keyboard / effective bindings"], b"q".to_vec()),
            (vec!["Toggle display", "absent: HELP"], b"q".to_vec()),
            (
                vec!["NORMAL ·", "/ org/beta", "selected: beta", "absent: TOGGLE"],
                b"i".to_vec(),
            ),
            (vec!["Inspect / beta"], b"?".to_vec()),
            (vec!["Keyboard / effective bindings"], b"q".to_vec()),
            (vec!["Inspect / beta", "absent: HELP"], b"q".to_vec()),
            (
                vec![
                    "NORMAL ·",
                    "/ org/beta",
                    "selected: beta",
                    "absent: INSPECT",
                ],
                b"?".to_vec(),
            ),
            (vec!["Keyboard / effective bindings"], b"q".to_vec()),
            (
                vec!["NORMAL ·", "/ org/beta", "selected: beta", "absent: HELP"],
                b"/\x1bOP".to_vec(),
            ),
            (vec!["Keyboard / effective bindings"], b"q".to_vec()),
            (
                vec!["SEARCH ·", "/ org/beta", "absent: HELP"],
                b"q".to_vec(),
            ),
            (vec!["SEARCH ·", "/ org/betaq"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "/ org/betaq"], vec![127]),
            (
                vec!["NORMAL · 2 rows", "/ Search repositories"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_popup_quit_routes_and_explicit_overrides_remain_effective() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    for (overrides, quit) in [
        ("", vec![17]),
        (
            "[inventory.keys.popup]\ncancel = [\"Esc\"]\nquit = [\"q\"]\n[inventory.keys.inspection]\ncancel = [\"Esc\"]\nquit = [\"q\"]\n",
            b"q".to_vec(),
        ),
    ] {
        fs::write(
            &config,
            format!(
                "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n{overrides}"
            ),
        )
        .unwrap();
        for (open, title) in [
            (b"t", "Toggle display"),
            (b"i", "Inspect / alpha"),
            (b"?", "Keyboard / effective bindings"),
        ] {
            let transcript = run_inventory_pty_actions(
                support::lager(&home, &config).arg("tui"),
                &[
                    (vec!["Path and origin:"], open.to_vec()),
                    (vec![title], quit.clone()),
                ],
                24,
                80,
            );
            assert!(transcript.contains("\x1b[?1049l") && transcript.contains("\x1b[?25h"));
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_marks_survive_filtering_and_refresh_and_report_vanished_entries() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[[repositories]]\nurl = \"github.com/org/beta\"\n[[repositories]]\nurl = \"github.com/team/*\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo_without_origin(&root.join("scratch/gone"));

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                // The cursor may start on any row while the scan runs; clamp it to the top.
                b"kk ".to_vec(),
            ),
            (
                vec!["▌alpha", "   beta", "1 marked · 0 hidden"],
                b"jj ".to_vec(),
            ),
            (
                vec!["▌gone", "2 marked · 0 hidden"],
                b"/org/alpha\r".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "▌alpha", "2 marked · 1 hidden"],
                vec![0x12],
            ),
            (
                vec![
                    "absent: Scanning",
                    "Removed 1 mark: its entry vanished",
                    "1 marked · 0 hidden",
                    "▌alpha",
                    "/ org/alpha",
                ],
                vec![127],
            ),
            (
                vec!["NORMAL · 2 rows", "absent: gone", "▌alpha", "   beta"],
                b"kj ".to_vec(),
            ),
            (vec!["▌beta", "2 marked · 0 hidden"], b"\x1b".to_vec()),
            (
                vec!["Cleared 2 marks", "absent: marked ·", "absent: ▌"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                fs::remove_dir_all(root.join("scratch")).unwrap();
            }
        },
    );
}

/// `alpha` and `beta` under `org`; returns home and config.
#[cfg(unix)]
fn marks_fixture(temp: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let home = temp.join("home");
    let root = home.join("repos");
    let config = temp.join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    for name in ["alpha", "beta"] {
        init_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
            true,
        );
    }
    (home, config)
}

/// The cells of the table row whose repository is `name`.
#[cfg(unix)]
fn row_cells(input: &str, rows: usize, cols: usize, name: &str) -> Vec<(char, bool, bool)> {
    let name = name.chars().collect::<Vec<_>>();
    styled_cells(input, rows, cols)
        .into_iter()
        .find(|line| {
            line[3..]
                .iter()
                .zip(&name)
                .all(|((character, _, _), expected)| character == expected)
        })
        .unwrap_or_else(|| panic!("no row {name:?}:\n{}", screen_text(input, rows, cols)))
}

#[cfg(unix)]
#[test]
fn inventory_a_marked_row_shows_a_gutter_marker_on_a_tinted_row_and_keeps_it_when_selected() {
    let temp = temp_dir();
    let (home, config) = marks_fixture(temp.path());
    let mut frames = Vec::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "absent: clear marks"],
                b"kk j".to_vec(),
            ),
            (vec!["1 marked · 0 hidden", "selected: beta"], b"k".to_vec()),
            (vec!["selected: alpha"], b"q".to_vec()),
        ],
        24,
        132,
        0,
        |action, _, frame| {
            if action > 0 {
                frames.push(frame.to_owned());
            }
        },
    );
    let [marked, selected] = frames.as_slice() else {
        panic!("expected two frames: {frames:?}");
    };
    let alpha = row_cells(marked, 24, 132, "alpha");
    let beta = row_cells(marked, 24, 132, "beta");
    let screen = screen_text(marked, 24, 132);
    assert_eq!(
        alpha[2].0, '▌',
        "the marked row shows its marker:\n{screen}"
    );
    assert!(
        alpha
            .iter()
            .enumerate()
            .all(|(column, (_, reversed, tinted))| *tinted == (column != 2) && !reversed),
        "the marked row is tinted across its width, its gutter cell aside:\n{screen}"
    );
    assert_eq!(
        screen.lines().last().map(str::trim_end),
        Some(
            "  Esc clear marks  Space mark  R register  d delete  y yank  Ctrl+p palette  ? help  q quit"
        ),
        "while marks exist the footer leads with the clear key and lists what acts on marks:\n{screen}"
    );
    assert_eq!(
        beta[2].0, ' ',
        "an unmarked row has an empty gutter:\n{screen}"
    );
    assert!(
        beta.iter()
            .all(|(_, reversed, tinted)| *reversed && !tinted),
        "the selected unmarked row stays reversed without a tint:\n{screen}"
    );
    let alpha = row_cells(selected, 24, 132, "alpha");
    let screen = screen_text(selected, 24, 132);
    assert_eq!(
        alpha[2],
        ('▌', true, false),
        "the selected marked row keeps its marker:\n{screen}"
    );
    assert!(
        alpha
            .iter()
            .all(|(_, reversed, tinted)| *reversed && !tinted),
        "the selected marked row is reversed without a tint:\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_a_marked_row_under_no_color_shows_only_the_marker() {
    let temp = temp_dir();
    let (home, config) = marks_fixture(temp.path());
    let mut frames = Vec::new();
    let transcript = run_inventory_pty_with_exit_observing(
        support::lager(&home, &config)
            .arg("tui")
            .env("NO_COLOR", "1"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kk j".to_vec(),
            ),
            (vec!["1 marked · 0 hidden", "selected: beta"], b"q".to_vec()),
        ],
        24,
        132,
        0,
        |action, _, frame| {
            if action == 1 {
                frames.push(frame.to_owned());
            }
        },
    );
    let [marked] = frames.as_slice() else {
        panic!("expected one frame: {frames:?}");
    };
    let alpha = row_cells(marked, 24, 132, "alpha");
    let screen = screen_text(marked, 24, 132);
    assert_eq!(alpha[2].0, '▌', "the marker carries the mark:\n{screen}");
    assert!(
        styled_cells(&transcript, 24, 132)
            .iter()
            .flatten()
            .all(|(_, _, tinted)| !tinted),
        "NO_COLOR draws no background:\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_footer_leads_with_the_effective_clear_key_while_marks_exist() {
    let temp = temp_dir();
    let (home, config) = marks_fixture(temp.path());
    fs::write(
        &config,
        "root = \"repos\"\n[inventory.keys.normal]\nclear = [\"x\"]\n",
    )
    .unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "absent: clear marks"],
                b" ".to_vec(),
            ),
            (
                vec!["1 marked · 0 hidden", "  x clear marks  "],
                b"x".to_vec(),
            ),
            (vec!["Cleared 1 mark", "absent: clear marks"], b"q".to_vec()),
        ],
        24,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_y_yanks_each_full_original_value_from_the_root_and_from_inspect() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let checkout = root.join("archive\tcopy/alpha");
    init_repo(&checkout, "git@github.com:org/alpha.git", true);
    let branch = "feature/an-extremely-long-branch-name-that-the-cell-cuts";
    run_git(&checkout, &["checkout", "-qb", branch]);
    let tools = temp.path().join("tools");
    let copied = temp.path().join("copied");
    desktop_stubs(
        &tools,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(&copied)),
    );
    fs::write(&copied, "").unwrap();

    let mut values = Vec::new();
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "selected: alpha",
                    "y yank",
                ],
                b"y".to_vec(),
            ),
            (
                vec![
                    "YANK",
                    "Yank",
                    "pair: p Path",
                    "pair: Path ~/repos/archive\\tcopy/alpha",
                    "pair: r Remote",
                    "pair: Remote git@github.com:org/alpha.git",
                    "pair: i Identity",
                    "pair: Identity github.com/org/alpha",
                    "pair: b Branch",
                    "j/k select · Enter copy · Esc close",
                ],
                b"p".to_vec(),
            ),
            (vec!["Copied path of alpha", "NORMAL"], b"yr".to_vec()),
            (vec!["Copied remote of alpha", "NORMAL"], b"i".to_vec()),
            (
                vec!["Inspect / alpha", "y yank · Esc close", "absent: c copy"],
                b"c".to_vec(),
            ),
            (vec!["Inspect / alpha", "absent: YANK"], b"y".to_vec()),
            (vec!["YANK", "pair: i Identity"], b"i".to_vec()),
            (
                vec!["Copied identity of alpha", "INSPECT", "absent: YANK"],
                b"y".to_vec(),
            ),
            (vec!["YANK"], b"jjj\r".to_vec()),
            (
                vec!["Copied branch of alpha", "INSPECT", "absent: YANK"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: INSPECT"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if matches!(action, 2 | 3 | 7 | 9) {
                values.push(fs::read(&copied).unwrap());
            }
        },
    );
    let path = fs::canonicalize(&checkout).unwrap();
    assert!(
        values[0] == checkout.as_os_str().as_encoded_bytes()
            || values[0] == path.as_os_str().as_encoded_bytes(),
        "{:?}",
        String::from_utf8_lossy(&values[0])
    );
    assert_eq!(
        values[1..],
        [
            b"git@github.com:org/alpha.git".to_vec(),
            b"github.com/org/alpha".to_vec(),
            branch.as_bytes().to_vec(),
        ]
    );

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"yp".to_vec(),
            ),
            (
                vec![
                    "Copy unavailable: no clipboard utility found",
                    "absent: Copied",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_y_lists_one_line_per_remote_and_r_yanks_the_first() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let checkout = root.join("org/alpha");
    init_repo(&checkout, "git@github.com:org/alpha.git", true);
    // `mirror` sorts before `origin`, so origin leads by rule, not by Git's order.
    run_git(
        &checkout,
        &[
            "remote",
            "add",
            "mirror",
            "https://bitbucket.org/org/alpha.git",
        ],
    );
    let tools = temp.path().join("tools");
    let copied = temp.path().join("copied");
    desktop_stubs(
        &tools,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(&copied)),
    );
    fs::write(&copied, "").unwrap();

    let mut values = Vec::new();
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"y".to_vec(),
            ),
            (
                vec![
                    "YANK",
                    "r Remote · origin",
                    "pair: origin git@github.com:org/alpha.git",
                    "Remote · mirror",
                    "absent: r Remote · mirror",
                    "pair: mirror https://bitbucket.org/org/alpha.git",
                    "pair: i Identity",
                ],
                b"r".to_vec(),
            ),
            (
                vec!["Copied remote origin of alpha", "absent: YANK"],
                b"y".to_vec(),
            ),
            (vec!["YANK"], b"jj\r".to_vec()),
            (
                vec!["Copied remote mirror of alpha", "absent: YANK"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if matches!(action, 2 | 4) {
                values.push(fs::read(&copied).unwrap());
            }
        },
    );
    assert_eq!(
        values,
        [
            b"git@github.com:org/alpha.git".to_vec(),
            b"https://bitbucket.org/org/alpha.git".to_vec(),
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_y_keeps_a_value_the_row_lacks_disabled_and_the_palette_lists_each_yank_once() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo_without_origin(&root.join("scratch"));
    let tools = temp.path().join("tools");
    let copied = temp.path().join("copied");
    desktop_stubs(
        &tools,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(&copied)),
    );
    fs::write(&copied, "").unwrap();

    let mut values = Vec::new();
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: scratch"],
                b"y".to_vec(),
            ),
            (
                vec![
                    "YANK",
                    "pair: r Remote",
                    "pair: Remote no",
                    "no remote observed",
                    "pair: Identity identity",
                ],
                b"r".to_vec(),
            ),
            (
                vec!["Yank remote unavailable: no remote observed", "YANK"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: YANK"], b"\x10yank".to_vec()),
            (
                vec![
                    "PALETTE",
                    "pair: path y",
                    "pair: y p",
                    "pair: y r",
                    "absent: remote no",
                    "pair: identity identity",
                    "absent: Identity",
                    "pair: y b",
                    "absent: Copy value",
                    "absent: Origin",
                    "▸ Yank …",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["YANK", "pair: p Path", "absent: PALETTE"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: YANK"], b"\x10yank bra\r".to_vec()),
            (
                vec!["Copied branch of scratch", "NORMAL", "absent: PALETTE"],
                b"\x10yank rem\r".to_vec(),
            ),
            // Git, not the scan, says the checkout has no remote.
            (
                vec![
                    "Yank remote unavailable: no remote observed",
                    "NORMAL",
                    "absent: YANK",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if action == 7 {
                values.push(fs::read(&copied).unwrap());
            }
        },
    );
    assert_eq!(values, [b"main".to_vec()]);
}

#[cfg(unix)]
#[test]
fn inventory_open_origin_opens_only_a_derived_https_address() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let marker = temp.path().join("executed");
    init_repo(
        &root.join("odd/tool"),
        &format!("ext::sh -c touch% {}", marker.display()),
        true,
    );
    let tools = temp.path().join("tools");
    let opened = temp.path().join("opened");
    desktop_stubs(
        &tools,
        &["open", "xdg-open"],
        // The file appears with its content: written beside it, then moved into place.
        &format!(
            "printf '%s\\n' \"$@\" > {tmp} && /bin/mv {tmp} {}",
            shell_word(&opened),
            tmp = shell_word(&opened.with_extension("tmp"))
        ),
    );

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kkjro".to_vec(),
            ),
            (
                vec!["Opening https://github.com/org/alpha in the browser"],
                b"kro".to_vec(),
            ),
            (
                vec!["Open in browser unavailable: the repository identity has characters"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 1 {
                wait_for_file(&opened);
                assert_eq!(
                    fs::read_to_string(&opened).unwrap(),
                    "https://github.com/org/alpha\n"
                );
                fs::remove_file(&opened).unwrap();
            }
        },
    );
    assert!(!opened.exists(), "an unsupported origin reached the opener");
    assert!(!marker.exists(), "an origin scheme was executed");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kkjro".to_vec(),
            ),
            (
                vec!["Open in browser unavailable: no URL opener found"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_reaches_every_entry_on_the_row() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    // The palette's n-th line with an empty query, as the list orders the row's actions.
    let entry = |down: usize| format!("\x10{}\r", "\x0e".repeat(down)).into_bytes();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"\x10".to_vec(),
            ),
            (
                vec![
                    "Actions · alpha",
                    "▸ Inspect repository",
                    "pair: repository i",
                    "pair: … y",
                    "Worktrees & branches …",
                    "pair: Local b",
                    "pair: lazygit g",
                    "pair: … a",
                    "pair: Filter… f",
                    "pair: repository… c",
                    "pair: all Ctrl+r",
                    "pair: Problems… none",
                    "absent: Cancel active batch",
                    "pair: keybindings ?",
                    "absent: Repository actions",
                    "absent: Selection…",
                    "absent: Remote discovery",
                    "absent: Mark visible",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Actions ·"], entry(26)),
            (
                vec!["Batch / Unregister", "pair: SUCCEEDED alpha"],
                b"\x1b".to_vec(),
            ),
            // Cloning needs the observed checkout: wait out the refresh that follows a batch.
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                entry(12),
            ),
            (
                vec!["Batch / Clone only", "pair: NO-OP alpha"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                entry(13),
            ),
            (
                vec![
                    "Batch / Clone + register",
                    "pair: SUCCEEDED alpha",
                    "pair: alpha updated",
                ],
                b"\x1b".to_vec(),
            ),
            // Removal needs the observed checkout too.
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                entry(14),
            ),
            (
                vec![
                    "Delete · alpha",
                    "[x] Checkout",
                    "[ ] Registration · explicit",
                    "no upstream",
                    "absent: Accept losing",
                    // At 80 columns the exit routes stay in the popup.
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                entry(15),
            ),
            (
                vec!["[x] Checkout", "[x] Registration · explicit"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                entry(0),
            ),
            (vec!["Inspect / alpha"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: Inspect /"], entry(1)),
            (
                vec![
                    "YANK",
                    "pair: p Path",
                    "pair: r Remote",
                    "pair: i Identity",
                    "pair: b Branch",
                    "absent: Actions ·",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: YANK"], entry(29)),
            (
                vec!["Open in browser unavailable: no URL opener found"],
                entry(2),
            ),
            (
                vec!["Worktrees / alpha", "WORKTREES", "[Worktrees]"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Worktrees /"], entry(3)),
            (
                vec!["Branches / alpha", "BRANCHES", "[Local]"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Worktrees /"], entry(4)),
            (vec!["lazygit not found on PATH"], entry(22)),
            (vec!["Marked alpha", "1 marked · 0 hidden"], entry(25)),
            (vec!["Cleared 1 mark", "absent: marked ·"], entry(5)),
            (vec!["URL or reference"], b"\x1b".to_vec()),
            (
                vec!["Add cancelled · nothing changed", "absent: Add /"],
                entry(6),
            ),
            (
                vec!["FILTER · 1 row", "absent: Actions ·"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Filter"], entry(20)),
            // Without remote discovery the palette answers, as t r and Ctrl+r stand for it.
            (
                vec!["Retry failed providers unavailable: remote is off"],
                b"\x0e\r".to_vec(),
            ),
            (
                vec!["Include archived unavailable: needs Remotes"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Actions ·"], entry(7)),
            (
                vec!["CREATE", "Create repository", "absent: Actions ·"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Create repository cancelled · nothing changed"],
                entry(8),
            ),
            (vec!["NORMAL", "absent: Actions ·"], entry(9)),
            (
                vec!["Problems unavailable: none", "Actions · alpha"],
                b"\x0e\r".to_vec(),
            ),
            (
                vec!["Keyboard / effective bindings", "Inventory"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard"], entry(11)),
        ],
        26,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_session_problems_list_every_failure_behind_exit_one() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    let root = home.join("repos");
    fs::create_dir_all(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = RestoreMode(root);
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    let mut popup = String::new();

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "Scan incomplete:",
                    "NORMAL · 1 row · 1 problem",
                    "absent: Scanning",
                ],
                b"\x10".to_vec(),
            ),
            (
                vec!["Actions · alpha", "pair: Problems… p"],
                b"problems\r".to_vec(),
            ),
            (
                vec![
                    "PROBLEMS · 1 row · 1 problem",
                    "Problems / 1",
                    "pair: scan ~/repos:",
                    "~/repos: permission denied ·",
                    "j/k scroll · Esc close",
                    "absent: q quit",
                    "absent: Quit returns 1",
                    "absent: are not problems",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row · 1 problem", "absent: Problems /"],
                vec![0x12],
            ),
            (
                vec!["refresh failed:", "NORMAL · 1 row · 2 problems"],
                b"p".to_vec(),
            ),
            (
                vec![
                    "Problems / 2",
                    "pair: scan ~/repos:",
                    "pair: refresh inventory",
                    "previous configuration kept",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        24,
        80,
        1,
        |action, _, frame| {
            if action == 2 {
                popup = frame.to_owned();
            }
            if action == 3 {
                fs::write(
                    &config,
                    "root = \"repos\"\n[inventory.keys.normal]\nquit = []\n",
                )
                .unwrap();
            }
        },
    );
    let screen = screen_text(&popup, 24, 80);
    assert_eq!(screen.split('\n').nth(23), Some(""), "{screen}");
    assert!(
        styled_screen(&popup, 24, 80)[23]
            .iter()
            .all(|(_, reversed)| *reversed),
        "the empty hint bar stays a bar:\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_keeps_drawing_while_the_opener_and_clipboard_hang() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    let tools = temp.path().join("tools");
    desktop_stubs(
        &tools,
        &[
            "open", "xdg-open", "pbcopy", "wl-copy", "xclip", "xsel", "clip",
        ],
        "exec /bin/sleep 15",
    );

    let started = Instant::now();
    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kkro".to_vec(),
            ),
            (
                vec!["Opening https://github.com/org/alpha in the browser"],
                b"j".to_vec(),
            ),
            (vec!["selected: beta"], b"y\r".to_vec()),
            (
                vec!["Copy unavailable:", "did not finish within 2 s"],
                b"k".to_vec(),
            ),
            (
                vec!["selected: alpha", "absent: Copy unavailable"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    // The clipboard gets 2 s in total, however many utilities it tries.
    assert!(started.elapsed() < Duration::from_secs(6));
}

/// The registration column of each named row on the inventory screen.
#[cfg(unix)]
fn registration_column(frame: &str, rows: u16, cols: u16, names: &[&str]) -> Vec<String> {
    let table = inventory_rows(&screen_text(frame, rows.into(), cols.into()));
    names
        .iter()
        .map(|name| {
            table
                .iter()
                .find(|row| row[0] == *name)
                .and_then(|row| row.last())
                .cloned()
                .unwrap_or_else(|| panic!("no row {name}"))
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn inventory_r_toggles_the_current_rows_registration_by_its_kind() {
    let provider = "[providers.\"github.com\"]\npreset = \"github\"\n";
    let register = ["register", "git@github.com:org/beta.git"];
    let unregister = ["unregister", "github.com/org/beta"];
    for (declarations, before, title, after, cli) in [
        ("", "unregistered", "Batch / Register", "explicit", register),
        (
            "[[repositories]]\nurl = \"git@github.com:org/beta.git\"\n",
            "explicit",
            "Batch / Unregister",
            "unregistered",
            unregister,
        ),
        (
            "[[repositories]]\nurl = \"github.com/org/*\"\n",
            "wildcard",
            "Batch / Unregister",
            "excluded",
            unregister,
        ),
        (
            "[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"beta\"]\n",
            "excluded",
            "Batch / Register",
            "wildcard",
            register,
        ),
        // The row reads explicit, so R removes the declaration and keeps the exclusion.
        (
            "[[repositories]]\nurl = \"git@github.com:org/beta.git\"\n\
             [[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"beta\"]\n",
            "explicit",
            "Batch / Unregister",
            "excluded",
            unregister,
        ),
    ] {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let root = home.join("repos");
        let config = temp.path().join("config.toml");
        let original = format!("root = \"repos\"\n{provider}{declarations}");
        fs::write(&config, &original).unwrap();
        init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
        let tree = checkout_tree(&root);
        let mut seen = Vec::new();

        run_inventory_pty_with_exit_observing(
            support::lager(&home, &config).arg("tui"),
            &[
                (
                    vec!["NORMAL · 1 row", "absent: Scanning", "selected: beta"],
                    b"R".to_vec(),
                ),
                (
                    vec![title, "pair: SUCCEEDED beta", "pair: beta updated"],
                    b"\x1b".to_vec(),
                ),
                (
                    vec!["NORMAL", "absent: Batch /", "absent: Scanning", after],
                    b"q".to_vec(),
                ),
            ],
            32,
            132,
            0,
            |action, _, frame| {
                if matches!(action, 0 | 2) {
                    seen.push((
                        registration_column(frame, 32, 132, &["beta"]).remove(0),
                        fs::read_to_string(&config).unwrap(),
                    ));
                }
            },
        );

        let expected = cli_config(&home, &original, &cli);
        assert_ne!(expected, original);
        assert_eq!(
            seen,
            [
                (before.to_owned(), original.clone()),
                (after.to_owned(), expected)
            ],
            "{before}"
        );
        assert_eq!(checkout_tree(&root), tree);
    }
}

#[cfg(unix)]
#[test]
fn inventory_r_toggles_every_marked_row_by_its_own_registration_in_one_batch() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n\
                    [[repositories]]\nurl = \"git@github.com:solo/alpha.git\"\n\
                    [[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"gamma\"]\n";
    fs::write(&config, original).unwrap();
    for (path, origin) in [
        ("solo/alpha", "git@github.com:solo/alpha.git"),
        ("org/beta", "git@github.com:org/beta.git"),
        ("org/gamma", "git@github.com:org/gamma.git"),
        ("other/delta", "git@github.com:other/delta.git"),
    ] {
        init_repo(&root.join(path), origin, true);
    }
    let tree = checkout_tree(&root);
    let names = ["alpha", "beta", "gamma", "delta"];
    let mut seen = Vec::new();

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning"],
                b"kk j j j ".to_vec(),
            ),
            (vec!["4 marked"], b"R".to_vec()),
            (
                vec![
                    "CONFIRM",
                    "Toggle registration / preview",
                    "github.com/solo/alpha · unregisters",
                    "github.com/org/beta · unregisters",
                    "github.com/org/gamma · registers",
                    "github.com/other/delta · registers",
                    "Toggle registration 4 targets",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "pair: alpha unregistered",
                    "pair: beta unregistered",
                    "pair: gamma registered",
                    "pair: delta registered",
                    "Batch done · 4 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action, _, frame| {
            if matches!(action, 0 | 4) {
                seen.push((
                    registration_column(frame, 32, 132, &names),
                    fs::read_to_string(&config).unwrap(),
                ));
            }
        },
    );

    let expected = [
        ["unregister", "github.com/org/beta"],
        ["register", "git@github.com:org/gamma.git"],
        ["register", "git@github.com:other/delta.git"],
        ["unregister", "github.com/solo/alpha"],
    ]
    .iter()
    .fold(original.to_owned(), |before, args| {
        cli_config(&home, &before, args)
    });
    assert_eq!(
        seen,
        [
            (
                vec!["explicit", "wildcard", "excluded", "unregistered"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                original.to_owned()
            ),
            (
                vec!["unregistered", "excluded", "wildcard", "explicit"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                expected
            ),
        ]
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_r_shows_in_help_and_the_palette_and_refuses_an_originless_row() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    init_repo_without_origin(&root.join("scratch/local"));
    let mut written = None;

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "selected: beta"],
                b"?".to_vec(),
            ),
            (
                vec!["Keyboard / effective bindings", "pair: R register"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Keyboard /"],
                b"\x10register /".to_vec(),
            ),
            (
                vec!["> register /█", "1 of", "pair: unregister R"],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Register", "pair: SUCCEEDED beta"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "explicit"],
                b"jR".to_vec(),
            ),
            (
                vec![
                    "selected: local",
                    "Register / unregister unavailable: no supported origin observed",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action, _, _| {
            if action == 5 {
                written = Some(fs::read_to_string(&config).unwrap());
            }
        },
    );

    let registered = cli_config(
        &home,
        original,
        &["register", "git@github.com:org/beta.git"],
    );
    assert_eq!(written.as_deref(), Some(registered.as_str()));
    assert_eq!(fs::read_to_string(&config).unwrap(), registered);
}

#[cfg(unix)]
#[test]
fn inventory_a_remapped_registration_key_registers_and_unregisters_the_current_row() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let keys = "[inventory.keys.normal]\ntoggle_registration = [\"x\"]\n";
    fs::write(&config, format!("root = \"repos\"\n{keys}")).unwrap();
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", false);
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "unregistered"],
                b"kk?".to_vec(),
            ),
            (
                vec!["Keyboard / effective bindings", "pair: x register"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"x".to_vec()),
            (
                vec![
                    "Batch / Register",
                    "pair: SUCCEEDED beta",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning", "explicit"],
                b"x".to_vec(),
            ),
            (
                vec![
                    "Batch / Unregister",
                    "pair: SUCCEEDED beta",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL",
                    "absent: Batch /",
                    "absent: Scanning",
                    "unregistered",
                ],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
    );
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        format!("root = \"repos\"\n{keys}")
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_direct_bindings_cover_marks_copy_open_and_remote_actions() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[inventory.keys.normal]\ntoggle_registration = [\"x\"]\ncopy = [\"y\"]\n\
                    open = [\"o\"]\nremote = [\"e\"]\nretry = [\"z\"]\narchives = [\"v\"]\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let tree = checkout_tree(&root);
    let tools = temp.path().join("tools");
    let opened = temp.path().join("opened");
    desktop_stubs(
        &tools,
        &["open", "xdg-open"],
        // The file appears with its content: written beside it, then moved into place.
        &format!(
            "printf '%s\\n' \"$@\" > {tmp} && /bin/mv {tmp} {}",
            shell_word(&opened),
            tmp = shell_word(&opened.with_extension("tmp"))
        ),
    );

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"kko".to_vec()),
            (
                vec!["Opening https://github.com/org/alpha in the browser"],
                b"y".to_vec(),
            ),
            // Copy opens the Yank popup alone; cancelling it returns to the table.
            (vec!["YANK", "pair: i Identity"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: YANK"], b"e".to_vec()),
            // Remote opens the Remote popup alone; retry and archives run their entries.
            (vec!["REMOTE", "Remote · alpha"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: REMOTE"], b"z".to_vec()),
            (
                vec![
                    "Retry failed providers unavailable: remote is off",
                    "absent: problem",
                ],
                b"v".to_vec(),
            ),
            (
                vec![
                    "Include archived unavailable: needs Remotes",
                    "absent: problem",
                ],
                b" ".to_vec(),
            ),
            // With a mark the direct key previews, and Cancel is the default.
            (vec!["1 marked"], b"x".to_vec()),
            (
                vec![
                    "Toggle registration / preview",
                    "alpha",
                    "Toggle registration 1 target",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Toggle registration cancelled · nothing changed",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                wait_for_file(&opened);
                assert_eq!(
                    fs::read_to_string(&opened).unwrap(),
                    "https://github.com/org/alpha\n"
                );
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

/// Issue #16 remap acceptance: in every mode the rebound key works, the default key it replaced
/// is dead, and the hints and Help show the new key. A dead key is sent together with a marker
/// key whose effect differs depending on whether the dead key acted.
#[cfg(unix)]
#[test]
fn inventory_remapped_keys_work_in_every_mode_and_their_defaults_are_dead() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n\
        [inventory.keys.normal]\ndelete = [\"x\"]\npalette = [\"M\"]\n\
        [inventory.keys.palette]\ncancel = [\"Ctrl+b\"]\n\
        [inventory.keys.search]\naccept = [\"Ctrl+a\"]\n\
        [inventory.keys.input]\naccept = [\"Ctrl+p\"]\n\
        [inventory.keys.confirmation]\ncancel = [\"n\"]\n\
        [inventory.keys.popup]\ncancel = [\"n\"]\n\
        [inventory.keys.inspection]\ncancel = [\"h\"]\n";
    fs::write(&config, original).unwrap();
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // Normal: d and Ctrl+p are dead, so ? opens Help on the normal map.
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "pair: x delete",
                    "pair: M palette",
                ],
                b"kkd\x10?".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inventory",
                    "delete … (config: delete = [\"x\"])",
                    "palette (config: palette = [\"M\"])",
                    "pair: x delete",
                    "pair: M palette",
                    "absent: Ctrl+p palette",
                    "Batch progress",
                    "cancel (config: cancel = [\"h\"])",
                    "pair: Enter/h close",
                ],
                // Inspection: q is dead, so ? closes Help instead of reopening it.
                b"q?".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"x".to_vec()),
            // Popup: q is dead, so ? opens Help on the popup map.
            (vec!["Delete · beta", "pair: n cancel"], b"q?".to_vec()),
            (
                vec!["Popup mode", "(config: cancel = [\"n\"])"],
                b"h".to_vec(),
            ),
            (vec!["Delete · beta", "absent: Keyboard /"], b"n".to_vec()),
            (vec!["Delete cancelled · nothing changed"], b"M".to_vec()),
            // Palette: q is typed, so F1 opens Help on the palette map.
            (
                vec!["Actions · beta", "pair: Ctrl+b close"],
                b"q\x1bOP".to_vec(),
            ),
            (
                vec!["Palette mode", "close (config: cancel = [\"Ctrl+b\"])"],
                b"h".to_vec(),
            ),
            (
                vec!["Actions · beta", "> q█", "absent: Keyboard /"],
                vec![2],
            ),
            // Inspection: q is dead, so y opens Yank over Inspect and closing it returns there.
            (vec!["NORMAL", "absent: Actions ·"], b"i".to_vec()),
            (vec!["Inspect / beta", "pair: h close"], b"qy".to_vec()),
            (vec!["YANK", "pair: n close"], b"n".to_vec()),
            (vec!["Inspect / beta", "absent: YANK"], b"h".to_vec()),
            // Search: Enter is dead, so a is typed into the query.
            (vec!["NORMAL", "absent: Inspect /"], b"/bet".to_vec()),
            (vec!["SEARCH ·", "pair: Ctrl+a accept"], b"\x1bOP".to_vec()),
            (
                vec![
                    "Search mode",
                    "Ctrl+a / Esc",
                    "keep the search (config: accept = [\"Ctrl+a\"])",
                ],
                b"h".to_vec(),
            ),
            (vec!["SEARCH ·", "absent: Keyboard /"], b"\ra".to_vec()),
            (vec!["SEARCH ·", "/ beta"], vec![1]),
            (vec!["NORMAL ·", "/ beta"], vec![127]),
            // Input: Enter is dead, so a is typed into the reference.
            (vec!["NORMAL ·", "absent: / beta"], b"a".to_vec()),
            (
                vec!["URL or reference", "pair: Ctrl+p preview"],
                b"\x1bOP".to_vec(),
            ),
            (
                vec![
                    "Input mode",
                    "preview the reference (config: accept = [\"Ctrl+p\"])",
                ],
                b"h".to_vec(),
            ),
            (
                vec!["URL or reference", "absent: Keyboard /"],
                b"github.com/org/gamm\ra".to_vec(),
            ),
            (
                vec!["github.com/org/gamma", "absent: to the reference"],
                vec![16],
            ),
            (vec!["to the reference", "pair: n close"], b"n".to_vec()),
            (
                vec![
                    "Add cancelled · nothing changed",
                    "absent: URL or reference",
                ],
                b"q".to_vec(),
            ),
        ],
        60,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

/// The inspection `copy` and the confirmation Space and Ctrl-Q defaults give their keys to
/// another action once the configuration moves them; confirmation quit can then sit on `q`.
#[cfg(unix)]
#[test]
fn inventory_moved_defaults_free_their_keys_and_confirmation_quit_can_sit_on_q() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n\
         [inventory.keys.inspection]\nup = [\"c\"]\ncopy = []\n\
         [inventory.keys.confirmation]\ndown = [\"Ctrl+q\"]\naccept = [\"Space\"]\n\
         quit = [\"q\"]\ncancel = [\"Esc\"]\n",
    )
    .unwrap();
    for name in ["alpha", "beta"] {
        tracked_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 2 rows", "absent: Scanning"], b"kki".to_vec()),
            // c moves up in Inspect while copy has no key.
            (vec!["Inspect /", "absent: c copy"], b"c?".to_vec()),
            (
                vec![
                    "Inspect mode",
                    "absent: Copy value /",
                    "No key in inspection mode: copy.",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Inspect /", "absent: Keyboard /"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: Inspect /"], b" R".to_vec()),
            (vec!["Toggle registration / preview"], b"?".to_vec()),
            (
                vec![
                    "Confirmation mode",
                    "Ctrl+q ↓ · k/Up/Shift+Tab ↑ move focus",
                    "pair: Space choose",
                    "? / q",
                ],
                b"\x1b".to_vec(),
            ),
            // Ctrl-Q moves focus from Cancel to the toggle and Space accepts it.
            (
                vec!["Toggle registration / preview", "absent: Keyboard /"],
                vec![17, b' '],
            ),
            (
                vec![
                    "Batch done · 1 succeeded",
                    "RESULTS · 2 rows",
                    "absent: Scanning",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 2 rows", "absent: Batch /"], b"R".to_vec()),
            // q quits from a confirmation.
            (vec!["Toggle registration / preview"], b"q".to_vec()),
        ],
        32,
        132,
    );
    let config = fs::read_to_string(&config).unwrap();
    assert!(config.contains("org/alpha"), "{config}");
    assert!(!config.contains("org/beta"), "{config}");
}

/// Help is drawn above every status line, so a third one never hides the failure notice.
#[cfg(unix)]
#[test]
fn inventory_help_keeps_the_refresh_failure_visible_above_three_status_lines() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    run_git(
        temp.path(),
        &["init", "--bare", root.join("bare.git").to_str().unwrap()],
    );

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["ignored repositories:", "absent: Scanning"],
                vec![0x12],
            ),
            (
                vec!["! Config refresh failed:", "ignored repositories:"],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "! Config refresh failed:",
                    "ignored repositories:",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"q".to_vec()),
        ],
        24,
        80,
        1,
        |action| {
            if action == 0 {
                fs::write(
                    &config,
                    "root = \"repos\"\n[inventory.keys.normal]\nremove = [\"x\"]\nclone = [\"x\"]\n",
                )
                .unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_help_scrolls_to_every_group_and_the_keyless_actions_at_80_columns() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["No repositories yet.", "Scan complete · 0 repositories"],
                b"?".to_vec(),
            ),
            (
                vec!["Inventory", "Scan complete · 0 repositories"],
                b"\x1b[6~".to_vec(),
            ),
            (
                vec![
                    "This row",
                    "pair: r remote",
                    "Scan complete · 0 repositories",
                ],
                b"\x1b[6~".to_vec(),
            ),
            (
                vec![
                    "pair: unbound Remove",
                    "Clone + register",
                    "Every popup",
                    "Scan complete · 0 repositories",
                ],
                b"\x1b[6~".to_vec(),
            ),
            (
                vec![
                    "pair: Space tick",
                    "Batch progress",
                    "pair: Esc cancel",
                    "pair: Enter/Esc/q close",
                    "absent: Inventory",
                    "absent: No default key",
                    "absent: No key in",
                    "Scan complete · 0 repositories",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"q".to_vec()),
        ],
        24,
        80,
    );
}

/// The Help board: a refresh that binds one key to two actions keeps the previous map, says so
/// on the status line and counts as a session problem.
#[cfg(unix)]
#[test]
fn inventory_invalid_binding_refresh_keeps_the_previous_map_and_is_a_session_problem() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let valid = "root = \"repos\"\n[inventory.keys.normal]\ndelete = [\"x\"]\n";
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: d delete"],
                vec![0x12],
            ),
            // The valid map is installed whole: x deletes and d is dead.
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: x delete"],
                b"kkd?".to_vec(),
            ),
            (
                vec!["Inventory", "(config: delete = [\"x\"])"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], vec![0x12]),
            (
                vec![
                    "! Config refresh failed: [inventory.keys.normal] binds x to clone and to delete · previous bindings stay active",
                    "NORMAL · 1 row · 1 problem",
                    "pair: x delete",
                ],
                b"x".to_vec(),
            ),
            (vec!["Delete · beta"], b"\x1b".to_vec()),
            (vec!["Delete cancelled", "1 problem"], b"p".to_vec()),
            (
                vec![
                    "Problems /",
                    "refresh         [inventory.keys.normal] binds x to clone and to delete",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| match action {
            0 => fs::write(&config, valid).unwrap(),
            3 => fs::write(&config, format!("{valid}clone = [\"x\"]\n")).unwrap(),
            _ => {}
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_scan_leaves_a_stat_dirty_index_untouched() {
    use std::os::unix::fs::MetadataExt;
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let checkout = root.join("org/alpha");
    init_repo(&checkout, "git@github.com:org/alpha.git", true);
    // A README whose mtime no longer matches its index entry makes a plain `git status` rewrite the index.
    fs::File::options()
        .write(true)
        .open(checkout.join("README"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    let index = checkout.join(".git/index");
    let before = fs::metadata(&index).unwrap();

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[(
            vec!["NORMAL · 1 row", "absent: Scanning", "clean"],
            b"q".to_vec(),
        )],
        24,
        100,
        0,
        |_| {},
    );

    let after = fs::metadata(&index).unwrap();
    assert_eq!(
        (after.ino(), after.mtime(), after.mtime_nsec()),
        (before.ino(), before.mtime(), before.mtime_nsec())
    );
    assert!(!checkout.join(".git/index.lock").exists());
}

#[cfg(unix)]
#[test]
fn inventory_toggles_every_marked_row_including_hidden_ones_and_reports_each_outcome() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    init_repo_without_origin(&root.join("scratch/local"));
    let tree = checkout_tree(&root);
    let mut configs = Vec::new();

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"kkjji".to_vec(),
            ),
            (
                vec!["Inspect / local", "pair: Origin No", "absent: unavailable"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Inspect /", "selected: local"],
                b"kk j j /org/beta\r".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "3 marked · 2 hidden", "selected: beta"],
                b"R".to_vec(),
            ),
            (
                vec![
                    "CONFIRM",
                    "Toggle registration / preview",
                    "absent: exact target",
                    "ELIGIBLE alpha (hidden)",
                    "~/repos/org/alpha · github.com/org/alpha · unregisters",
                    "ELIGIBLE beta",
                    "~/repos/org/beta · github.com/org/beta · registers",
                    "BLOCKED local (hidden)",
                    "~/repos/scratch/local · no identity · no supported origin observed",
                    "absent: default",
                    "Toggle registration 2 targets",
                    "absent: stay unchanged",
                    "No active operation",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: SUCCEEDED beta",
                    "pair: beta registered",
                    "pair: BLOCKED local",
                    "Batch done · 2 succeeded · 1 blocked",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"p".to_vec(),
            ),
            (
                vec![
                    "Problems / 1",
                    "batch · local",
                    "Toggle registration blocked: no supported origin observed",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if matches!(action, 4 | 5) {
                configs.push(fs::read_to_string(&config).unwrap());
            }
        },
    );

    let toggled = cli_config(
        &home,
        &cli_config(&home, original, &["unregister", "github.com/org/alpha"]),
        &["register", "git@github.com:org/beta.git"],
    );
    assert_ne!(toggled, original);
    assert_eq!(configs, [original, toggled.as_str()]);
    assert_eq!(fs::read_to_string(&config).unwrap(), toggled);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_preview_and_outcomes_name_hidden_targets_at_80_by_24() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n\n\
         [inventory.keys.normal]\ntoggle_registration = [\"x\"]\n",
    )
    .unwrap();
    for index in 1..=14 {
        let name = format!("r{index:02}");
        init_repo(
            &root.join("org").join(&name),
            &format!("git@github.com:org/{name}.git"),
            true,
        );
    }
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 14 rows", "absent: Scanning"],
                [b"k".repeat(14), b" j".repeat(14)].concat(),
            ),
            (vec!["14 marked"], b"/r01\r".to_vec()),
            (
                vec!["NORMAL · 1 row", "14 marked · 13 hidden"],
                b"x".to_vec(),
            ),
            (
                vec![
                    "Toggle registration / preview",
                    "more lines",
                    "Toggle registration 14 targets  13 hidden",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "Enter close · Esc close",
                    "r02 (hidden)",
                    "absent: r01 (hidden",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        24,
        80,
    );
    assert!(fs::read_to_string(&config).unwrap().contains("org/r14"));
}

#[cfg(unix)]
#[test]
fn inventory_cancelled_preview_changes_nothing_and_keeps_query_cursor_and_marks() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    for name in ["alpha1", "alpha2", "zeta"] {
        init_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
            true,
        );
    }
    let tree = checkout_tree(&root);
    let kept = |message: &'static str, selected: &'static str| {
        vec![
            "NORMAL",
            "absent: / preview",
            message,
            "NORMAL · 2 rows",
            "1 marked · 1 hidden",
            "/ org/alpha",
            selected,
            "absent: problem",
            "absent: Batch /",
        ]
    };

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"kkjj /org/alpha\r".to_vec(),
            ),
            (
                vec!["NORMAL · 2 rows", "1 marked · 1 hidden", "selected: alpha1"],
                b"R".to_vec(),
            ),
            (
                vec![
                    "Toggle registration / preview",
                    "absent: exact target",
                    "ELIGIBLE zeta (hidden)",
                    "~/repos/org/zeta · github.com/org/zeta · registers",
                    "Toggle registration 1 target",
                ],
                b"q".to_vec(),
            ),
            (
                kept(
                    "Toggle registration cancelled · nothing changed",
                    "selected: alpha1",
                ),
                b"kR".to_vec(),
            ),
            (
                vec!["Toggle registration / preview", "ELIGIBLE zeta (hidden)"],
                b"\r".to_vec(),
            ),
            (
                kept(
                    "Toggle registration cancelled · nothing changed",
                    "selected: alpha1",
                ),
                b"jR".to_vec(),
            ),
            (vec!["Toggle registration / preview"], b"j".to_vec()),
            (vec!["Toggle registration / preview"], b"\x1b".to_vec()),
            (
                kept(
                    "Toggle registration cancelled · nothing changed",
                    "selected: alpha2",
                ),
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_add_follows_its_boards_with_one_hint_row_over_an_empty_hint_bar() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos/org")).unwrap();
    fs::create_dir_all(temp.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(temp.path().join("elsewhere"), home.join("repos/org/link")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    for (rows, cols) in [(32, 132), (24, 80)] {
        let mut frames = Vec::new();
        run_inventory_pty_with_exit_observing(
            support::lager(&home, &config).arg("tui"),
            &[
                (vec!["NORMAL · 0 rows", "absent: Scanning"], b"a".to_vec()),
                (
                    vec![
                        "URL or reference",
                        "Enter preview · Esc close",
                        "absent: q quit",
                    ],
                    b"org/*\r".to_vec(),
                ),
                (
                    vec![
                        "Rejected: wildcards are not accepted",
                        "Enter preview · Esc close",
                        "absent: q quit",
                    ],
                    [vec![0x7f; 5], b"org/link\r".to_vec()].concat(),
                ),
                (
                    vec![
                        "to the reference",
                        "pair: checkout unreadable",
                        "j/k select · Enter choose · Esc close",
                        "absent: q quit",
                    ],
                    b"kkkkj\r".to_vec(),
                ),
                (
                    vec![
                        "Clone only unavailable: destination is unreadable",
                        "j/k select · Enter choose · Esc close",
                        "absent: q quit",
                    ],
                    b"\x1b".to_vec(),
                ),
                (
                    vec!["NORMAL", "Add cancelled · nothing changed"],
                    b"q".to_vec(),
                ),
            ],
            rows,
            cols,
            0,
            |action, _, frame| frames.push((action, frame.to_owned())),
        );
        let (rows, cols) = (rows as usize, cols as usize);
        let frame = |index: usize| {
            let (_, frame) = frames.iter().find(|(action, _)| *action == index).unwrap();
            let screen = screen_text(frame, rows, cols);
            assert_eq!(screen.split('\n').nth(rows - 1), Some(""), "{screen}");
            assert!(
                styled_screen(frame, rows, cols)[rows - 1]
                    .iter()
                    .all(|(_, reversed)| *reversed),
                "the empty hint bar stays a bar:\n{screen}"
            );
            let body = screen
                .split('\n')
                .map(|line| line.split('│').nth(1).unwrap_or_default().trim().to_owned())
                .collect::<Vec<_>>();
            (screen, body)
        };
        let (screen, body) = frame(1);
        for line in ["URL or reference", "Enter preview · Esc close"] {
            assert!(body.iter().any(|body| body == line), "{line}:\n{screen}");
        }
        for absent in [
            "Shorthand",
            "Cancel",
            "type text",
            "Preview destination",
            "Browse remote candidates",
        ] {
            assert!(!screen.contains(absent), "{absent}:\n{screen}");
        }
        assert!(screen_has_pair(&screen, "repository reference"), "{screen}");
        for index in [3, 4] {
            let (screen, body) = frame(index);
            assert!(screen_has_pair(&screen, "repository link"), "{screen}");
            for (label, hint) in [
                ("Register only", "writes the registration, no checkout"),
                ("Clone only", "~/repos/org/link · destination is unreadable"),
                (
                    "Clone + register",
                    "~/repos/org/link · destination is unreadable",
                ),
                ("Back", "to the reference"),
            ] {
                assert!(
                    body.iter()
                        .any(|body| body.starts_with(label) && body.ends_with(hint)),
                    "{label} {hint}:\n{screen}"
                );
            }
            assert!(
                body.iter()
                    .any(|body| body == "j/k select · Enter choose · Esc close"),
                "{screen}"
            );
            assert!(
                !body.iter().any(|body| body.starts_with("destination")),
                "{screen}"
            );
            for (label, value) in [
                ("identity", "github.com/org/link"),
                ("checkout", "unreadable"),
                ("hook", "none"),
            ] {
                assert!(
                    body.iter().any(|body| body.starts_with(label)
                        && body.split_whitespace().nth(1) == Some(value)),
                    "{label} {value}:\n{screen}"
                );
            }
            for absent in [
                "Reference",
                "marks",
                "never shown as missing",
                "until you choose",
            ] {
                assert!(!screen.contains(absent), "{absent}:\n{screen}");
            }
        }
        assert!(
            frame(4)
                .0
                .contains("Clone only unavailable: destination is unreadable")
        );
    }
}

#[cfg(unix)]
#[test]
fn inventory_add_rejects_wildcards_and_credentials_without_showing_them() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"a".to_vec()),
            (
                vec![
                    "ADD · 1 row",
                    "URL or reference",
                    "Enter preview · Esc close",
                    "absent: marked row",
                ],
                b"acme/*\r".to_vec(),
            ),
            (
                vec![
                    "Rejected: wildcards are not accepted",
                    "acme/*█",
                    "absent: to the reference",
                ],
                [vec![0x7f; 6], b"org/*/repo\r".to_vec()].concat(),
            ),
            (
                vec![
                    "Rejected: wildcards are not accepted",
                    "org/*/repo█",
                    "absent: acme/*",
                    "absent: to the reference",
                ],
                [
                    vec![0x7f; 10],
                    b"https://user:hunter2@github.com/org/beta.git\r".to_vec(),
                ]
                .concat(),
            ),
            (
                vec![
                    "Rejected: repository reference is malformed",
                    "absent: hunter2",
                    "absent: user:",
                    "absent: org/*/repo",
                    "absent: to the reference",
                ],
                b"org/beta?token=s3cr3t".to_vec(),
            ),
            (
                vec!["org/beta?token=s3cr3t", "absent: Rejected:"],
                b"\r".to_vec(),
            ),
            (
                vec!["Rejected:", "absent: s3cr3t", "absent: token"],
                b"git@github.com:org/beta.git#frag".to_vec(),
            ),
            (
                vec!["git@github.com:org/beta.git#frag", "absent: Rejected:"],
                b"\r".to_vec(),
            ),
            (
                vec!["Rejected:", "absent: #frag", "absent: to the reference"],
                b"https://user:secret-token-123@github.com/org/*".to_vec(),
            ),
            (
                vec![
                    "https://user:secret-token-123@github.com/org/*",
                    "absent: Rejected:",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Rejected: repository reference is malformed",
                    "absent: secret-token-123",
                    "absent: user",
                    "absent: to the reference",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL",
                    "Add cancelled · nothing changed",
                    "absent: Add /",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_cancelled_add_changes_nothing_and_keeps_query_cursor_and_marks() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    for name in ["alpha1", "alpha2", "zeta"] {
        init_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
            true,
        );
    }
    let tree = checkout_tree(&root);
    let kept = vec![
        "NORMAL · 2 rows",
        "Add cancelled · nothing changed",
        "absent: Add repository",
        "1 marked · 1 hidden",
        "/ org/alpha",
        "selected: alpha1",
        "absent: problem",
        "absent: Batch /",
    ];

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"kkjj /org/alpha\r".to_vec(),
            ),
            (
                vec!["NORMAL · 2 rows", "1 marked · 1 hidden", "selected: alpha1"],
                b"a".to_vec(),
            ),
            (
                vec!["URL or reference", "absent: target of Add"],
                b"qam/new\r".to_vec(),
            ),
            (
                vec![
                    "to the reference",
                    "absent: Reference",
                    "pair: identity github.com/qam/new",
                    "~/repos/qam/new",
                    "pair: checkout missing",
                    "pair: registration unregistered",
                    "pair: hook none",
                    "absent: unaffected",
                    "Register only",
                    "Clone only",
                    "Clone + register",
                    "to the reference",
                    "j/k select · Enter choose · Esc close",
                ],
                b"kkkkjjj\r".to_vec(),
            ),
            (
                vec!["URL or reference", "qam/new", "absent: to the reference"],
                b"\x1b".to_vec(),
            ),
            (kept.clone(), b"a".to_vec()),
            (
                vec!["URL or reference", "absent: qam/new"],
                b"x/y\r".to_vec(),
            ),
            (
                vec!["to the reference", "pair: identity github.com/x/y"],
                b"q".to_vec(),
            ),
            (kept, b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_add_never_offers_an_unknown_destination_as_missing() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(root.join("org/plain")).unwrap();
    fs::write(root.join("org/plain/notes"), "kept\n").unwrap();
    fs::create_dir_all(temp.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(temp.path().join("elsewhere"), root.join("org/link")).unwrap();
    init_repo(
        &root.join("org/other"),
        "git@github.com:org/elsewhere.git",
        true,
    );
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let tree = checkout_tree(&root);
    let mut actions = vec![(vec!["NORMAL · 2 rows", "absent: Scanning"], b"a".to_vec())];
    for (reference, checkout, clone_only, clone_register) in [
        (
            "org/plain",
            "pair: checkout unknown",
            "Clone only unavailable: the destination exists and holds no observed checkout",
            "Clone + register unavailable: the destination exists and holds no observed checkout",
        ),
        (
            "org/link",
            "pair: checkout unreadable",
            "Clone only unavailable: destination is unreadable",
            "Clone + register unavailable: destination is unreadable",
        ),
        (
            "org/other",
            "pair: checkout conflict",
            "Clone only unavailable: destination conflicts with repository",
            "Clone + register unavailable: destination conflicts with repository",
        ),
        // The controls: both clone choices are offered here, so they are not pressed.
        ("org/alpha", "pair: checkout cloned", "", ""),
        ("org/fresh", "pair: checkout missing", "", ""),
    ] {
        actions.push((
            vec!["URL or reference"],
            format!("{reference}\r").into_bytes(),
        ));
        if clone_only.is_empty() {
            actions.push((
                vec![
                    "to the reference",
                    checkout,
                    "absent: destination conflicts",
                    "absent: destination is unreadable",
                    "absent: holds no observed checkout",
                ],
                b"\x1b".to_vec(),
            ));
        } else {
            actions.extend([
                (vec!["to the reference", checkout], b"kkkkj\r".to_vec()),
                (vec!["to the reference", clone_only], b"j\r".to_vec()),
                (vec!["to the reference", clone_register], b"\x1b".to_vec()),
            ]);
        }
        actions.push((
            vec!["NORMAL", "Add cancelled · nothing changed"],
            b"a".to_vec(),
        ));
    }
    actions.pop();
    actions.push((
        vec![
            "NORMAL",
            "Add cancelled · nothing changed",
            "absent: problem",
        ],
        b"q".to_vec(),
    ));
    run_inventory_pty_actions(support::lager(&home, &config).arg("tui"), &actions, 32, 132);
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_add_stays_usable_while_a_probe_is_pending_and_keeps_its_state_unknown() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/arrives"),
        "git@github.com:org/arrives.git",
        true,
    );
    let tree = checkout_tree(&root);
    let tools = temp.path().join("delayed-tools");
    fs::create_dir_all(&tools).unwrap();
    let wrapper = tools.join("git");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n/bin/sleep 6\nexec {} \"$@\"\n",
            shell_word(support::real_tool("git").as_path())
        ),
    )
    .unwrap();
    support::make_stub(&wrapper).unwrap();

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["Scanning local repositories", "arrives", "pending"],
                b"a".to_vec(),
            ),
            (vec!["URL or reference"], b"org/arrives\r".to_vec()),
            (
                vec![
                    "to the reference",
                    "pair: checkout unknown",
                    "pending",
                    "checkout state is unknown until it is observed",
                ],
                b"kkkkj\r".to_vec(),
            ),
            (
                vec![
                    "Clone only unavailable: checkout state is unknown until it is observed",
                    "pending",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Add cancelled · nothing changed", "pending"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_add_registers_a_typed_reference_through_the_batch_and_keeps_marks() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let tree = checkout_tree(&root);
    let reference = "https://github.com/org/beta.git";

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"kk a".to_vec()),
            (
                vec!["URL or reference", "absent: target of Add"],
                format!("{reference}\r").into_bytes(),
            ),
            (
                vec![
                    "to the reference",
                    "pair: identity github.com/org/beta",
                    "pair: checkout missing",
                    "pair: registration unregistered",
                    "absent: configuration only",
                ],
                b"kkkk\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Register",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED github.com/org/beta",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 2 rows",
                    "absent: Batch /",
                    "absent: Add /",
                    "1 marked · 0 hidden",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                assert_eq!(fs::read_to_string(&config).unwrap(), original);
            }
        },
    );
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(&home, original, &["register", reference])
    );
    assert_eq!(checkout_tree(&root), tree);
}

/// A Git wrapper that asks for a line on the terminal before every clone, records the answer,
/// then runs the real Git. The reset after the prompt ends a frame for the PTY reader.
#[cfg(unix)]
fn prompting_git(tools: &std::path::Path, answers: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nif [ \"$1\" = clone ]; then\n  printf 'Passphrase for %s: \\033[0m' \"$(basename \"$2\")\" > /dev/tty\n  IFS= read -r answer < /dev/tty\n  printf '%s\\n' \"$answer\" >> {}\nfi\nexec {} \"$@\"\n",
            shell_word(answers),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
}

/// A local repository with one commit and the `file://` reference that clones it.
#[cfg(unix)]
fn clone_source(directory: &std::path::Path, name: &str) -> String {
    let source = directory.join("remotes").join(name);
    init_repo(&source, "git@github.com:org/unused.git", true);
    format!("file://{}", source.display())
}

#[cfg(unix)]
fn cooked(terminal: &fs::File) -> bool {
    use rustix_openpty::rustix::termios::LocalModes;
    rustix_openpty::rustix::termios::tcgetattr(terminal)
        .unwrap()
        .local_modes
        .contains(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG)
}

/// The last thing the session did to the screen: it left the alternate screen and showed the
/// cursor.
#[cfg(unix)]
fn assert_screen_left(transcript: &str) {
    let last = |sequence: &str| transcript.rfind(sequence);
    assert!(
        last("\x1b[?1049l") > last("\x1b[?1049h"),
        "alternate screen was not left:\n{transcript}"
    );
    assert!(
        last("\x1b[?25h") > last("\x1b[?25l"),
        "cursor was not shown:\n{transcript}"
    );
}

const HANDOFF_NOTICE: &str =
    "lager: Git owns this terminal until it returns. Ctrl-C interrupts the batch and exits 130.";

#[cfg(unix)]
#[test]
fn inventory_clone_register_hands_the_terminal_to_git_and_returns_with_the_new_state() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(&root).unwrap();
    prompting_git(&tools, &answers);
    let reference = clone_source(temp.path(), "beta");
    let mut modes = Vec::new();

    let transcript = run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 0 rows", "absent: Scanning"], b"a".to_vec()),
            (
                vec!["URL or reference"],
                format!("{reference}\r").into_bytes(),
            ),
            (
                vec![
                    "to the reference",
                    "~/repos/beta",
                    "pair: checkout missing",
                    "pair: registration unregistered",
                ],
                // Typed ahead of the handoff: it must not answer Git's prompt.
                b"kkkkjj\rleak\r".to_vec(),
            ),
            // The stub reads one line. The `q` it leaves unread must not act on the inventory.
            (vec!["Passphrase for beta:"], b"quit q a\rq".to_vec()),
            (
                vec![
                    "Batch / Clone + register",
                    "Enter close · Esc close",
                    "SUCCEEDED",
                    "pair: cloned updated",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            // Had `q` closed the popup, this Esc would have quit and the palette would never open.
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Batch /",
                    "absent: Scanning",
                    "pair: clean explicit",
                    "absent: problem",
                ],
                b"\x10".to_vec(),
            ),
            (vec!["Actions ·"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Actions ·"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, terminal, _| {
            if matches!(action, 2..=4) {
                modes.push(cooked(terminal));
            }
            if action == 3 {
                assert_eq!(fs::read_to_string(&config).unwrap(), original);
            }
        },
    );

    assert_eq!(modes, [false, true, false], "{transcript}");
    assert_eq!(fs::read_to_string(&answers).unwrap(), "quit q a\n");
    assert!(root.join("beta/.git").is_dir());
    let other = temp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(&other, original, &["add", &reference, "--register"])
    );
    let handoff = transcript.find("lager: clone 1 of 1 · ").unwrap();
    let prompt = transcript.find("Passphrase for beta:").unwrap();
    let left = transcript[..handoff].rfind("\x1b[?1049l").unwrap();
    assert!(
        transcript[..handoff].rfind("\x1b[?25h") > transcript[..handoff].rfind("\x1b[?25l"),
        "{transcript}"
    );
    assert!(transcript[handoff..prompt].contains(HANDOFF_NOTICE));
    assert!(transcript[handoff..prompt].contains("~/repos/beta"));
    assert!(!transcript[left..prompt].contains("\x1b[?1049h"));
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 2);
    assert_eq!(transcript.matches("\x1b[?1049l").count(), 2);
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_clone_only_from_the_palette_runs_the_hook_on_the_terminal_and_keeps_config() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    fs::create_dir_all(&root).unwrap();
    prompting_git(&tools, &answers);
    let reference = clone_source(temp.path(), "alpha");
    let hook = "printf 'hook ready: \\033[0m'; IFS= read -r line; printf '%s' \"$line\" > \"$HOME/hook-answer\"";
    let original =
        format!("root = \"repos\"\n[[repositories]]\nurl = {reference:?}\npost_clone = {hook:?}\n");
    fs::write(&config, &original).unwrap();

    let transcript = run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "missing"],
                b"kk\x10clone only".to_vec(),
            ),
            (vec!["Actions · alpha", "▸ Clone only"], b"\r".to_vec()),
            // The second line is typed during the clone; it must not answer the hook.
            (
                vec!["Passphrase for alpha:"],
                b"git says q\rhook-leak\r".to_vec(),
            ),
            (vec!["hook ready:"], b"hook says j\r".to_vec()),
            (
                vec![
                    "Batch / Clone only",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: alpha cloned",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Batch /",
                    "absent: Scanning",
                    "pair: clean explicit",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );

    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(fs::read_to_string(&answers).unwrap(), "git says q\n");
    assert_eq!(
        fs::read_to_string(home.join("hook-answer")).unwrap(),
        "hook says j"
    );
    assert!(root.join("alpha/.git").is_dir());
    assert!(transcript.contains("lager: clone 1 of 1 · "));
    assert!(transcript.contains(HANDOFF_NOTICE));
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 2);
    assert_screen_left(&transcript);
}

/// A provider catalog of two repositories that exist only remotely, each cloneable from a local
/// bare repository through `insteadOf`.
#[cfg(unix)]
fn remote_only_clone_fixture(
    temp: &std::path::Path,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let home = temp.join("home");
    let config = temp.join("config.toml");
    let tools = temp.join("tools");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::create_dir_all(&tools).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n\n[providers.\"github.com\"]\npreset = \"github\"\n",
    )
    .unwrap();
    for name in ["yak", "zebra"] {
        let source = clone_source(temp, name);
        let bare = temp.join("remotes/me").join(format!("{name}.git"));
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        let source = source.strip_prefix("file://").unwrap();
        let status = Command::new(support::real_tool("git"))
            .args(["clone", "--bare", "--quiet", source])
            .arg(&bare)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let node = |name: &str| {
        format!(
            r#"{{"name":"{name}","isArchived":false,"sshUrl":"git@github.com:me/{name}.git","owner":{{"login":"me"}}}}"#
        )
    };
    fs::write(
        temp.join("viewer.json"),
        format!(
            r#"[{{"data":{{"viewer":{{"repositories":{{"nodes":[{},{}],"pageInfo":{{"hasNextPage":false,"endCursor":null}}}}}}}}}}]"#,
            node("yak"),
            node("zebra")
        ),
    )
    .unwrap();
    fs::write(
        tools.join("gh"),
        format!(
            "#!/bin/sh\nexec cat {}\n",
            shell_word(&temp.join("viewer.json"))
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("gh")).unwrap();
    let git_config = temp.join("gitconfig");
    fs::write(
        &git_config,
        format!(
            "[url \"file://{}/\"]\n    insteadOf = git@github.com:\n",
            temp.join("remotes").display()
        ),
    )
    .unwrap();
    (home, config, tools, git_config)
}

#[cfg(unix)]
#[test]
fn inventory_clone_only_clones_a_remote_only_row_and_leaves_the_config_alone() {
    let temp = temp_dir();
    let (home, config, tools, git_config) = remote_only_clone_fixture(temp.path());
    let original = fs::read_to_string(&config).unwrap();

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools))
            .env("GIT_CONFIG_GLOBAL", &git_config)
            .args(["tui", "--remote"]),
        &[
            (
                vec!["github.com: ready, 2 candidates", "remote only"],
                b"jj\x10clone only".to_vec(),
            ),
            (vec!["Actions · zebra", "▸ Clone only"], b"\r".to_vec()),
            (
                vec!["Batch / Clone only", "Batch done · 1 succeeded"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·"], b"q".to_vec()),
        ],
        32,
        132,
    );

    assert!(home.join("repos/me/zebra/.git").is_dir());
    assert!(!home.join("repos/me/yak").exists());
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn inventory_clone_register_clones_a_remote_only_row_and_registers_it() {
    let temp = temp_dir();
    let (home, config, tools, git_config) = remote_only_clone_fixture(temp.path());

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools))
            .env("GIT_CONFIG_GLOBAL", &git_config)
            .args(["tui", "--remote"]),
        &[
            (
                vec!["github.com: ready, 2 candidates", "remote only"],
                b"jj\x10clone + register".to_vec(),
            ),
            (
                vec!["Actions · zebra", "▸ Clone + register"],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Clone + register", "Batch done · 1 succeeded"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·"], b"q".to_vec()),
        ],
        32,
        132,
    );

    assert!(home.join("repos/me/zebra/.git").is_dir());
    assert!(!home.join("repos/me/yak").exists());
    let saved = fs::read_to_string(&config).unwrap();
    assert!(
        saved.contains("url = \"git@github.com:me/zebra.git\""),
        "{saved}"
    );
    assert!(!saved.contains("yak"), "{saved}");
}

#[cfg(unix)]
#[test]
fn inventory_clone_batch_reports_each_target_and_continues_past_a_failed_and_a_stale_one() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    fs::create_dir_all(&root).unwrap();
    prompting_git(&tools, &answers);
    let mut original = "root = \"repos\"\n".to_owned();
    for name in ["alpha", "delta", "gamma"] {
        let reference = clone_source(temp.path(), name);
        original.push_str(&format!("[[repositories]]\nurl = {reference:?}\n"));
    }
    let broken = format!("file://{}", temp.path().join("remotes/broken").display());
    original.push_str(&format!("[[repositories]]\nurl = {broken:?}\n"));
    fs::write(&config, &original).unwrap();
    let mut modes = Vec::new();

    let transcript = run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning"],
                b"kkk j j j ".to_vec(),
            ),
            (vec!["4 marked · 0 hidden"], b"\x10clone only\r".to_vec()),
            (
                vec![
                    "CONFIRM",
                    "Clone only / preview",
                    "ELIGIBLE alpha",
                    "ELIGIBLE broken",
                    "ELIGIBLE delta",
                    "ELIGIBLE gamma",
                    "~/repos/delta",
                    "absent: default",
                    "Clone only 4 targets",
                    "No active operation",
                ],
                b"j\r".to_vec(),
            ),
            // `extra` stays unread in the terminal's line buffer; it must not join the next answer.
            (vec!["Passphrase for alpha:"], b"a1\rextra".to_vec()),
            (vec!["Passphrase for broken:"], b"b2\r".to_vec()),
            // A line typed before the failure is reported must not dismiss the wait.
            (vec!["Passphrase for gamma:"], b"g3\rskip\r".to_vec()),
            (vec!["Enter returns to the inventory."], b"\r".to_vec()),
            (
                vec![
                    "Batch / Clone only",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: alpha cloned",
                    "pair: FAILED broken",
                    "git exited with status 128",
                    "pair: BLOCKED delta",
                    "stale: destination is no longer missing after",
                    "pair: SUCCEEDED gamma",
                    "Batch done · 2 succeeded · 1 failed · 1 blocked",
                    "· 2 problems",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 4 rows", "absent: Batch /", "absent: Scanning"],
                b"p".to_vec(),
            ),
            (
                vec![
                    "Problems / 2",
                    "batch · broken",
                    "Clone only failed: git exited with status 128",
                    "batch · delta",
                    "Clone only blocked: stale: destination is no longer missing after",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action, terminal, frame| {
            if action == 2 {
                fs::create_dir_all(root.join("delta")).unwrap();
            }
            if matches!(action, 4 | 6 | 7) {
                modes.push(cooked(terminal));
            }
            if action == 6 {
                // Git's own error is still on the normal screen and the inventory has not
                // come back over it.
                let shown = &frame[frame.rfind("\x1b[?1049l").unwrap()..];
                assert!(!shown.contains("\x1b[?1049h"), "{frame}");
                assert!(shown.contains("fatal:"), "{frame}");
                assert!(
                    shown.contains("lager: failed · broken · git exited with status 128"),
                    "{frame}"
                );
            }
        },
    );

    assert_eq!(modes, [true, true, false], "{transcript}");
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 2);
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(fs::read_to_string(&answers).unwrap(), "a1\nb2\ng3\n");
    assert!(root.join("alpha/.git").is_dir());
    assert!(root.join("gamma/.git").is_dir());
    assert!(!root.join("broken").exists());
    assert_eq!(fs::read_dir(root.join("delta")).unwrap().count(), 0);
    assert!(transcript.contains("lager: clone 1 of 4 · "));
    assert!(transcript.contains("lager: clone 2 of 4 · "));
    assert!(!transcript.contains("lager: clone 3 of 4 · "));
    assert!(transcript.contains("lager: clone 4 of 4 · "));
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_clone_handoff_exits_130_and_keeps_the_earlier_clone() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(root.join("misc")).unwrap();
    prompting_git(&tools, &answers);
    let alpha = clone_source(temp.path(), "alpha");
    let beta = clone_source(temp.path(), "beta");
    run_git(&root, &["clone", "-q", &alpha, "misc/one"]);
    run_git(&root, &["clone", "-q", &beta, "misc/two"]);
    let tree = checkout_tree(&root.join("misc"));
    let mut modes = Vec::new();

    let transcript = run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "absent: pending"],
                b"kk j ".to_vec(),
            ),
            (
                vec!["2 marked · 0 hidden"],
                b"\x10clone + register\r".to_vec(),
            ),
            (
                vec![
                    "Clone + register / preview",
                    "ELIGIBLE alpha",
                    "found at ~/repos/misc/one · clones at ~/repos/alpha",
                    "ELIGIBLE beta",
                    "found at ~/repos/misc/two · clones at ~/repos/beta",
                    "Clone + register 2 targets",
                ],
                b"j\r".to_vec(),
            ),
            (vec!["Passphrase for alpha:"], b"first\r".to_vec()),
            (vec!["Passphrase for beta:"], vec![3]),
        ],
        32,
        132,
        130,
        |action, terminal, _| {
            if matches!(action, 2 | 4) {
                modes.push(cooked(terminal));
            }
        },
    );

    assert_eq!(modes, [false, true], "{transcript}");
    assert_eq!(
        transcript
            .matches("lager: batch interrupted; completed changes remain")
            .count(),
        1
    );
    assert_eq!(fs::read_to_string(&answers).unwrap(), "first\n");
    assert!(root.join("alpha/.git").is_dir());
    assert!(!root.join("beta").exists());
    assert_eq!(checkout_tree(&root.join("misc")), tree);
    let other = temp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(&other, original, &["add", &alpha, "--register"])
    );
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 1);
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_clone_register_on_a_matching_checkout_registers_without_cloning() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    let tree = checkout_tree(&root);

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "absent: pending"],
                b"aorg/alpha\r".to_vec(),
            ),
            (
                vec![
                    "to the reference",
                    "pair: checkout cloned",
                    "pair: registration unregistered",
                ],
                b"kkkkjj\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Clone + register",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED github.com/org/alpha",
                    "pair: github.com/org/alpha updated",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Batch /",
                    "pair: clean explicit",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );

    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(&home, original, &["add", "org/alpha", "--register"])
    );
    assert_ne!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 1);
}

#[cfg(unix)]
#[test]
fn inventory_add_blocks_a_clone_whose_destination_appeared_after_the_preview() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(&root).unwrap();
    prompting_git(&tools, &answers);
    let reference = clone_source(temp.path(), "late");

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 0 rows", "absent: Scanning"], b"a".to_vec()),
            (
                vec!["URL or reference"],
                format!("{reference}\r").into_bytes(),
            ),
            (
                vec!["to the reference", "pair: checkout missing"],
                b"kkkkjj\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Clone + register",
                    "Enter close · Esc close",
                    "BLOCKED",
                    // The reason wraps or moves below its row, depending on the URL's width.
                    "stale: destination",
                    "preview",
                    "Batch done · 1 blocked",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if action == 2 {
                fs::create_dir_all(root.join("late")).unwrap();
            }
        },
    );

    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!answers.exists());
    assert_eq!(fs::read_dir(root.join("late")).unwrap().count(), 0);
}

/// A Git wrapper that clones every URL from the local repository of the same name and then
/// records the requested URL as the origin, so hosted references never leave the machine.
#[cfg(unix)]
fn redirecting_git(tools: &std::path::Path, directory: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    let git = shell_word(&support::real_tool("git"));
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nif [ \"$1\" = clone ]; then\n  {git} clone -q \"file://\"{}\"/$(basename \"$2\" .git)\" . || exit\n  exec {git} remote set-url origin \"$2\"\nfi\nexec {git} \"$@\"\n",
            shell_word(&directory.join("remotes")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_failed_hook_keeps_the_clone_skips_registration_and_lets_the_next_target_run() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    fs::create_dir_all(&root).unwrap();
    redirecting_git(&tools, temp.path());
    clone_source(temp.path(), "alpha");
    clone_source(temp.path(), "beta");
    // Registering alpha would lift its exclusion; a failed hook must leave it in place.
    let original = "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"alpha\"]\n[[repositories]]\nurl = \"git@github.com:org/alpha.git\"\npost_clone = \"echo hook broke >&2; exit 3\"\n[[repositories]]\nurl = \"git@github.com:org/beta.git\"\n";
    fs::write(&config, original).unwrap();
    let mut modes = Vec::new();

    let transcript = run_inventory_pty_with_exit_observing(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kk j ".to_vec(),
            ),
            (
                vec!["2 marked · 0 hidden"],
                b"\x10clone + register\r".to_vec(),
            ),
            (
                vec![
                    "Clone + register / preview",
                    "ELIGIBLE alpha",
                    "ELIGIBLE beta",
                    "Clone + register 2 targets",
                ],
                b"j\r".to_vec(),
            ),
            (vec!["Enter returns to the inventory."], b"\r".to_vec()),
            (
                vec![
                    "Batch / Clone + register",
                    "Enter close · Esc close",
                    "pair: FAILED alpha",
                    "pair: alpha cloned",
                    "hook exited with status 3",
                    "pair: SUCCEEDED beta",
                    "pair: beta cloned",
                    "Batch done · 1 succeeded · 1 failed",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 2 rows", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action, terminal, frame| {
            if matches!(action, 3 | 4) {
                modes.push(cooked(terminal));
            }
            if action == 3 {
                let shown = &frame[frame.rfind("\x1b[?1049l").unwrap()..];
                assert!(!shown.contains("\x1b[?1049h"), "{frame}");
                assert!(shown.contains("hook broke"), "{frame}");
                assert!(
                    shown.contains("lager: failed · alpha · hook exited with status 3"),
                    "{frame}"
                );
                assert!(
                    shown.contains("lager: clone 2 of 2 · github.com/org/beta → ~/repos/org/beta")
                );
            }
        },
    );

    assert_eq!(modes, [true, false], "{transcript}");
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(root.join("org/alpha/.git").is_dir());
    assert!(root.join("org/beta/.git").is_dir());
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_hook_exits_130_and_keeps_the_clone() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let answers = temp.path().join("answers");
    fs::create_dir_all(&root).unwrap();
    prompting_git(&tools, &answers);
    let reference = clone_source(temp.path(), "alpha");
    let hook = "printf 'hook ready: \\033[0m'; IFS= read -r line; touch \"$HOME/hook-finished\"";
    let original =
        format!("root = \"repos\"\n[[repositories]]\nurl = {reference:?}\npost_clone = {hook:?}\n");
    fs::write(&config, &original).unwrap();

    let transcript = run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "missing"],
                b"kk\x10clone only".to_vec(),
            ),
            (vec!["Actions · alpha", "▸ Clone only"], b"\r".to_vec()),
            (vec!["Passphrase for alpha:"], b"open\r".to_vec()),
            (vec!["hook ready:"], vec![3]),
        ],
        32,
        132,
        130,
        |_| {},
    );

    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(root.join("alpha/.git").is_dir());
    assert!(!home.join("hook-finished").exists());
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 1);
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_while_a_failed_clone_waits_for_enter_exits_130() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    let broken = format!("file://{}", temp.path().join("remotes/broken").display());
    let original = format!("root = \"repos\"\n[[repositories]]\nurl = {broken:?}\n");
    fs::write(&config, &original).unwrap();

    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "missing"],
                b"kk\x10clone only".to_vec(),
            ),
            (vec!["Actions · broken", "▸ Clone only"], b"\r".to_vec()),
            (vec!["Enter returns to the inventory."], vec![3]),
        ],
        32,
        132,
        130,
        |_| {},
    );

    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("broken").exists());
    assert!(transcript.contains("lager: failed · broken · git exited with status 128"));
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 1);
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_stale_clone_outcome_ignores_keys_typed_before_it_is_drawn() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(&root).unwrap();
    let reference = clone_source(temp.path(), "late");

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 0 rows", "absent: Scanning"], b"a".to_vec()),
            (
                vec!["URL or reference"],
                format!("{reference}\r").into_bytes(),
            ),
            // The target is stale, so no child starts and the inventory shows the outcome; an
            // Enter typed before it is on screen never closes it.
            (
                vec!["to the reference", "pair: checkout missing"],
                b"kkkkjj\r\r".to_vec(),
            ),
            (
                vec!["Batch /", "Enter close · Esc close", "· 1 problem"],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "· 1 problem"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 2 {
                fs::create_dir_all(root.join("late")).unwrap();
            }
        },
    );

    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(fs::read_dir(root.join("late")).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn inventory_rechecks_each_target_before_its_write_and_blocks_a_vanished_one_as_stale() {
    recheck_blocks_a_vanished_checkout(false);
}

/// An exported repository with beta's origin must neither stand in for the deleted beta nor
/// make alpha read as changed.
#[cfg(unix)]
#[test]
fn inventory_recheck_ignores_an_exported_git_dir_and_work_tree() {
    recheck_blocks_a_vanished_checkout(true);
}

#[cfg(unix)]
fn recheck_blocks_a_vanished_checkout(exported_git: bool) {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    let mut command = support::lager(&home, &config);
    if exported_git {
        let decoy = temp.path().join("decoy");
        init_repo(&decoy, "git@github.com:org/beta.git", true);
        command
            .env("GIT_DIR", decoy.join(".git"))
            .env("GIT_WORK_TREE", &decoy);
    }

    run_inventory_pty_with_exit(
        command.arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kk j R".to_vec(),
            ),
            (
                vec![
                    "Toggle registration / preview",
                    "ELIGIBLE alpha",
                    "ELIGIBLE beta",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: BLOCKED beta",
                    "stale: checkout is gone",
                    "Batch done · 1 succeeded · 1 blocked",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if action == 1 {
                // Only the repository goes when Git is exported, so the directory still answers.
                let beta = root.join("org/beta");
                fs::remove_dir_all(if exported_git {
                    beta.join(".git")
                } else {
                    beta
                })
                .unwrap();
            }
        },
    );
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(
            &home,
            original,
            &["register", "git@github.com:org/alpha.git"]
        )
    );
}

#[cfg(unix)]
#[test]
fn inventory_blocks_a_previewed_target_whose_registration_changed_before_its_write() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    for name in ["alpha", "zeta"] {
        init_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
            true,
        );
    }
    let tree = checkout_tree(&root);
    let zeta = ["register", "git@github.com:org/zeta.git"];

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kk j R".to_vec(),
            ),
            (
                vec![
                    "Toggle registration / preview",
                    "ELIGIBLE alpha",
                    "ELIGIBLE zeta",
                    "~/repos/org/zeta · github.com/org/zeta · registers",
                    "Toggle registration 2 targets",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: BLOCKED zeta",
                    "stale: registration changed after preview",
                    "Batch done · 1 succeeded · 1 blocked",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if action == 1 {
                let result = support::lager(&home, &config).args(zeta).output().unwrap();
                assert!(result.status.success(), "{result:?}");
            }
        },
    );
    let registered = cli_config(&home, original, &zeta);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(&home, &registered, &["unregister", "github.com/org/alpha"])
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_long_preview_scrolls_its_targets_while_the_choices_stay_in_view() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    for index in 0..12 {
        init_repo(
            &root.join(format!("org/r{index:02}")),
            &format!("git@github.com:org/r{index:02}.git"),
            true,
        );
    }
    let tree = checkout_tree(&root);
    let choices = ["Cancel", "Toggle registration 12 targets"];

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 12 rows", "absent: Scanning"],
                [b"k".repeat(12), b" j".repeat(12)].concat(),
            ),
            (vec!["12 marked · 0 hidden"], b"R".to_vec()),
            (
                [
                    &[
                        "Toggle registration / preview",
                        "ELIGIBLE r00",
                        "absent: ELIGIBLE r11",
                        "PageUp/PageDown scroll",
                    ][..],
                    &choices,
                ]
                .concat(),
                b"\x1b[6~".repeat(4),
            ),
            (
                [&["ELIGIBLE r11", "absent: ELIGIBLE r00"][..], &choices].concat(),
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Toggle registration",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED r11",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        24,
        80,
    );
    assert_eq!(
        fs::read_to_string(&config)
            .unwrap()
            .matches("[[repositories]]")
            .count(),
        12
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_failed_registration_write_is_one_problem_per_identity_and_keeps_columns() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let directory = temp.path().join("etc");
    let config = directory.join("config.toml");
    fs::create_dir_all(&directory).unwrap();
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    init_repo(
        &root.join("archive/beta"),
        "git@github.com:org/beta.git",
        true,
    );
    init_repo(&root.join("org/beta"), "git@github.com:org/beta.git", true);
    let tree = checkout_tree(&root);
    // The lock lives in the test cache beside the config; only the config's own directory is read-only.
    fs::create_dir_all(directory.join("lager-test-cache")).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();
    let mut frames = Vec::new();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_inventory_pty_with_exit_observing(
            support::lager(&home, &config).arg("tui"),
            &[
                (
                    vec!["NORMAL · 2 rows", "absent: Scanning"],
                    b"kk j ".to_vec(),
                ),
                (vec!["2 marked · 0 hidden"], b"R".to_vec()),
                (
                    vec!["Toggle registration / preview", "ELIGIBLE beta (copy)"],
                    b"j\r".to_vec(),
                ),
                (
                    vec![
                        "Batch / Toggle registration",
                        "Enter close · Esc close",
                        "pair: FAILED beta",
                        "write failed",
                        "could not write config",
                        "shared with beta",
                        "Batch done · 2 failed",
                        "· 1 problem",
                    ],
                    b"\x1b".to_vec(),
                ),
                (
                    vec!["NORMAL", "absent: Batch /", "· 1 problem"],
                    b"q".to_vec(),
                ),
            ],
            32,
            132,
            1,
            |action, _, frame| {
                if action == 3 {
                    frames.push(frame.to_owned());
                }
            },
        );
    }));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }

    let [frame] = frames.as_slice() else {
        panic!("expected one outcomes frame");
    };
    let screen = screen_text(frame, 32, 132);
    let lines = screen
        .lines()
        .map(|line| line.chars().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let header = lines
        .iter()
        .position(|line| String::from_iter(line).contains("outcome  "))
        .expect("outcome header");
    let header_text = String::from_iter(&lines[header]);
    let outcome = header_text.find("outcome").unwrap();
    let reason = header_text[..header_text.find("reason").unwrap()]
        .chars()
        .count();
    let outcome = header_text[..outcome].chars().count();
    // The outcome rows end at the popup's hint row.
    let rows = lines[header + 1..]
        .iter()
        .take_while(|line| !String::from_iter(line.iter()).contains("Esc close"))
        .take_while(|line| {
            line.get(outcome..reason)
                .is_some_and(|cells| cells.iter().any(|c| *c != ' '))
                || line.get(reason).is_some_and(|c| *c != ' ')
        })
        .collect::<Vec<_>>();
    assert!(rows.len() > 2, "the long reason wraps:\n{screen}");
    let copy = rows
        .iter()
        .position(|line| String::from_iter(line.iter()).contains("beta (copy)"))
        .expect("the shared row");
    let copy_reason = rows[copy..]
        .iter()
        .enumerate()
        .take_while(|(offset, line)| {
            *offset == 0 || line[outcome..reason].iter().all(|c| *c == ' ')
        })
        .flat_map(|(_, line)| {
            line[reason..]
                .iter()
                .filter(|c| !c.is_whitespace() && **c != '│')
        })
        .collect::<String>();
    for part in ["couldnotwriteconfig", "sharedwithbeta"] {
        assert!(
            copy_reason.contains(part),
            "{part} missing from the shared row:\n{screen}"
        );
    }
    for line in rows {
        let cells = String::from_iter(&line[outcome..reason]);
        assert!(
            cells.trim().is_empty() || cells.starts_with("FAILED"),
            "reason left its column:\n{screen}"
        );
    }
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

/// A fixture checkout whose branch tracks its origin, so removal finds nothing to lose.
#[cfg(unix)]
fn tracked_repo(path: &std::path::Path, origin: &str) {
    init_repo(path, origin, true);
    run_git(path, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run_git(path, &["branch", "-q", "--set-upstream-to=origin/main"]);
}

/// A primary checkout Git still lists a linked worktree for, outside the root.
#[cfg(unix)]
fn add_dependent_worktree(primary: &std::path::Path, outside: &std::path::Path) {
    run_git(
        primary,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            outside.to_str().unwrap(),
        ],
    );
}

/// alpha is clean and declared, core has a dependent worktree, draft has local changes.
#[cfg(unix)]
fn removal_fixture(root: &std::path::Path, outside: &std::path::Path) {
    for name in ["alpha", "core", "draft"] {
        tracked_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }
    add_dependent_worktree(&root.join("org/core"), outside);
    fs::write(root.join("org/draft/README"), "modified\n").unwrap();
    fs::write(root.join("org/draft/notes"), "untracked\n").unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_removal_confirmation_lists_clean_loss_and_blocked_targets_and_cancelling_changes_nothing()
 {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    removal_fixture(&root, &temp.path().join("dependent"));
    init_repo_without_origin(&root.join("scratch/local"));
    let tree = checkout_tree(&root);
    let kept = |message: &'static str| {
        vec![
            "NORMAL · 1 row",
            "absent: Delete ·",
            message,
            "4 marked · 3 hidden",
            "selected: draft",
            "absent: problem",
            "absent: Batch /",
        ]
    };

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning"],
                b"kk j j j /org/draft\r".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "4 marked · 3 hidden", "pair: d delete"],
                b"d".to_vec(),
            ),
            (
                vec![
                    "DELETE",
                    "Delete · 4 marked",
                    "[x] Checkout",
                    "[ ] Registration",
                    "absent: GitHub",
                    "absent: exact target",
                    "absent: ensure can recreate",
                    "ELIGIBLE alpha (hidden)",
                    "~/repos/org/alpha · github.com/org/alpha · clean",
                    "BLOCKED core (hidden)",
                    "dependent worktree metadata",
                    "absent: force cannot waive",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "  - unstaged changes",
                    "  - untracked files",
                    "BLOCKED local (hidden)",
                    "~/repos/scratch/local · no identity · no supported origin observed",
                    "absent: Accept losing",
                    "No active operation",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (kept("Delete cancelled · nothing changed"), b"d".to_vec()),
            (vec!["Delete · 4 marked", "[x] Checkout"], b"\r".to_vec()),
            (
                vec![
                    "loses local work",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "pair: y Delete",
                    "j/k select · Enter choose · Esc back",
                    "absent: [x] Checkout",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Checkout", "Space tick · Enter delete · Esc cancel"],
                b"\x1b".to_vec(),
            ),
            (kept("Delete cancelled · nothing changed"), b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_removal_names_state_it_cannot_prove_safe_as_a_loss() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let planted = root.join("org/planted");
    tracked_repo(&planted, "git@github.com:org/planted.git");
    fs::create_dir(planted.join(".git/toolstate")).unwrap();
    fs::write(planted.join(".git/toolstate/session"), "state\n").unwrap();
    run_git(&planted, &["switch", "-qc", "feature"]);
    run_git(&planted, &["commit", "-q", "--allow-empty", "-m", "local"]);
    run_git(&planted, &["switch", "-q", "main"]);
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · planted",
                    "LOSSES",
                    "~/repos/org/planted",
                    "commits not on any remote: branch feature",
                    "unknown entries in .git: toolstate",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Delete · planted",
                    "loses local work",
                    "commits not on any remote: branch feature",
                    "pair: y Delete",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Checkout", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_d_asks_about_a_checkout_with_losses_and_deletes_only_on_y() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let draft = root.join("org/draft");
    tracked_repo(&draft, "git@github.com:org/draft.git");
    fs::write(draft.join("README"), "modified\n").unwrap();
    fs::write(draft.join("notes"), "untracked\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · draft",
                    "[x] Checkout",
                    "absent: Registration",
                    "absent: GitHub",
                    "LOSSES",
                    "~/repos/org/draft",
                    "  - unstaged changes",
                    "  - untracked files",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            // Enter asks; a second Enter and a stray key delete nothing.
            (
                vec![
                    "Delete · draft",
                    "loses local work",
                    "  - unstaged changes",
                    "  - untracked files",
                    "pair: y Delete",
                    "j/k select · Enter choose · Esc back",
                    "absent: [x] Checkout",
                ],
                b"\rx".to_vec(),
            ),
            (
                vec!["loses local work", "absent: Batch /"],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "[x] Checkout",
                    "absent: loses local work",
                    "absent: Batch /",
                ],
                b"\r".to_vec(),
            ),
            (vec!["loses local work"], b"y".to_vec()),
            (
                vec!["Batch / Remove only", "pair: SUCCEEDED draft"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!draft.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_names_ignored_files_and_deletes_without_accepting_them() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let draft = root.join("org/draft");
    tracked_repo(&draft, "git@github.com:org/draft.git");
    fs::write(draft.join(".git/info/exclude"), "*.log\n").unwrap();
    fs::write(draft.join("build.log"), "log\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · draft",
                    "[x] Checkout",
                    "LOSSES",
                    "~/repos/org/draft",
                    "  - ignored files",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Remove only", "pair: SUCCEEDED draft"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!draft.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_with_marks_deletes_every_marked_checkout_and_shows_no_github_line() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/alpha\"\n\n\
         [[repositories]]\nurl = \"github.com/org/beta\"\n",
    );
    let alpha = fixture.checkout("alpha");
    let beta = fixture.checkout("beta");
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 2 rows", "absent: Scanning"], b" j ".to_vec()),
            (vec!["2 marked · 0 hidden"], b"d".to_vec()),
            (
                vec![
                    "Delete · 2 marked",
                    "[x] Checkout",
                    "[ ] Registration",
                    "absent: GitHub",
                    "ELIGIBLE alpha",
                    "ELIGIBLE beta",
                ],
                b"j ".to_vec(),
            ),
            (vec!["[x] Registration"], b"\r".to_vec()),
            (
                vec!["Batch / Remove + unregister", "Batch done · 2 succeeded"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!alpha.exists());
    assert!(!beta.exists());
    let config = fixture.config_text();
    assert!(!config.contains("org/alpha") && !config.contains("org/beta"));
    assert!(fixture.actions().is_empty(), "{:?}", fixture.calls());
}

#[cfg(unix)]
#[test]
fn inventory_d_shows_in_help_footer_and_palette_and_refuses_a_row_without_a_place() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo_without_origin(&root.join("scratch/local"));

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: d delete"],
                b"?".to_vec(),
            ),
            (
                vec!["This row", "pair: d delete", "delete …"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: This row"], vec![0x10]),
            (vec!["Actions"], b"delete".to_vec()),
            (
                vec!["Delete …", "no supported origin observed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Actions"], b"d".to_vec()),
            (
                vec!["Delete unavailable: no supported origin observed"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

/// A checkout with more named losses than an 80×24 confirmation shows at once.
#[cfg(unix)]
fn overflowing_losses(root: &std::path::Path) -> std::path::PathBuf {
    let planted = root.join("org/planted");
    tracked_repo(&planted, "git@github.com:org/planted.git");
    for number in 0..11 {
        run_git(&planted, &["branch", &format!("feature-{number}")]);
    }
    run_git(&planted, &["commit", "-q", "--allow-empty", "-m", "local"]);
    for number in 0..11 {
        run_git(&planted, &["branch", "-qf", &format!("feature-{number}")]);
    }
    fs::write(planted.join("scratch"), "untracked\n").unwrap();
    for name in [
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
    ] {
        let nested = planted.join(name);
        fs::create_dir_all(&nested).unwrap();
        run_git(&nested, &["init", "-q"]);
    }
    fs::create_dir(planted.join(".git/toolstate")).unwrap();
    fs::write(planted.join(".git/toolstate/state"), "x\n").unwrap();
    planted
}

#[cfg(unix)]
#[test]
fn inventory_removal_confirmation_at_80_by_24_shows_every_loss_before_it_arms() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    overflowing_losses(&root);
    let tree = checkout_tree(&root);

    let mut refused = String::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · planted",
                    "LOSSES",
                    "~/repos/org/planted",
                    "  - untracked files",
                    "more lines · PageDown",
                    "Space tick · Enter delete · Esc cancel",
                    "absent: unknown entries in .git: toolstate",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "pair: y Delete",
                    "more lines · PageDown · y works once every loss is shown",
                    "j/k select · Enter choose · Esc back",
                ],
                b"y".to_vec(),
            ),
            // y does nothing while losses are still below the fold.
            (
                vec![
                    "Scroll through every loss before deleting · PageDown",
                    "more lines · PageDown · y works once every loss is shown",
                ],
                b"\x1b[6~\x1b[6~\x1b[6~\x1b[6~".to_vec(),
            ),
            (
                vec![
                    "  - unknown entries in .git: toolstate",
                    "absent: more lines · PageDown",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Checkout", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        24,
        80,
        0,
        |action, _, frame| {
            if action == 2 {
                refused = frame.to_owned();
            }
        },
    );
    let screen = screen_text(&refused, 24, 80);
    let lines = screen.split('\n').collect::<Vec<_>>();
    assert!(
        lines.iter().any(|line| line
            .split('│')
            .nth(1)
            .is_some_and(|body| body.trim() == "j/k select · Enter choose · Esc back")),
        "{screen}"
    );
    assert_eq!(lines[23], "", "{screen}");
    assert!(
        styled_screen(&refused, 24, 80)[23]
            .iter()
            .all(|(_, reversed)| *reversed),
        "the empty hint bar stays a bar:\n{screen}"
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn remove_in_a_terminal_lists_one_warning_per_line() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"git@github.com:org/planted.git\"\n",
    )
    .unwrap();
    let planted = root.join("org/planted");
    tracked_repo(&planted, "git@github.com:org/planted.git");
    fs::write(planted.join("scratch"), "untracked\n").unwrap();
    fs::create_dir(planted.join(".git/toolstate")).unwrap();
    fs::write(planted.join(".git/toolstate/state"), "x\n").unwrap();
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).args([
            "remove",
            "github.com/org/planted",
            "--keep-registered",
        ]),
        &[(
            vec![
                "Unsafe local state at",
                "- untracked files",
                "- unknown entries in .git: toolstate",
                "Force removal?",
            ],
            b"\r".to_vec(),
        )],
        24,
        80,
    );
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn remove_in_a_terminal_asks_no_force_for_ignored_files_and_names_them_after_the_yes() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"git@github.com:org/planted.git\"\n",
    )
    .unwrap();
    let planted = root.join("org/planted");
    tracked_repo(&planted, "git@github.com:org/planted.git");
    fs::write(planted.join(".git/info/exclude"), "*.log\n").unwrap();
    fs::write(planted.join("build.log"), "log\n").unwrap();

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).args([
            "remove",
            "github.com/org/planted",
            "--keep-registered",
        ]),
        &[(
            vec!["permanently?", "absent: Force removal?", "absent: Unsafe"],
            b"y\r".to_vec(),
        )],
        24,
        80,
    );
    assert!(!transcript.contains("Force removal?"), "{transcript}");
    assert!(
        transcript.contains("this is lost: ignored files"),
        "{transcript}"
    );
    assert!(!planted.exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_confirmation_at_80_by_24_fits_file_losses_and_a_hint() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hot = linked_worktree(&core, "hot", &["-b", "hot"]);
    run_git(&hot, &["switch", "-qc", "theirs"]);
    fs::write(hot.join("README"), "theirs\n").unwrap();
    run_git(&hot, &["commit", "-qam", "theirs"]);
    let patch = temp.path().join("theirs.patch");
    fs::write(
        &patch,
        format!(
            "{}\n",
            git_stdout(&hot, &["format-patch", "--stdout", "-1"])
        ),
    )
    .unwrap();
    run_git(&hot, &["switch", "-q", "hot"]);
    fs::write(hot.join("README"), "ours\n").unwrap();
    run_git(&hot, &["commit", "-qam", "ours"]);
    let am = std::process::Command::new("git")
        .current_dir(&hot)
        .args(["am", patch.to_str().unwrap()])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(!am.status.success(), "git am did not stop");
    fs::write(hot.join("notes"), "untracked\n").unwrap();
    fs::write(hot.join("draft"), "untracked\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (vec!["Worktrees / core", "Git state"], b"jd".to_vec()),
            (
                vec![
                    "Delete · hot",
                    "2 untracked files",
                    "stopped git am (in the worktree: git am --continue or git am",
                    "    --abort)",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            // The removal inspects again with the popup's hint prefix and must match.
            (
                vec!["Removed worktree", "RESULTS", "Enter close"],
                b"\r".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Delete ·"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        24,
        80,
    );
    assert!(!hot.exists());
}

#[cfg(unix)]
#[test]
fn inventory_paths_with_spaces_wrap_by_cell_and_keep_every_character() {
    let temp = temp_dir();
    let root = "Shared Repository Folder With A Rather Long Name Off Many Words";
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::write(&config, format!("root = \"{root}\"\n")).unwrap();
    let core = home.join(root).join("org/core");
    tracked_repo(&core, "git@github.com:org/core.git");
    let hot = linked_worktree(&core, "hot", &["-b", "hot"]);
    fs::write(hot.join("notes"), "untracked\n").unwrap();

    // Each path continues mid-word on its next line, which a wrap at spaces never does.
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"i".to_vec()),
            (
                vec![
                    "Inspect / core",
                    "Found path         ~/Shared Repository Folder With A Rather Long Name Of  │",
                    "│                     f Many Words/org/core ",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Inspect /"], b"w".to_vec()),
            (vec!["Worktrees / core"], b"jd".to_vec()),
            (
                vec![
                    "Delete · hot",
                    "pair: Worktree core.worktrees/hot",
                    // A wrap at spaces would carry `Words/org/…` to the next line whole.
                    "│    ~/Shared Repository Folder With A Rather Long Name Off Many Words/org/",
                    "│    core.worktrees/hot ",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Worktrees / core"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /"],
                b" d".to_vec(),
            ),
            (
                vec![
                    "BLOCKED core",
                    "│  ~/Shared Repository Folder With A Rather Long Name Off Many Words/org/co  │",
                    "│  re · github.com/org/core · dependent worktree metadata prevents primary",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Delete ·"], b"q".to_vec()),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_never_calls_a_worktree_with_named_state_clean() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    linked_worktree(&core, "hot", &["-b", "hot"]);
    fs::write(core.join(".git/worktrees/hot/planted"), "state\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (vec!["Worktrees / core", "1 Git state"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_remove_only_asks_once_then_continues_past_blocked_targets_and_keeps_registration() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    removal_fixture(&root, &temp.path().join("dependent"));
    let core = checkout_tree(&root.join("org/core"));

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"kk j j ".to_vec(),
            ),
            (vec!["3 marked · 0 hidden"], b"d".to_vec()),
            (
                vec![
                    "Delete · 3 marked",
                    "ELIGIBLE alpha",
                    "BLOCKED core",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "pair: y Delete",
                    "absent: Open lazygit",
                ],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED alpha",
                    "pair: alpha removed",
                    "pair: BLOCKED core",
                    "dependent worktree metadata",
                    "pair: SUCCEEDED draft",
                    "Batch done · 2 succeeded · 1 blocked",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("org/alpha").exists());
    assert!(!root.join("org/draft").exists());
    assert_eq!(checkout_tree(&root.join("org/core")), core);
}

#[cfg(unix)]
#[test]
fn inventory_acknowledged_losses_are_removed_while_a_blocker_and_a_new_loss_stay() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    removal_fixture(&root, &temp.path().join("dependent"));
    fs::remove_dir_all(root.join("org/alpha")).unwrap();
    // The blocker is dirty too: the acknowledgment must not reach it.
    fs::write(root.join("org/core/notes"), "untracked\n").unwrap();
    tracked_repo(&root.join("org/shifty"), "git@github.com:org/shifty.git");
    fs::write(root.join("org/shifty/notes"), "untracked\n").unwrap();
    let core = checkout_tree(&root.join("org/core"));

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"kk j j ".to_vec(),
            ),
            (vec!["3 marked · 0 hidden"], b"d".to_vec()),
            (
                vec![
                    "BLOCKED core",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "LOSS ACKNOWLEDGMENT REQUIRED shifty",
                    "~/repos/org/shifty",
                    "  - untracked files",
                    "github.com/org/shifty",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "LOSS ACKNOWLEDGMENT REQUIRED draft",
                    "LOSS ACKNOWLEDGMENT REQUIRED shifty",
                ],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "Enter close · Esc close",
                    "pair: BLOCKED core",
                    "dependent worktree metadata",
                    "pair: SUCCEEDED draft",
                    "pair: draft removed",
                    "pair: BLOCKED shifty",
                    "stale: local state changed after preview",
                    "Batch done · 1 succeeded · 2 blocked",
                    "· 2 problems",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 3 {
                // A loss class that was not on the list when the box was ticked.
                fs::write(root.join("org/shifty/README"), "modified\n").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("org/draft").exists());
    assert_eq!(checkout_tree(&root.join("org/core")), core);
    assert_eq!(
        fs::read_to_string(root.join("org/shifty/README")).unwrap(),
        "modified\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("org/shifty/notes")).unwrap(),
        "untracked\n"
    );
    assert!(root.join("org/shifty/.git").is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_remove_unregister_reports_a_deleted_checkout_and_a_failed_config_write_separately() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let directory = temp.path().join("etc");
    let config = directory.join("config.toml");
    fs::create_dir_all(&directory).unwrap();
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    for directory in ["org", "archive"] {
        tracked_repo(
            &root.join(directory).join("alpha"),
            "git@github.com:org/alpha.git",
        );
    }
    tracked_repo(&root.join("org/beta"), "git@github.com:org/beta.git");
    let beta = checkout_tree(&root.join("org/beta"));
    // The lock lives in the test cache beside the config; only the config's own directory is read-only.
    fs::create_dir_all(directory.join("lager-test-cache")).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_inventory_pty_with_exit(
            support::lager(&home, &config).arg("tui"),
            &[
                (
                    vec!["NORMAL · 3 rows", "absent: Scanning"],
                    b"kk j ".to_vec(),
                ),
                (
                    vec!["2 marked · 0 hidden"],
                    b"\x10remove + unregister\r".to_vec(),
                ),
                (
                    vec![
                        "Delete · 2 marked",
                        "[x] Registration",
                        "ELIGIBLE alpha",
                        "ELIGIBLE alpha (copy)",
                    ],
                    b"\r".to_vec(),
                ),
                (
                    vec![
                        "Batch / Remove + unregister",
                        "Enter close · Esc close",
                        "pair: SUCCEEDED alpha",
                        // The first checkout is gone; its row points at the one that failed.
                        "registration kept: see alpha (copy)",
                        "pair: FAILED alpha",
                        "pair: (copy) removed",
                        "pair: removed write",
                        "pair: write failed",
                        "could not write config",
                        "Batch done · 1 succeeded · 1 failed",
                        "· 1 problem",
                    ],
                    b"\x1b".to_vec(),
                ),
                (
                    vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                    b"q".to_vec(),
                ),
            ],
            32,
            132,
            1,
            |_| {},
        );
    }));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("org/alpha").exists());
    assert!(!root.join("archive/alpha").exists());
    assert_eq!(checkout_tree(&root.join("org/beta")), beta);
}

#[cfg(unix)]
#[test]
fn inventory_remove_unregister_keeps_registration_while_a_selected_checkout_of_the_identity_stays()
{
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    for directory in ["org", "archive"] {
        tracked_repo(
            &root.join(directory).join("alpha"),
            "git@github.com:org/alpha.git",
        );
    }
    add_dependent_worktree(&root.join("org/alpha"), &temp.path().join("dependent"));
    let declared = checkout_tree(&root.join("org/alpha"));

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kk j ".to_vec(),
            ),
            (
                vec!["2 marked · 0 hidden"],
                b"\x10remove + unregister\r".to_vec(),
            ),
            (
                vec![
                    "Delete · 2 marked",
                    "[x] Registration",
                    "BLOCKED alpha",
                    "~/repos/org/alpha · github.com/org/alpha",
                    "ELIGIBLE alpha (copy)",
                    "~/repos/archive/alpha · github.com/org/alpha · clean",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove + unregister",
                    "Enter close · Esc close",
                    "pair: BLOCKED alpha",
                    "dependent worktree metadata",
                    "pair: (copy) removed",
                    "registration kept: alpha was not removed",
                    "Batch done · 2 blocked",
                    "· 2 problems",
                    "absent: updated",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("archive/alpha").exists());
    assert_eq!(checkout_tree(&root.join("org/alpha")), declared);
}

#[cfg(unix)]
#[test]
fn inventory_remove_unregister_writes_once_per_identity_and_previews_the_unselected_checkout() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/beta\"\n[[repositories]]\nurl = \"github.com/org/gone\"\n";
    fs::write(&config, original).unwrap();
    for directory in ["org", "archive", "keep"] {
        tracked_repo(
            &root.join(directory).join("beta"),
            "git@github.com:org/beta.git",
        );
    }
    let unselected = checkout_tree(&root.join("keep/beta"));
    let mut configs = Vec::new();

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning"],
                // Rows run archive/beta, keep/beta, org/beta, org/gone: mark all but keep/beta.
                b"kk jj j ".to_vec(),
            ),
            (
                vec!["3 marked · 0 hidden"],
                b"\x10remove + unregister\r".to_vec(),
            ),
            (
                vec![
                    "Delete · 3 marked",
                    "[x] Registration",
                    "ELIGIBLE beta",
                    "~/repos/org/beta · github.com/org/beta · clean",
                    "~/repos/keep/beta · also unregistered · not selected, its files stay",
                    "ELIGIBLE gone",
                    "~/repos/org/gone · github.com/org/gone · known missing",
                    "ELIGIBLE beta (copy)",
                    "~/repos/archive/beta · github.com/org/beta · clean",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove + unregister",
                    "Enter close · Esc close",
                    "pair: SUCCEEDED beta",
                    "pair: beta removed",
                    "unregistered with beta (copy)",
                    "pair: SUCCEEDED gone",
                    "pair: gone updated",
                    "absent · rechecked",
                    "pair: (copy) removed",
                    "pair: removed updated",
                    "Batch done · 3 succeeded",
                    "absent: problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                configs.push(fs::read_to_string(&config).unwrap());
            }
        },
    );
    let gone = cli_config(&home, original, &["unregister", "github.com/org/gone"]);
    let both = cli_config(&home, &gone, &["unregister", "git@github.com:org/beta.git"]);
    assert!(!both.contains("[[repositories]]"), "{both}");
    assert_eq!(configs, [original]);
    assert_eq!(fs::read_to_string(&config).unwrap(), both);
    assert!(!root.join("org/beta").exists());
    assert!(!root.join("archive/beta").exists());
    assert_eq!(checkout_tree(&root.join("keep/beta")), unselected);
}

#[cfg(unix)]
#[test]
fn inventory_removal_blocks_targets_whose_origin_path_or_registration_changed_after_confirmation() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n[[repositories]]\nurl = \"github.com/org/delta\"\n[[repositories]]\nurl = \"github.com/org/gamma\"\n";
    fs::write(&config, original).unwrap();
    for name in ["alpha", "beta", "delta", "gamma"] {
        tracked_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }
    let gamma = ["unregister", "github.com/org/gamma"];
    let mut changed = None;

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning"],
                b"kk j j j ".to_vec(),
            ),
            (
                vec!["4 marked · 0 hidden"],
                b"\x10remove + unregister\r".to_vec(),
            ),
            (
                vec![
                    "Delete · 4 marked",
                    "[x] Registration",
                    "ELIGIBLE alpha",
                    "ELIGIBLE delta",
                    "ELIGIBLE gamma",
                    "ELIGIBLE beta",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove + unregister",
                    "Enter close · Esc close",
                    "pair: BLOCKED alpha",
                    "stale: origin changed after preview",
                    "pair: SUCCEEDED delta",
                    "pair: delta removed",
                    "pair: removed updated",
                    "pair: BLOCKED gamma",
                    "stale: registration changed after preview",
                    "pair: BLOCKED beta",
                    "stale: checkout is gone or unreadable",
                    "Batch done · 1 succeeded · 3 blocked",
                    "· 3 problems",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 2 {
                run_git(
                    &root.join("org/alpha"),
                    &[
                        "remote",
                        "set-url",
                        "origin",
                        "git@github.com:org/other.git",
                    ],
                );
                fs::rename(root.join("org/beta"), root.join("org/moved")).unwrap();
                let result = support::lager(&home, &config).args(gamma).output().unwrap();
                assert!(result.status.success(), "{result:?}");
                changed = Some(checkout_tree(&root));
            }
        },
    );
    let unregistered = cli_config(&home, original, &gamma);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(
            &home,
            &unregistered,
            &["unregister", "git@github.com:org/delta.git"]
        )
    );
    let mut expected = changed.expect("the hook ran");
    expected.retain(|path, _| !path.starts_with("org/delta"));
    assert!(expected.keys().any(|path| path.starts_with("org/moved")));
    assert_eq!(checkout_tree(&root), expected);
}

#[cfg(unix)]
#[test]
fn inventory_remove_unregister_rechecks_that_a_known_missing_destination_is_still_absent() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/gone\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(&root).unwrap();

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "missing"],
                b"kk d".to_vec(),
            ),
            (
                vec!["Delete · 1 marked", "[x] Checkout", "[ ] Registration"],
                b"j ".to_vec(),
            ),
            (
                vec![
                    "[x] Registration",
                    "ELIGIBLE gone",
                    "known missing",
                    "absent: rechecked",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove + unregister",
                    "pair: BLOCKED gone",
                    "stale: destination is no longer missing",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 2 {
                fs::create_dir_all(root.join("org/gone")).unwrap();
                fs::write(root.join("org/gone/keep"), "arrived\n").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(
        fs::read_to_string(root.join("org/gone/keep")).unwrap(),
        "arrived\n"
    );
}

#[cfg(unix)]
#[test]
fn inventory_keys_typed_before_a_confirmation_is_drawn_never_answer_it() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    tracked_repo(&root.join("org/alpha"), "git@github.com:org/alpha.git");
    fs::write(root.join("org/alpha/notes"), "untracked\n").unwrap();
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // Untick, open the question and answer it: all typed with the `d`.
            (
                vec!["NORMAL · 1 row", "absent: Scanning"],
                b"kkd \ry".to_vec(),
            ),
            // Nothing changed: Checkout stays ticked and nothing is asked.
            (
                vec![
                    "Delete · alpha",
                    "[x] Checkout",
                    "LOSSES",
                    "~/repos/org/alpha",
                    "absent: loses local work",
                    "absent: Batch /",
                ],
                b"\ry".to_vec(),
            ),
            // The y typed right behind Enter, before the question is drawn, answers nothing.
            (
                vec!["loses local work", "pair: y Delete", "absent: Batch /"],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "[x] Checkout",
                    "absent: loses local work",
                    "absent: Batch /",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "Delete cancelled · nothing changed",
                    "absent: Batch /",
                    "absent: problem",
                ],
                b"kkR".to_vec(),
            ),
            (
                vec!["Batch / Register", "pair: SUCCEEDED alpha"],
                b"\x1b".to_vec(),
            ),
            // The same holds for a registration preview opened with marks.
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"kk R\r".to_vec(),
            ),
            (
                vec![
                    "Toggle registration / preview",
                    "github.com/org/alpha · unregisters",
                    "absent: default",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Toggle registration cancelled · nothing changed",
                    "absent: Batch /",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(checkout_tree(&root), tree);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        cli_config(
            &home,
            original,
            &["register", "git@github.com:org/alpha.git"]
        )
    );
}

#[cfg(unix)]
#[test]
fn inventory_removal_never_deletes_a_checkout_that_replaced_the_confirmed_one() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    let alpha = root.join("org/alpha");
    tracked_repo(&alpha, "git@github.com:org/alpha.git");
    let confirmed = checkout_tree(&alpha);
    let mut replacement = None;

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"kkd".to_vec()),
            (
                vec![
                    "Delete · alpha",
                    "[x] Checkout",
                    "~/repos/org/alpha",
                    "absent: LOSSES",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "pair: BLOCKED alpha",
                    "stale: checkout was replaced after preview",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 1 {
                // Another clean, pushed repository of the same origin at the same path.
                fs::rename(&alpha, temp.path().join("moved")).unwrap();
                tracked_repo(&alpha, "git@github.com:org/alpha.git");
                fs::write(alpha.join("REPLACEMENT"), "other work\n").unwrap();
                run_git(&alpha, &["add", "REPLACEMENT"]);
                run_git(&alpha, &["commit", "-qm", "replacement"]);
                run_git(&alpha, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
                replacement = Some(checkout_tree(&alpha));
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(Some(checkout_tree(&alpha)), replacement);
    assert_eq!(checkout_tree(&temp.path().join("moved")), confirmed);
}

#[cfg(unix)]
#[test]
fn inventory_removal_never_follows_an_ancestor_that_became_a_symlink_to_another_checkout() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    for directory in ["archive", "org"] {
        tracked_repo(
            &root.join(directory).join("alpha"),
            "git@github.com:org/alpha.git",
        );
    }
    let trees = [
        checkout_tree(&root.join("archive")),
        checkout_tree(&root.join("org")),
    ];

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"kkjd".to_vec(),
            ),
            (
                vec!["Delete · alpha (copy)", "[x] Checkout", "~/repos/org/alpha"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "Enter close · Esc close",
                    "BLOCKED",
                    "stale: selected clone path changed",
                    "· 1 problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Batch /", "absent: Scanning"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 1 {
                // `~/repos/org/alpha` now resolves to the other checkout of the same origin.
                fs::rename(root.join("org"), temp.path().join("moved")).unwrap();
                std::os::unix::fs::symlink(root.join("archive"), root.join("org")).unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(root.join("org").is_symlink());
    assert_eq!(
        [
            checkout_tree(&root.join("archive")),
            checkout_tree(&temp.path().join("moved"))
        ],
        trees
    );
}

#[cfg(unix)]
#[test]
fn inventory_remove_unregister_waits_for_a_complete_scan_and_then_previews_every_checkout() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    fs::create_dir_all(&tools).unwrap();
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    for directory in ["org", "zeta"] {
        tracked_repo(
            &root.join(directory).join("alpha"),
            "git@github.com:org/alpha.git",
        );
    }
    let tree = checkout_tree(&root);
    // The second checkout of the identity stays unobserved until the release.
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\ncase \"$2\" in */zeta/alpha) while [ ! -f {} ]; do /bin/sleep 0.02; done;; esac\nexec {} \"$@\"\n",
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["Scanning", "clean", "selected: org/alpha"],
                b"kk\x10remove + unregister".to_vec(),
            ),
            // The entry says why it is unavailable, and choosing it does nothing: the palette
            // stays open, with no confirmation.
            (
                vec![
                    "Actions ·",
                    "Scanning",
                    "▸ Remove + unregister",
                    "pair: unregister the",
                    "the scan is not complete",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Actions ·", "Scanning", "absent: Delete ·"],
                Vec::new(),
            ),
            (vec!["Actions ·", "absent: Scanning"], b"\r".to_vec()),
            (
                vec![
                    "Delete · alpha",
                    "[x] Checkout",
                    "[x] Registration · explicit",
                    "~/repos/zeta/alpha · also unregistered · not selected, its files stay",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_direct_remove_unregister_is_blocked_while_the_scan_is_incomplete() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    fs::create_dir_all(&tools).unwrap();
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\
                    [inventory.keys.normal]\nremove_unregister = [\"U\"]\n";
    fs::write(&config, original).unwrap();
    for directory in ["org", "zeta"] {
        tracked_repo(
            &root.join(directory).join("alpha"),
            "git@github.com:org/alpha.git",
        );
    }
    let tree = checkout_tree(&root);
    // The second checkout of the identity stays unobserved until the release.
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\ncase \"$2\" in */zeta/alpha) while [ ! -f {} ]; do /bin/sleep 0.02; done;; esac\nexec {} \"$@\"\n",
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["Scanning", "clean"], b"kkU".to_vec()),
            (
                vec![
                    "Remove + unregister unavailable: the scan is not complete",
                    "Scanning",
                    "absent: Delete ·",
                ],
                Vec::new(),
            ),
            (vec!["NORMAL", "absent: Scanning"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_removal_names_the_declaration_whose_destination_a_found_checkout_occupies() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n";
    fs::write(&config, original).unwrap();
    tracked_repo(&root.join("org/alpha"), "git@github.com:org/other.git");
    let tree = checkout_tree(&root);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "conflict"],
                b"kkd".to_vec(),
            ),
            // The declaration's own row has no checkout to remove.
            (
                vec![
                    "Delete unavailable: destination conflicts with repository",
                    "absent: Delete ·",
                    "selected: alpha",
                ],
                b"jd".to_vec(),
            ),
            (
                vec![
                    "Delete · other",
                    "[x] Checkout",
                    "~/repos/org/alpha",
                    "sits at the configured destination of github.com/org/alpha · that registration stays",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
fn removal_held_at_its_second_target(
    typed: &[u8],
    tail: Vec<(Vec<&'static str>, Vec<u8>)>,
) -> (tempfile::TempDir, std::path::PathBuf, String) {
    removal_held_at_its_second_target_exiting(typed, tail, 0)
}

/// Three clean marked checkouts, Remove only. A `git` stub holds the batch inside beta, its
/// second target, while `typed` is written; the keys are read once beta is done and before
/// gamma starts. `tail` continues from there, and the run exits with `exit`.
#[cfg(unix)]
fn removal_held_at_its_second_target_exiting(
    typed: &[u8],
    tail: Vec<(Vec<&'static str>, Vec<u8>)>,
    exit: i32,
) -> (tempfile::TempDir, std::path::PathBuf, String) {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let armed = temp.path().join("armed");
    let holding = temp.path().join("holding");
    let release = temp.path().join("release");
    fs::create_dir_all(&tools).unwrap();
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    for name in ["alpha", "beta", "gamma"] {
        tracked_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\ncase \"$2\" in */beta) if [ -f {} ]; then : > {}; while [ ! -f {} ]; do /bin/sleep 0.02; done; fi;; esac\nexec {} \"$@\"\n",
            shell_word(&armed),
            shell_word(&holding),
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    let held = vec![
        "JOB · 3 rows",
        "Batch / Remove only",
        // One of three targets done fills a third of the bar.
        "████████████████",
        "absent: █████████████████",
        "pair: only 1",
        "1 / 3",
        "pair: SUCCEEDED alpha",
        "pair: ACTIVE beta",
        "pair: UNATTEMPTED gamma",
        "Batch running",
        "Esc cancel before the next row",
        "absent: processed",
        "absent: Return to browsing",
    ];
    let mut actions = vec![
        (
            vec!["NORMAL · 3 rows", "absent: Scanning"],
            b"kk j j ".to_vec(),
        ),
        (vec!["3 marked · 0 hidden"], b"d".to_vec()),
        (
            vec![
                "Delete · 3 marked",
                "ELIGIBLE alpha",
                "ELIGIBLE beta",
                "ELIGIBLE gamma",
            ],
            b"\r".to_vec(),
        ),
        (held.clone(), typed.to_vec()),
        (held, Vec::new()),
    ];
    actions.extend(tail);

    let transcript = run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &actions,
        32,
        132,
        exit,
        |action| {
            if action == 2 {
                fs::write(&armed, "hold").unwrap();
            }
            if action == 3 {
                // The keys are written only once Git is held inside beta.
                wait_for_file(&holding);
            }
            if action == 4 {
                assert!(root.join("org/beta").exists(), "beta is held");
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert!(!root.join("org/alpha").exists());
    assert!(!root.join("org/beta").exists());
    (temp, root, transcript)
}

#[cfg(unix)]
fn cancelled_batch_outcomes() -> Vec<(Vec<&'static str>, Vec<u8>)> {
    vec![
        (
            vec![
                "RESULTS ·",
                "Batch / Remove only",
                "pair: only 2",
                "2 / 3",
                "Enter close · Esc close",
                "pair: SUCCEEDED alpha",
                "pair: SUCCEEDED beta",
                "pair: UNATTEMPTED gamma",
                "batch cancelled",
                "Batch cancelled · 1 unattempted · completed changes remain",
                "absent: problem",
            ],
            b"\x1b".to_vec(),
        ),
        (
            vec!["NORMAL · 1 row", "absent: Batch /", "absent: Scanning"],
            b"q".to_vec(),
        ),
    ]
}

#[cfg(unix)]
const FINISHED_REMOVAL: [&str; 11] = [
    "RESULTS ·",
    "Batch / Remove only",
    "████████████████████████████████████████████████",
    "absent: █████████████████████████████████████████████████",
    "pair: only 3",
    "3 / 3",
    "Enter close · Esc close",
    "pair: SUCCEEDED gamma",
    "absent: Batch running",
    "absent: Esc cancel",
    "absent: Scanning",
];

#[cfg(unix)]
#[test]
fn inventory_batch_popup_esc_stops_before_the_next_row_and_keeps_finished_rows() {
    let (_temp, root, _) = removal_held_at_its_second_target(b"\x1b", cancelled_batch_outcomes());
    assert!(root.join("org/gamma/.git").is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_batch_exits_130_and_says_completed_changes_remain() {
    let (_temp, root, transcript) = removal_held_at_its_second_target_exiting(b"\x03", vec![], 130);
    assert_eq!(
        transcript
            .matches("lager: batch interrupted; completed changes remain")
            .count(),
        1
    );
    assert!(root.join("org/gamma/.git").is_dir());
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_quit_and_other_keys_during_a_batch_neither_quit_nor_cancel_it() {
    // q, Ctrl+q, Ctrl+p, ? and Enter typed while beta is held: the popup takes every one.
    let (_temp, root, transcript) = removal_held_at_its_second_target(
        b"q\x11\x10?\r",
        vec![
            (
                [FINISHED_REMOVAL.as_slice(), &["Batch done · 3 succeeded"]].concat(),
                b"\r".to_vec(),
            ),
            (vec!["NORMAL · 0 rows", "absent: Batch /"], b"q".to_vec()),
        ],
    );
    assert!(!transcript.contains("Actions ·"));
    assert!(!transcript.contains("Keyboard /"));
    assert!(!root.join("org/gamma").exists());
}

#[cfg(unix)]
#[test]
fn inventory_a_finished_batch_keeps_its_outcome_until_esc_closes_it() {
    let (_temp, root, _) = removal_held_at_its_second_target(
        b"",
        vec![
            (
                [FINISHED_REMOVAL.as_slice(), &["Batch done · 3 succeeded"]].concat(),
                b"jx".to_vec(),
            ),
            // Other keys leave it open; they only clear the status message.
            (
                [
                    FINISHED_REMOVAL.as_slice(),
                    &["absent: Batch done · 3 succeeded"],
                ]
                .concat(),
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 0 rows", "absent: Batch /"], b"q".to_vec()),
        ],
    );
    assert!(!root.join("org/gamma").exists());
}

#[cfg(unix)]
#[test]
fn inventory_keys_typed_after_esc_during_a_target_never_close_the_outcome() {
    // Esc and Enter typed while beta is held reach the inventory as one Alt+Enter. Esc cancels;
    // the outcome is not yet on screen when Enter is read, so Enter leaves it open. With the
    // Esc lost, gamma is removed.
    let (_temp, root, _) = removal_held_at_its_second_target(b"\x1b\r", cancelled_batch_outcomes());
    assert!(root.join("org/gamma/.git").is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_alt_keys_outside_a_batch_do_nothing() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    tracked_repo(&root.join("org/alpha"), "git@github.com:org/alpha.git");
    let tree = checkout_tree(&root);

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // Esc and `d` in one write are Alt+d, which no binding names: neither a quit
            // nor a deletion. Alt+i is no Inspect either.
            (
                vec!["NORMAL · 1 row", "absent: Scanning"],
                b"\x1bd\x1bi".to_vec(),
            ),
            (vec!["NORMAL · 1 row"], b"?".to_vec()),
            (
                vec!["Keyboard / effective bindings", "Inventory"],
                b"q".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Keyboard"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!transcript.contains("Delete ·"));
    assert!(!transcript.contains("Inspect /"));
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(checkout_tree(&root), tree);
}

#[cfg(unix)]
#[test]
fn inventory_keys_typed_before_the_add_preview_is_drawn_never_choose_in_it() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let original = "root = \"repos\"\n";
    fs::write(&config, original).unwrap();
    fs::create_dir_all(&root).unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // The second Enter would choose the focused Clone + register.
            (
                vec!["NORMAL · 0 rows", "absent: Scanning"],
                b"aorg/fresh\r\r".to_vec(),
            ),
            (
                vec![
                    "to the reference",
                    "github.com/org/fresh",
                    "Clone + register",
                    "absent: Batch /",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add cancelled · nothing changed", "absent: Batch /"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), original);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

/// The configuration the CLI produces from `before` for the same request.
#[cfg(unix)]
fn cli_config(home: &std::path::Path, before: &str, args: &[&str]) -> String {
    let directory = temp_dir();
    let config = directory.path().join("config.toml");
    fs::write(&config, before).unwrap();
    let result = support::lager(home, &config).args(args).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    fs::read_to_string(&config).unwrap()
}

/// Every file below `root` with its bytes, except the index `git status` may refresh.
#[cfg(unix)]
fn checkout_tree(
    root: &std::path::Path,
) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut files = std::collections::BTreeMap::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if !path.ends_with(".git/index") {
                files.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    files
}

#[cfg(unix)]
fn desktop_stubs(directory: &std::path::Path, names: &[&str], body: &str) {
    fs::create_dir_all(directory).unwrap();
    for name in names {
        let stub = directory.join(name);
        fs::write(&stub, format!("#!/bin/sh\n{body}\n")).unwrap();
        support::make_stub(&stub).unwrap();
    }
}

/// Five checkouts: owners `black`, `imfusion` and none; `api` and `theme` declared; `api` and
/// `lager` with changes. In grid order: lager, theme, api, web, scratch. `extra` follows the
/// declarations.
#[cfg(unix)]
fn filter_fixture(extra: &str) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config,
        format!(
            "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n\n\
             [[repositories]]\nurl = \"github.com/imfusion/api\"\n\n\
             [[repositories]]\nurl = \"github.com/black/theme\"\n\n{extra}"
        ),
    )
    .unwrap();
    for (path, origin, clean) in [
        ("imfusion/api", "git@github.com:imfusion/api.git", false),
        ("imfusion/web", "git@github.com:imfusion/web.git", true),
        ("black/lager", "git@github.com:black/lager.git", false),
        ("black/theme", "git@github.com:black/theme.git", true),
    ] {
        init_repo(&root.join(path), origin, clean);
    }
    init_repo_without_origin(&root.join("scratch"));
    (temp, home, config)
}

#[cfg(unix)]
#[test]
fn inventory_filter_lists_every_value_with_its_count_and_narrows_the_table_live() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b"f".to_vec()),
            (
                vec![
                    "FILTER · 5 rows",
                    "Filter",
                    "Changes",
                    "pair: dirty 2",
                    "pair: clean 3",
                    "Owner",
                    "pair: black 2",
                    "pair: imfusion 2",
                    "pair: — 1",
                    "Registration",
                    "pair: explicit 2",
                    "pair: unregistered 3",
                    "absent: wildcard",
                    "absent: excluded",
                    "absent: Session",
                    "j/k move · Space toggle · c clear · Enter/Esc close",
                    "absent: f filter",
                ],
                b" ".to_vec(),
            ),
            (
                vec!["FILTER · 2 of 5 rows", "[x] dirty", "filter: dirty"],
                b"\x1b".to_vec(),
            ),
            // Esc closes the popup and the filter stays.
            (
                vec![
                    "NORMAL · 2 of 5 rows",
                    "filter: dirty",
                    "absent: Filter",
                    "absent: scratch",
                    "absent: web",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        140,
    );
}

#[cfg(unix)]
#[test]
fn inventory_filter_ors_within_a_group_ands_across_groups_and_clears() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning"],
                b"fjjj ".to_vec(),
            ),
            (
                vec!["FILTER · 2 of 5 rows", "[x] imfusion", "filter: imfusion"],
                b"k ".to_vec(),
            ),
            (
                vec!["FILTER · 4 of 5 rows", "filter: black · imfusion"],
                b"kk ".to_vec(),
            ),
            (
                vec!["FILTER · 2 of 5 rows", "filter: dirty · black · imfusion"],
                b"c".to_vec(),
            ),
            (
                vec!["FILTER · 5 rows", "absent: filter:", "[ ] dirty"],
                b"jjjjj ".to_vec(),
            ),
            // Enter closes the popup like Esc, ticks nothing, and the filter stays.
            (
                vec!["FILTER · 2 of 5 rows", "filter: explicit"],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL · 2 of 5 rows", "filter: explicit", "absent: Filter"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_filter_by_owner_works_in_the_narrow_column_set() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 5 rows",
                    "absent: Scanning",
                    "absent: owner",
                    "absent: f filter",
                ],
                b"fjjj ".to_vec(),
            ),
            (
                vec!["FILTER · 2 of 5 rows", "filter: imfusion"],
                b"q".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 2 of 5 rows",
                    "api",
                    "web",
                    "absent: lager",
                    "absent: scratch",
                    "absent: owner",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_search_applies_on_top_of_the_filter() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning"],
                b"fjjj ".to_vec(),
            ),
            (vec!["FILTER · 2 of 5 rows"], b"\x1b".to_vec()),
            (vec!["NORMAL · 2 of 5 rows"], b"/api\r".to_vec()),
            (
                vec!["NORMAL · 1 of 5 rows", "filter: imfusion", "absent: web"],
                b"\x7f".to_vec(),
            ),
            // The row search finds is hidden by the filter.
            (vec!["NORMAL · 2 of 5 rows"], b"/scratch\r".to_vec()),
            (
                vec!["NORMAL · 0 of 5 rows", "No matching repositories."],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 2 of 5 rows", "api"], b"q".to_vec()),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_marks_on_rows_the_filter_hides_count_as_hidden_in_a_batch() {
    let (_temp, home, config) =
        filter_fixture("[inventory.keys.normal]\ntoggle_registration = [\"x\"]\n");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b" ".to_vec()),
            (vec!["1 marked · 0 hidden"], b"fj ".to_vec()),
            (
                vec!["FILTER · 3 of 5 rows", "1 marked · 1 hidden"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 3 of 5 rows"], b"x".to_vec()),
            (
                vec!["Toggle registration / preview", "1 hidden"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Toggle registration /"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_filter_keys_can_be_rebound_and_an_emptied_filter_frees_f() {
    let (_temp, home, config) = filter_fixture(
        "[inventory.keys.normal]\nfilter = [\"F\"]\n\n\
         [inventory.keys.filter]\ntoggle = [\"t\"]\nclear_filter = [\"x\"]\n",
    );
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b"?".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "pair: F filter",
                    "pair: Ctrl+d only",
                    "filter = [\"F\"]",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"F".to_vec()),
            (
                vec!["FILTER · 5 rows", "t toggle · x clear"],
                b"jjjt".to_vec(),
            ),
            (vec!["FILTER · 2 of 5 rows", "[x] imfusion"], b"x".to_vec()),
            (vec!["FILTER · 5 rows", "absent: [x]"], b"\x1b".to_vec()),
            (vec!["NORMAL · 5 rows", "absent: Filter"], b"q".to_vec()),
        ],
        32,
        132,
    );

    // `f` serves another action once the filter gives it up; the filter then has no key.
    let (_temp, home, config) =
        filter_fixture("[inventory.keys.normal]\nrefresh = [\"f\"]\nfilter = []\n");
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b"?".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "pair: f refresh",
                    "No key in normal mode: filter",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"q".to_vec()),
        ],
        54,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_palette_opens_the_filter() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning"],
                b"\x10".to_vec(),
            ),
            (vec!["Actions ·", "pair: Filter… f"], b"filter\r".to_vec()),
            (
                vec!["FILTER · 5 rows", "absent: Actions ·"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Filter"], b"q".to_vec()),
        ],
        32,
        132,
    );
}

/// Two checkouts, `core` with an open session and `other` without, and the fake Rex that
/// answers the session list. `extra` follows the `[session]` section.
#[cfg(unix)]
fn open_session_fixture(
    extra: &str,
) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), &format!("{SESSION_SECTION}\n{extra}"));
    tracked_repo(
        &home.join("repos/org/other"),
        "git@github.com:org/other.git",
    );
    // Opening the session of `core` leaves it open for the next run.
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    run_inventory_pty_with_exit(
        &mut command,
        &[(
            vec!["NORMAL · 2 rows", "absent: Scanning", "selected: core"],
            b"\r".to_vec(),
        )],
        32,
        132,
        0,
        |_| {},
    );
    (temp, home, config)
}

#[cfg(unix)]
#[test]
fn inventory_filter_offers_the_session_group_only_with_a_session_host_and_filters_by_it() {
    let (temp, home, config) = open_session_fixture("");
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: ● core"],
                b"f".to_vec(),
            ),
            (
                vec!["Session", "pair: open 1", "pair: none 1"],
                b"jjj ".to_vec(),
            ),
            (
                vec!["FILTER · 1 of 2 rows", "filter: session open"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 of 2 rows", "pair: ● core", "absent: other"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

/// Outside raw mode Ctrl+s is the terminal's XOFF and never reaches the inventory.
#[cfg(unix)]
#[test]
fn inventory_ctrl_s_arrives_in_raw_mode_and_toggles_the_open_sessions_filter() {
    let (temp, home, config) = open_session_fixture("");
    let (mut command, _) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: ● core"],
                b"\x13".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 of 2 rows",
                    "filter: session open",
                    "pair: ● core",
                    "absent: other",
                ],
                b"f".to_vec(),
            ),
            // The popup shows the same state.
            (
                vec!["FILTER · 1 of 2 rows", "[x] open", "[ ] none"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 of 2 rows", "absent: Filter"],
                b"\x13".to_vec(),
            ),
            (
                vec!["NORMAL · 2 rows", "absent: filter:", "other"],
                b"\x10".to_vec(),
            ),
            // The palette lists the filter with its key and runs it.
            (vec!["Actions ·", "> █"], b"only open".to_vec()),
            (
                vec![
                    "> only open█",
                    "▸ Only open sessions",
                    "pair: sessions Ctrl+s",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 of 2 rows",
                    "filter: session open",
                    "absent: Actions ·",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        170,
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_d_toggles_the_dirty_filter() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning"],
                b"\x04".to_vec(),
            ),
            (
                vec!["NORMAL · 2 of 5 rows", "filter: dirty", "absent: theme"],
                b"f".to_vec(),
            ),
            (
                vec!["FILTER · 2 of 5 rows", "[x] dirty", "[ ] clean"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 2 of 5 rows", "absent: Filter"],
                b"\x04".to_vec(),
            ),
            (
                vec!["NORMAL · 5 rows", "absent: filter:", "theme"],
                b"q".to_vec(),
            ),
        ],
        32,
        170,
    );
}

/// Each Esc waits for the screen it changes: two ESC bytes in a row read as one Alt chord.
#[cfg(unix)]
#[test]
fn inventory_esc_clears_the_marks_then_the_search_then_nothing_and_only_q_quits() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning"],
                b"/api\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "/ api"], b" ".to_vec()),
            (vec!["1 marked"], b"\x1b".to_vec()),
            // The marks go first; the search stays.
            (
                vec!["NORMAL · 1 row", "/ api", "absent: marked"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 5 rows", "absent: / api"], b"\r".to_vec()),
            (vec!["Open session unavailable"], b"\x1b".to_vec()),
            // With neither, Esc only clears the status line and the inventory stays open.
            (
                vec!["NORMAL · 5 rows", "absent: Open session unavailable"],
                b"q".to_vec(),
            ),
        ],
        32,
        140,
    );
}

#[cfg(unix)]
#[test]
fn inventory_p_opens_problems_and_says_why_without_any() {
    let (_temp, home, config) = filter_fixture("");
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b"p".to_vec()),
            (
                vec!["Problems unavailable: none", "NORMAL · 5 rows"],
                b"q".to_vec(),
            ),
        ],
        32,
        140,
    );

    let fixture = RemoteFixture::new();
    fixture.bitbucket.fail.store(true, Ordering::Relaxed);
    run_inventory_pty_with_exit(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec!["NORMAL · 5 rows · 1 problem", "bitbucket.org: failed"],
                b"p".to_vec(),
            ),
            (
                vec!["PROBLEMS · 5 rows · 1 problem", "bitbucket request failed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 5 rows", "absent: PROBLEMS"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_r_refreshes_every_enabled_provider_and_retries_the_failed_one() {
    let fixture = RemoteFixture::new();
    fixture.bitbucket.fail.store(true, Ordering::Relaxed);
    let mut before = (0, 0);
    run_inventory_pty_with_exit(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec![
                    "NORMAL · 5 rows · 1 problem",
                    "github.com: ready, 3 candidates",
                    "bitbucket.org: failed",
                ],
                vec![0x12],
            ),
            (
                vec![
                    "NORMAL · 6 rows · 1 problem",
                    "bitbucket.org: ready, 1 candidate",
                    "github.com: ready, 3 candidates",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 0 {
                fixture.bitbucket.fail.store(false, Ordering::Relaxed);
                before = (fixture.gh_requests(), fixture.bitbucket.requests());
            }
        },
    );
    // A fetch of github.com runs `gh` twice; one of bitbucket.org asks twice, or once when it
    // fails.
    assert_eq!(before, (2, 1));
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 3)
    );
}

#[cfg(unix)]
#[test]
fn inventory_t_toggles_worktree_rows_remotes_and_archived_repositories() {
    let fixture = RemoteFixture::new();
    run_inventory_pty_actions(
        &mut fixture.command(&["tui"]),
        &[
            (
                vec!["NORMAL", "absent: Scanning", "remote off"],
                b"t".to_vec(),
            ),
            (
                vec![
                    "TOGGLE",
                    "Toggle display",
                    "w [ ] Worktree rows",
                    "r [ ] Remotes",
                    "a [ ] Archived repositories",
                    "needs Remotes",
                    "Space tick · Esc close",
                    "Worktree rows off · Remotes off · Archived repositories off",
                ],
                b"a".to_vec(),
            ),
            (
                vec!["Archived repositories unavailable: needs Remotes"],
                b"r".to_vec(),
            ),
            (
                vec![
                    "r [x] Remotes",
                    "Worktree rows off · Remotes on · Archived repositories off",
                    "absent: needs Remotes",
                ],
                b"a".to_vec(),
            ),
            (
                vec![
                    "a [x] Archived repositories",
                    "Worktree rows off · Remotes on · Archived repositories on",
                ],
                b"w".to_vec(),
            ),
            (
                vec![
                    "w [x] Worktree rows",
                    "Worktree rows on · Remotes on · Archived repositories on",
                ],
                // Space ticks the line under the cursor.
                b"j ".to_vec(),
            ),
            (
                vec![
                    "r [ ] Remotes",
                    "Worktree rows on · Remotes off · Archived repositories on",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "absent: Toggle display", "remote off"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_s_says_why_it_does_nothing_without_a_session_host() {
    let (_temp, home, config) = filter_fixture("");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 5 rows", "absent: Scanning", "absent: sessions"],
                b"\x13".to_vec(),
            ),
            (
                vec![
                    "Open sessions unavailable: no [session] section in the configuration",
                    "NORMAL · 5 rows",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        140,
    );
}

#[cfg(unix)]
#[test]
fn inventory_open_sessions_key_can_be_rebound_and_a_taken_ctrl_o_keeps_the_config_loading() {
    let (temp, home, config) =
        open_session_fixture("[inventory.keys.normal]\nopen_sessions = [\"O\"]\n");
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    // The default key is dead: only `O` filters.
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: ● core"],
                b"\x0fO".to_vec(),
            ),
            (
                vec!["NORMAL · 1 of 2 rows", "filter: session open"],
                b"q".to_vec(),
            ),
        ],
        32,
        140,
    );

    let (_temp, home, config) = filter_fixture("[inventory.keys.normal]\nrefresh = [\"Ctrl+o\"]\n");
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 5 rows", "absent: Scanning"], b"?".to_vec()),
            (
                vec!["Keyboard / effective bindings", "pair: Ctrl+o refresh"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Keyboard /"], b"q".to_vec()),
        ],
        32,
        140,
    );
}

fn output(command: &mut Command) -> std::process::Output {
    command.output().unwrap()
}

#[cfg(unix)]
static TRANSCRIPT_ID: AtomicU64 = AtomicU64::new(1);
static TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// A fresh directory named by digits under a fixed base. A path search sees a path outside home
/// in full, so a fixture path must not spell a test's query by chance, whatever TMPDIR or a random
/// name holds.
fn temp_dir() -> tempfile::TempDir {
    let name = format!(
        "{}-{}",
        std::process::id(),
        TEMP_ID.fetch_add(1, Ordering::Relaxed)
    );
    tempfile::Builder::new()
        .prefix(&name)
        .rand_bytes(0)
        .tempdir_in("/tmp")
        .unwrap()
}

/// Gives a directory made unreadable by a test its mode back, so the tempdir can drop it.
#[cfg(unix)]
struct RestoreMode(std::path::PathBuf);

#[cfg(unix)]
impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
fn run_inventory_pty_with_size(
    command: &mut Command,
    waits: &[&str],
    input: &[u8],
    rows: u16,
    cols: u16,
) -> String {
    run_inventory_pty_actions(command, &[(waits.to_vec(), input.to_vec())], rows, cols)
}

#[cfg(unix)]
fn run_inventory_pty_actions(
    command: &mut Command,
    actions: &[(Vec<&str>, Vec<u8>)],
    rows: u16,
    cols: u16,
) -> String {
    run_inventory_pty_actions_with_hook(command, actions, rows, cols, |_| {})
}

#[cfg(unix)]
fn run_inventory_pty_actions_with_hook(
    command: &mut Command,
    actions: &[(Vec<&str>, Vec<u8>)],
    rows: u16,
    cols: u16,
    before_action: impl FnMut(usize),
) -> String {
    run_inventory_pty_with_exit(command, actions, rows, cols, 0, before_action)
}

#[cfg(unix)]
fn run_inventory_pty_with_exit(
    command: &mut Command,
    actions: &[(Vec<&str>, Vec<u8>)],
    rows: u16,
    cols: u16,
    expected_exit: i32,
    mut before_action: impl FnMut(usize),
) -> String {
    run_inventory_pty_with_exit_observing(
        command,
        actions,
        rows,
        cols,
        expected_exit,
        |action, _, _| before_action(action),
    )
}

#[cfg(unix)]
fn run_inventory_pty_with_exit_observing(
    command: &mut Command,
    actions: &[(Vec<&str>, Vec<u8>)],
    rows: u16,
    cols: u16,
    expected_exit: i32,
    mut before_action: impl FnMut(usize, &mut fs::File, &str),
) -> String {
    let winsize = rustix_openpty::rustix::termios::Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let pty = rustix_openpty::openpty(None, Some(&winsize)).unwrap();
    let writer = fs::File::from(pty.controller);
    let before = rustix_openpty::rustix::termios::tcgetattr(&writer).unwrap();
    let flags = rustix::fs::fcntl_getfl(&writer).unwrap();
    rustix::fs::fcntl_setfl(&writer, flags | rustix::fs::OFlags::NONBLOCK).unwrap();
    let terminal = fs::File::from(pty.user);
    command
        .env("TERM", "xterm-256color")
        .stdin(Stdio::from(terminal.try_clone().unwrap()))
        .stdout(Stdio::from(terminal.try_clone().unwrap()))
        .stderr(Stdio::from(terminal));
    // SAFETY: the child only calls async-signal-safe libc functions before exec.
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = PtyChild {
        process: command.spawn().unwrap(),
        controller: Some(writer),
        abandoned: false,
    };
    let writer = child.controller.as_mut().unwrap();
    // Covers the whole action script and has to hold in a parallel suite on a loaded machine.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut bytes = Vec::new();
    let mut transcript = String::new();
    let mut action_index = 0;
    loop {
        let size = rustix_openpty::rustix::termios::tcgetwinsize(&writer).unwrap();
        let (rows, cols) = (size.ws_row, size.ws_col);
        if Instant::now() >= deadline {
            let stuck = child
                .kill_and_reap()
                .err()
                .map(|stuck| format!("; {stuck}"))
                .unwrap_or_default();
            retain_transcript(&transcript, rows, cols);
            panic!(
                "inventory PTY timed out at action {action_index}{stuck}; transcript retained:\n{transcript}"
            );
        }
        read_pty(writer, &mut bytes);
        transcript = String::from_utf8_lossy(&bytes).into_owned();
        let completed_frame = transcript
            .rfind("\x1b[0m")
            .map(|end| &transcript[..end + "\x1b[0m".len()])
            .unwrap_or_default();
        if let Some((waits, input)) = actions.get(action_index)
            && waits.iter().all(|text| {
                if let Some(repository) = text.strip_prefix("selected: ") {
                    highlighted_inventory_row(
                        completed_frame,
                        rows as usize,
                        cols as usize,
                        repository,
                    )
                    .is_some()
                } else if let Some(pair) = text.strip_prefix("pair: ") {
                    screen_has_pair(
                        &screen_text(completed_frame, rows as usize, cols as usize),
                        pair,
                    )
                } else if let Some(under) = text.strip_prefix("cursor: ") {
                    reversed_runs(completed_frame, rows as usize, cols as usize)
                        .iter()
                        .any(|run| run == under)
                } else if let Some(absent) = text.strip_prefix("absent: ") {
                    !screen_text(completed_frame, rows as usize, cols as usize).contains(absent)
                } else if let Some(printed) = text.strip_prefix("printed: ") {
                    // Also what lager prints after it restored the terminal.
                    transcript.contains(printed)
                } else {
                    screen_text(completed_frame, rows as usize, cols as usize).contains(text)
                }
            })
        {
            before_action(action_index, writer, completed_frame);
            writer.write_all(input).unwrap();
            writer.flush().unwrap();
            action_index += 1;
        }
        if let Some(status) = child.process.try_wait().unwrap() {
            let after = rustix_openpty::rustix::termios::tcgetattr(&writer).unwrap();
            retain_transcript(&transcript, rows, cols);
            assert_eq!(
                action_index,
                actions.len(),
                "child exited before all actions:\n{transcript}"
            );
            read_pty(writer, &mut bytes);
            transcript = String::from_utf8_lossy(&bytes).into_owned();
            assert_eq!(status.code(), Some(expected_exit), "{transcript}");
            assert_eq!(
                termios_fingerprint(&before),
                termios_fingerprint(&after),
                "normal quit did not restore termios:\n{transcript}"
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    transcript
}

#[cfg(unix)]
const PTY_REAP_GRACE: Duration = Duration::from_secs(2);

#[cfg(unix)]
struct PtyChild {
    process: std::process::Child,
    controller: Option<fs::File>,
    abandoned: bool,
}

#[cfg(unix)]
impl PtyChild {
    fn kill_and_reap(&mut self) -> Result<(), String> {
        let _ = self.process.kill();
        // macOS drains the controlling terminal while a killed session leader exits, so an
        // open, unread controller holds it in exit state E until the controller closes.
        self.controller = None;
        let reaped = self.reap_within(PTY_REAP_GRACE);
        self.abandoned = reaped.is_err();
        reaped
    }

    fn reap_within(&mut self, grace: Duration) -> Result<(), String> {
        let deadline = Instant::now() + grace;
        loop {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "PTY child pid {} did not exit within {grace:?} while being reaped",
                    self.process.id()
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(unix)]
impl Drop for PtyChild {
    fn drop(&mut self) {
        if self.abandoned {
            return;
        }
        if let Err(stuck) = self.kill_and_reap() {
            if std::thread::panicking() {
                eprintln!("{stuck}");
            } else {
                panic!("{stuck}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn pty_reap_gives_up_on_a_stuck_child_and_names_it() {
    let mut child = PtyChild {
        process: Command::new("sleep").arg("30").spawn().unwrap(),
        controller: None,
        abandoned: false,
    };
    let pid = child.process.id();
    let started = Instant::now();
    let stuck = child.reap_within(Duration::from_millis(300)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2), "{stuck}");
    assert!(stuck.contains(&format!("pid {pid} ")), "{stuck}");
    child.kill_and_reap().unwrap();
}

#[cfg(unix)]
fn resize_pty(terminal: &fs::File, rows: u16, cols: u16) {
    rustix_openpty::rustix::termios::tcsetwinsize(
        terminal,
        rustix_openpty::rustix::termios::Winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
}

#[cfg(unix)]
fn read_pty(reader: &mut fs::File, bytes: &mut Vec<u8>) {
    let mut buffer = [0; 4096];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => bytes.extend_from_slice(&buffer[..length]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.raw_os_error() == Some(5) =>
            {
                break;
            }
            Err(error) => panic!("read inventory PTY: {error}"),
        }
    }
}

#[cfg(unix)]
fn termios_fingerprint(termios: &rustix_openpty::rustix::termios::Termios) -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}",
        termios.input_modes,
        termios.output_modes,
        termios.control_modes,
        termios.local_modes,
        termios.special_codes,
        termios.input_speed(),
        termios.output_speed()
    )
}

#[cfg(unix)]
fn wait_for_file(path: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        path.exists(),
        "expected work marker was not created: {}",
        path.display()
    );
}

#[cfg(unix)]
struct FixtureProcesses(std::path::PathBuf);

#[cfg(unix)]
impl FixtureProcesses {
    fn pids(&self) -> Vec<rustix::process::Pid> {
        fs::read_to_string(&self.0)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok().and_then(rustix::process::Pid::from_raw))
            .collect()
    }

    fn assert_running(&self) {
        wait_for_file(&self.0);
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.pids().len() != 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let pids = self.pids();
        assert_eq!(pids.len(), 2, "wrapper and descendant must be recorded");
        for pid in pids {
            assert!(
                rustix::process::test_kill_process(pid).is_ok(),
                "{pid:?} is not running"
            );
        }
    }

    fn assert_reaped_by(&self, deadline: Instant) {
        let pids = self.pids();
        while pids
            .iter()
            .any(|pid| rustix::process::test_kill_process(*pid).is_ok())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            Instant::now() < deadline,
            "cancellation exceeded two seconds"
        );
        for pid in pids {
            assert_eq!(
                rustix::process::test_kill_process(pid),
                Err(rustix::io::Errno::SRCH)
            );
        }
    }
}

#[cfg(unix)]
impl Drop for FixtureProcesses {
    fn drop(&mut self) {
        for pid in self.pids() {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
}

/// The mark gutter before every repository name: unmarked or marked.
const MARK_SLOTS: [char; 2] = [' ', '▌'];

/// The table's rows without the owner column, so a row reads repository, local, branch,
/// status, registration at the full grid; hidden columns are missing from the row.
#[cfg(unix)]
fn inventory_rows(screen: &str) -> Vec<Vec<String>> {
    let (headings, rows) = inventory_grid(screen);
    let owner = headings.iter().position(|heading| heading == "owner");
    rows.into_iter()
        .map(|mut row| {
            if let Some(owner) = owner {
                row.remove(owner);
            }
            row
        })
        .collect()
}

/// Splits table rows at the column header offsets and returns the headings with the rows;
/// rows end at the first line without a mark slot or with a popup border. The repository
/// cell starts after the mark slot.
#[cfg(unix)]
fn inventory_grid(screen: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let lines = screen.lines().collect::<Vec<_>>();
    let Some(header) = lines
        .iter()
        .position(|line| line.trim_start().starts_with("repository") && line.contains("status"))
    else {
        return (Vec::new(), Vec::new());
    };
    let headings = lines[header]
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut offsets = Vec::new();
    let mut from = 0;
    for heading in lines[header].split_whitespace() {
        let start = lines[header][from..].find(heading).unwrap() + from;
        offsets.push(start);
        from = start + heading.len();
    }
    let cell = |line: &str, column: usize| {
        let characters = line.chars().collect::<Vec<_>>();
        if column == 0 && characters.len() > 3 {
            let slot = characters[2];
            assert!(MARK_SLOTS.contains(&slot), "mark slot {slot:?}: {line}");
        }
        let start = if column == 0 { 3 } else { offsets[column] };
        let end = offsets.get(column + 1).copied().unwrap_or(characters.len());
        characters[start.min(characters.len())..end.min(characters.len())]
            .iter()
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let rows = lines[header + 1..]
        .iter()
        .take_while(|line| {
            let characters = line.chars().collect::<Vec<_>>();
            characters.len() > 3
                && characters[..2] == [' ', ' ']
                && MARK_SLOTS.contains(&characters[2])
                && characters[3..].iter().any(|character| *character != ' ')
                && !line.contains(['│', '┌', '└', '├'])
        })
        .map(|line| {
            (0..offsets.len())
                .map(|column| cell(line, column))
                .collect()
        })
        .collect();
    (headings, rows)
}

#[cfg(unix)]
fn retain_transcript(transcript: &str, rows: u16, cols: u16) {
    let sequence = TRANSCRIPT_ID.fetch_add(1, Ordering::Relaxed);
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/inventory-e2e-transcripts");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join(format!("{sequence}.raw")), transcript).unwrap();
    fs::write(
        directory.join(format!("{sequence}.screen")),
        screen_text(transcript, rows as usize, cols as usize),
    )
    .unwrap();
}

#[cfg(unix)]
fn shell_word(path: &std::path::Path) -> String {
    format!(
        "'{}'",
        path.display().to_string().replace('\'', "'\\\"'\\\"'")
    )
}

fn init_repo(path: &std::path::Path, origin: &str, clean: bool) {
    fs::create_dir_all(path).unwrap();
    run_git(path, &["init", "-q"]);
    run_git(path, &["checkout", "-qb", "main"]);
    run_git(path, &["config", "user.email", "lager@example.invalid"]);
    run_git(path, &["config", "user.name", "lager"]);
    run_git(path, &["remote", "add", "origin", origin]);
    fs::write(path.join("README"), "initial\n").unwrap();
    run_git(path, &["add", "README"]);
    run_git(path, &["commit", "-qm", "initial"]);
    if !clean {
        fs::write(path.join("README"), "modified\n").unwrap();
    }
}

fn init_repo_without_origin(path: &std::path::Path) {
    fs::create_dir_all(path).unwrap();
    run_git(path, &["init", "-q"]);
    run_git(path, &["checkout", "-qb", "main"]);
    run_git(path, &["config", "user.email", "lager@example.invalid"]);
    run_git(path, &["config", "user.name", "lager"]);
    fs::write(path.join("README"), "local\n").unwrap();
    run_git(path, &["add", "README"]);
    run_git(path, &["commit", "-qm", "initial"]);
}

fn run_git(directory: &std::path::Path, args: &[&str]) {
    // Fixture commits otherwise spawn a detached `git maintenance run` that outlives this call.
    let output = std::process::Command::new("git")
        .current_dir(directory)
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn highlighted_inventory_row(
    input: &str,
    rows: usize,
    cols: usize,
    repository: &str,
) -> Option<String> {
    let repository = repository.chars().collect::<Vec<_>>();
    styled_screen(input, rows, cols)
        .into_iter()
        .find_map(|line| {
            let start = line.windows(repository.len()).position(|cells| {
                cells
                    .iter()
                    .map(|(character, _)| *character)
                    .eq(repository.iter().copied())
            })?;
            let selected = line[start..start + repository.len()]
                .iter()
                .all(|(_, reversed)| *reversed);
            let text = |from: usize, to: usize| {
                line[from..to]
                    .iter()
                    .map(|(character, _)| *character)
                    .collect::<String>()
            };
            // The mark slot, then the session slot when sessions are shown.
            let slot = [3, 1].into_iter().find(|&width| {
                start >= width
                    && MARK_SLOTS.contains(&line[start - width].0)
                    && (width == 1 || ["  ", "● "].contains(&text(start - 2, start).as_str()))
            });
            let fixed_mark_slot = slot.is_some_and(|width| {
                line[start - width..start]
                    .iter()
                    .all(|(_, reversed)| *reversed)
            });
            (selected && fixed_mark_slot).then(|| {
                line.into_iter()
                    .map(|(character, _)| character)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
        })
}

/// Matches a key/label or field/value pair as adjacent words on one screen line, whatever
/// column padding or box border separates them.
fn screen_has_pair(screen: &str, pair: &str) -> bool {
    let (first, second) = pair.rsplit_once(' ').expect("pair has two words");
    screen.lines().any(|line| {
        line.split_whitespace()
            .filter(|word| *word != "│")
            .collect::<Vec<_>>()
            .windows(2)
            .any(|words| words == [first, second])
    })
}

fn screen_text(input: &str, rows: usize, cols: usize) -> String {
    styled_screen(input, rows, cols)
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|(character, _)| character)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The runs of reversed cells on each row; a text cursor inside a field is a run of its own.
fn reversed_runs(input: &str, rows: usize, cols: usize) -> Vec<String> {
    let mut runs = Vec::new();
    for line in styled_screen(input, rows, cols) {
        let mut run = String::new();
        for (character, reversed) in line {
            if reversed {
                run.push(character);
            } else if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            runs.push(run);
        }
    }
    runs
}

fn styled_screen(input: &str, rows: usize, cols: usize) -> Vec<Vec<(char, bool)>> {
    styled_cells(input, rows, cols)
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|(character, reversed, _)| (character, reversed))
                .collect()
        })
        .collect()
}

/// Each cell as its character, whether it is reversed and whether it has a background color.
fn styled_cells(input: &str, rows: usize, cols: usize) -> Vec<Vec<(char, bool, bool)>> {
    let mut screen = vec![vec![(' ', false, false); cols]; rows];
    let (mut row, mut col) = (0usize, 0usize);
    let (mut reversed, mut background) = (false, false);
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            let mut code = String::new();
            for next in chars.by_ref() {
                let done = next.is_ascii_alphabetic() || next == '~';
                code.push(next);
                if done {
                    break;
                }
            }
            let command = code.chars().last().unwrap_or('m');
            let args = &code[..code.len().saturating_sub(1)];
            match command {
                'H' | 'f' => {
                    let mut parts = args
                        .split(';')
                        .filter_map(|part| part.trim_start_matches('?').parse::<usize>().ok());
                    row = parts
                        .next()
                        .unwrap_or(1)
                        .saturating_sub(1)
                        .min(rows.saturating_sub(1));
                    col = parts
                        .next()
                        .unwrap_or(1)
                        .saturating_sub(1)
                        .min(cols.saturating_sub(1));
                }
                'J' if args.ends_with('2') || args.is_empty() => {
                    for line in &mut screen {
                        line.fill((' ', false, false));
                    }
                    row = 0;
                    col = 0;
                }
                'K' if row < rows => {
                    for cell in &mut screen[row][col..] {
                        *cell = (' ', false, false);
                    }
                }
                'm' => {
                    let mut codes = args.split(';').map(|code| code.parse().unwrap_or(0));
                    while let Some(code) = codes.next() {
                        match code {
                            0 => (reversed, background) = (false, false),
                            7 => reversed = true,
                            27 => reversed = false,
                            40..=47 | 100..=107 => background = true,
                            49 => background = false,
                            // An indexed or RGB color: its arguments are no codes of their own.
                            38 | 48 => {
                                let arguments = if codes.next() == Some(5) { 1 } else { 3 };
                                codes.by_ref().take(arguments).for_each(drop);
                                background |= code == 48;
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        } else if ch == '\n' {
            row = (row + 1).min(rows.saturating_sub(1));
            col = 0;
        } else if ch == '\r' {
            col = 0;
        } else if !ch.is_control() && row < rows && col < cols {
            screen[row][col] = (ch, reversed, background);
            col = (col + 1).min(cols.saturating_sub(1));
        }
    }
    screen
}

/// `home/repos/org/core` with an origin and no linked worktree; returns home, config, core.
#[cfg(unix)]
fn worktree_fixture(
    temp: &std::path::Path,
    settings: &str,
) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let home = temp.join("home");
    let config = temp.join("config.toml");
    fs::create_dir_all(temp).unwrap();
    fs::write(&config, format!("root = \"repos\"\n{settings}")).unwrap();
    let core = home.join("repos/org/core");
    tracked_repo(&core, "git@github.com:org/core.git");
    (home, config, core)
}

/// Adds `core.worktrees/<name>` beside the primary through Git itself.
#[cfg(unix)]
fn linked_worktree(core: &std::path::Path, name: &str, args: &[&str]) -> std::path::PathBuf {
    let path = core.parent().unwrap().join("core.worktrees").join(name);
    let mut command = vec!["worktree", "add", "-q"];
    command.extend(args);
    command.push(path.to_str().unwrap());
    run_git(core, &command);
    path
}

#[cfg(unix)]
fn git_stdout(directory: &std::path::Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(directory)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[cfg(unix)]
const POPUP_READY: [&str; 3] = ["NORMAL · 1 row", "absent: Scanning", "selected: core"];
#[cfg(unix)]
const POPUP_FOOTER: &str = "c create · d delete · y yank · / filter · Ctrl+r fetch · Esc close";

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_lists_every_working_tree_and_copies_the_selected_path() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);
    // Created outside Lager with a control character in its directory name.
    let odd = linked_worktree(&core, "odd\tname", &["-b", "odd"]);
    let pinned = linked_worktree(&core, "pinned", &["--detach"]);
    run_git(
        &core,
        &[
            "worktree",
            "lock",
            "--reason",
            "reviewing on\tlaptop",
            pinned.to_str().unwrap(),
        ],
    );
    let review = linked_worktree(&core, "review-41", &["-b", "feature/login"]);
    fs::write(review.join("README"), "modified\n").unwrap();
    fs::write(review.join("notes"), "untracked\n").unwrap();
    let spike = home.join("scratch/core-spike");
    run_git(
        &core,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "dev/spike",
            spike.to_str().unwrap(),
        ],
    );
    fs::remove_dir_all(&spike).unwrap();
    let detached = format!(
        "detached {}",
        git_stdout(&core, &["rev-parse", "--short=7", "HEAD"])
    );
    let tools = temp.path().join("tools");
    let copied = temp.path().join("copied");
    desktop_stubs(
        &tools,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(&copied)),
    );
    fs::write(&copied, "").unwrap();

    let mut values = Vec::new();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec![
                    "WORKTREES · 1 row",
                    "Worktrees / core",
                    "absent: linked worktrees",
                    "pair: ~/repos/org/core main",
                    "primary · clean",
                    "pair: ~/repos/org/core.worktrees/hotfix hotfix",
                    "pair: hotfix clean",
                    "pair: ~/repos/org/core.worktrees/odd\\tname odd",
                    "pair: ~/repos/org/core.worktrees/pinned detached",
                    &detached,
                    "locked: reviewing on\\tlaptop",
                    "pair: ~/repos/org/core.worktrees/review-41 feature/login",
                    "1 modified, 1 untracked",
                    "pair: ~/scratch/core-spike dev/spike",
                    "prunable: gitdir file points",
                    "absent: primary checkout",
                    POPUP_FOOTER,
                    "No active operation",
                ],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete unavailable: the primary checkout is removed from the table, not here",
                    "Worktrees / core",
                    "absent: Delete ·",
                ],
                b"jy".to_vec(),
            ),
            (
                vec!["Copied path of hotfix", "absent: removes it after"],
                b"jy".to_vec(),
            ),
            (vec!["Copied path of odd\\tname"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if matches!(action, 3 | 4) {
                values.push(fs::read(&copied).unwrap());
            }
        },
    );
    // The clipboard gets the original bytes, the tab included.
    assert_eq!(
        values,
        [&hotfix, &odd].map(|path| fs::canonicalize(path)
            .unwrap()
            .as_os_str()
            .as_encoded_bytes()
            .to_vec())
    );

    // 80×24: every working tree, the hints and the status line stay on screen.
    let mut list = String::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec![
                    "Worktrees / core",
                    "primary · clean",
                    "odd\\tname",
                    "pair: hotfix clean",
                    &detached,
                    "feature/login",
                    "1 modified, 1 untracked",
                    "core-spike",
                    "prunable",
                    POPUP_FOOTER,
                    "No active operation",
                ],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete unavailable: the primary checkout is removed from the table, not here",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        0,
        |action, _, frame| {
            if action == 1 {
                list = frame.to_owned();
            }
        },
    );
    let screen = screen_text(&list, 24, 80);
    let lines = screen.split('\n').collect::<Vec<_>>();
    let body = lines
        .iter()
        .map(|line| line.split('│').nth(1).unwrap_or_default().trim())
        .collect::<Vec<_>>();
    assert!(body.contains(&POPUP_FOOTER), "{screen}");
    // The column heading follows the tab row directly: no sentence above the list.
    let title = body
        .iter()
        .position(|line| line.starts_with("Worktrees / core"))
        .unwrap();
    assert!(body[title + 2].starts_with("[Worktrees]"), "{screen}");
    assert!(body[title + 4].starts_with("path "), "{screen}");
    assert_eq!(lines[23], "", "{screen}");
    assert!(
        styled_screen(&list, 24, 80)[23]
            .iter()
            .all(|(_, reversed)| *reversed),
        "the empty hint bar stays a bar:\n{screen}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_adds_a_worktree_through_input_and_plan() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let created = core.parent().unwrap().join("core.worktrees/fix");

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (vec!["Worktrees / core", "primary · clean"], b"c".to_vec()),
            (
                vec![
                    "INPUT · 1 row",
                    "Add worktree / core",
                    "Enter preview · Esc back",
                    "No active operation",
                    "absent: Worktree name",
                    "absent: Letters, digits",
                    "absent: Nothing is created yet",
                    "absent: Preview plan",
                    "absent: Cancel",
                ],
                b"a/b\r".to_vec(),
            ),
            (
                vec!["Rejected: NAME is one path component", "absent: / plan"],
                b"\x7f\x7f\x7fa..b\r".to_vec(),
            ),
            // Git's own answer to a name it refuses never reaches the screen.
            (
                vec!["Rejected: invalid branch name: a..b", "absent: / plan"],
                b"\x7f\x7f\x7f\x7ffix\r".to_vec(),
            ),
            (
                vec![
                    "CONFIRM · 1 row",
                    "Add worktree / plan",
                    "pair: path ~/repos/org/core.worktrees/fix",
                    "pair: branch fix",
                    "fix · new, at ",
                    "Create worktree",
                    "absent: default",
                    "Back to name",
                    "absent: copies no files",
                    "absent: Open session",
                    "j/k select · Enter choose · Esc back",
                    "No active operation",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Created worktree ~/repos/org/core.worktrees/fix on new branch fix",
                    "WORKTREES · 1 row",
                    "pair: ~/repos/org/core.worktrees/fix fix",
                    "absent: Add worktree",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(
        transcript.contains("Preparing worktree (new branch 'fix')"),
        "{transcript}"
    );
    assert!(!transcript.contains("fatal:"), "{transcript}");
    assert_screen_left(&transcript);
    assert_eq!(
        git_stdout(&created, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "fix"
    );

    // New refuses a name whose branch exists; Local checks that branch out, and
    // `worktree_path` places it.
    let (home, config, core) = worktree_fixture(
        &temp.path().join("placed"),
        "worktree_path = \"~/wt/{relative}.worktrees/{name}\"\n",
    );
    run_git(&core, &["branch", "topic"]);
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wc".to_vec()),
            (vec!["Add worktree / core"], b"topic\r".to_vec()),
            (
                vec![
                    "Rejected: branch topic exists; pick it on Local",
                    "absent: / plan",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree cancelled · nothing changed", "[Worktrees]"],
                b"]".to_vec(),
            ),
            (
                vec!["[Local]", "2 local branches", "primary", "topic"],
                b"/top".to_vec(),
            ),
            (vec!["/ top█", "absent: primary"], b"\rw".to_vec()),
            (
                vec![
                    "Add worktree / plan",
                    "pair: name topic",
                    "pair: path ~/wt/org/core.worktrees/topic",
                    "pair: branch topic",
                    "existing",
                    "Change name",
                    "Back to branches",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Created worktree ~/wt/org/core.worktrees/topic on branch topic",
                    "pair: ~/wt/org/core.worktrees/topic topic",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
    assert_eq!(
        git_stdout(
            &home.join("wt/org/core.worktrees/topic"),
            &["rev-parse", "--abbrev-ref", "HEAD"]
        ),
        "topic"
    );
}

/// Points `refs/remotes/<remote_branch>` at a new commit that no local branch holds.
#[cfg(unix)]
fn remote_only_branch(core: &std::path::Path, remote_branch: &str) -> String {
    run_git(core, &["checkout", "-qb", "scratch"]);
    fs::write(core.join("remote-only"), remote_branch).unwrap();
    run_git(core, &["add", "remote-only"]);
    run_git(core, &["commit", "-qm", remote_branch]);
    let commit = git_stdout(core, &["rev-parse", "HEAD"]);
    run_git(
        core,
        &[
            "update-ref",
            &format!("refs/remotes/{remote_branch}"),
            &commit,
        ],
    );
    run_git(core, &["checkout", "-q", "main"]);
    run_git(core, &["branch", "-qD", "scratch"]);
    commit
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_switches_tabs_and_refuses_a_checked_out_branch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    linked_worktree(&core, "wildcards", &["-b", "fix/wildcards"]);
    run_git(&core, &["branch", "spike/tabs"]);
    run_git(
        &core,
        &[
            "update-ref",
            "refs/remotes/origin/fix/wildcards",
            "fix/wildcards",
        ],
    );

    let mut command = support::lager(&home, &config);
    command.arg("tui").env("NO_COLOR", "1");
    run_inventory_pty_actions(
        &mut command,
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec![
                    "Worktrees / core",
                    "[Worktrees]",
                    " Local ",
                    " Remote ",
                    "[ ] tabs",
                    "2 worktrees",
                    POPUP_FOOTER,
                ],
                b"]".to_vec(),
            ),
            (
                vec![
                    "BRANCHES · 1 row",
                    "Branches / core",
                    "[Local]",
                    "absent: [Worktrees]",
                    "3 local branches",
                    "pair: checked out",
                    "primary",
                    "core.worktrees/wildcards",
                    "spike/tabs",
                    "absent: / Filter",
                    LOCAL_FOOTER,
                ],
                b"]".to_vec(),
            ),
            (
                vec![
                    "[Remote]",
                    "absent: [Local]",
                    "never fetched",
                    "origin/main",
                    // Where the local branch is checked out is text, not only a dimmed row.
                    "main · same commit · primary",
                    "fix/wildcards · same commit · in core.worktrees/wildcards",
                    REMOTE_FOOTER,
                ],
                b"]".to_vec(),
            ),
            (
                vec![
                    "Worktrees / core",
                    "WORKTREES · 1 row",
                    "[Worktrees]",
                    "absent: [Remote]",
                ],
                b"[".to_vec(),
            ),
            (vec!["[Remote]"], b"[/wild\rw".to_vec()),
            (
                vec![
                    "! fix/wildcards is checked out in core.worktrees/wildcards",
                    "[Local]",
                    "/ wild",
                    "absent: spike/tabs",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_tab_key_rebound_to_a_letter_stays_text_on_new() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        "[inventory.keys.worktrees]\nnext_tab = [\"n\"]\n",
    );

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wc".to_vec()),
            (
                vec![
                    "Add worktree / core",
                    "Enter preview · Esc back",
                    "absent: tab",
                ],
                b"n".to_vec(),
            ),
            // `n` can be part of a NAME, so in the name field it is text.
            (vec!["Add worktree / core", "n█"], b"\x1b".to_vec()),
            (
                vec![
                    "Add worktree cancelled · nothing changed",
                    "[Worktrees]",
                    "[ n tabs",
                ],
                b"n".to_vec(),
            ),
            (vec!["[Local]"], b"n".to_vec()),
            (vec!["[Remote]", "absent: [Local]"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_name_field_edits_at_the_cursor() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let created = core.parent().unwrap().join("core.worktrees/fix");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wc".to_vec()),
            (vec!["Add worktree / core"], b"abcd".to_vec()),
            // Left, Left
            (vec!["abcd█"], b"\x1b[D\x1b[D".to_vec()),
            (vec!["abcd", "cursor: c", "absent: abcd█"], b"X".to_vec()),
            // Home
            (vec!["abXcd", "cursor: c"], b"\x1b[H".to_vec()),
            // Delete
            (vec!["cursor: a"], b"\x1b[3~".to_vec()),
            // End
            (
                vec!["bXcd", "cursor: b", "absent: abXcd"],
                b"\x1b[F".to_vec(),
            ),
            (vec!["bXcd█"], b" ef".to_vec()),
            // Alt+Left
            (vec!["bXcd ef█"], b"\x1b[1;3D".to_vec()),
            (vec!["cursor: e"], b"\x1bb".to_vec()),
            (vec!["cursor: b"], b"\x1bf".to_vec()),
            // Alt+Right
            (vec!["cursor:  "], b"\x1b[1;3C".to_vec()),
            // Ctrl+W
            (vec!["bXcd ef█"], b"\x17".to_vec()),
            // Alt+Backspace, which terminals send as Esc and DEL
            (vec!["bXcd █", "absent: ef"], b"\x1b\x7f".to_vec()),
            (vec!["absent: bXcd"], b"one two\x1b[D\x1b[D".to_vec()),
            // Ctrl+U
            (vec!["one two", "cursor: w"], b"\x15".to_vec()),
            (vec!["cursor: w", "absent: one two"], b"\x05".to_vec()),
            // Ctrl+E, then Ctrl+U from the end
            (vec!["wo█"], b"\x15".to_vec()),
            (vec!["absent: wo█"], "äö\x1b[Dx".as_bytes().to_vec()),
            // Ctrl+A
            (vec!["äxö", "cursor: ö"], b"\x01".to_vec()),
            (vec!["cursor: ä"], b"\x15\x05\x15fx\x1b[Di".to_vec()),
            (vec!["fix", "cursor: x", "absent: äxö"], b"\r".to_vec()),
            (
                vec!["Add worktree / plan", "pair: branch fix"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Created worktree ~/repos/org/core.worktrees/fix on new branch fix",
                    "WORKTREES · 1 row",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        git_stdout(&created, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "fix"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_filter_edits_at_the_cursor() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "topic"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w]".to_vec()),
            (vec!["[Local]", "topic"], b"/tpc\x1b[D\x1b[D".to_vec()),
            (vec!["cursor: p", "/ tpc"], b"o".to_vec()),
            (vec!["/ topc", "cursor: p"], b"\x1b[Ci".to_vec()),
            (vec!["/ topic", "cursor: c"], b"\x1b".to_vec()),
            (
                vec!["Branches / core", "[Local]", "absent: / topic"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_add_reference_and_search_edit_at_the_cursor() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), "");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"a".to_vec()),
            (
                vec!["ADD · 1 row", "URL or reference"],
                b"org/cre\x1b[D\x1b[Do".to_vec(),
            ),
            (
                vec!["org/core", "cursor: r", "absent: org/cre"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add cancelled · nothing changed", "NORMAL · 1 row"],
                b"/cre\x1b[D\x1b[Do".to_vec(),
            ),
            (
                vec!["SEARCH ·", "/ core", "selected: core"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "/ core"], b"q".to_vec()),
        ],
        24,
        80,
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_creates_a_tracking_worktree_from_a_remote_branch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let commit = remote_only_branch(&core, "origin/feat/session-tabs");
    // A local branch with the remote branch's name never stands in for a pick on Remote.
    run_git(&core, &["branch", "origin/feat/session-tabs"]);
    let created = core.parent().unwrap().join("core.worktrees/tabs");

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w]]".to_vec()),
            (
                vec!["[Remote]", "origin/feat/session-tabs", "origin/main"],
                b"/session\rw".to_vec(),
            ),
            (
                vec![
                    "CONFIRM · 1 row",
                    "Add worktree / plan",
                    "pair: name session-tabs",
                    "pair: path ~/repos/org/core.worktrees/session-tabs",
                    &format!(
                        "feat/session-tabs · new, at {} · tracking origin/feat/session-tabs",
                        &commit[..7]
                    ),
                    "Create worktree",
                    "Change name",
                    "Back to branches",
                ],
                b"jj\r".to_vec(),
            ),
            (vec!["[Remote]", "/ session"], b"w".to_vec()),
            (vec!["Add worktree / plan"], b"j\r".to_vec()),
            (
                vec!["INPUT · 1 row", "session-tabs█"],
                [&b"\x7f".repeat("session-tabs".len())[..], b"tabs\r"].concat(),
            ),
            (
                vec![
                    "Add worktree / plan",
                    "pair: name tabs",
                    "pair: path ~/repos/org/core.worktrees/tabs",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Created worktree ~/repos/org/core.worktrees/tabs on new branch feat/session-tabs, tracking origin/feat/session-tabs",
                    "WORKTREES · 1 row",
                    "pair: ~/repos/org/core.worktrees/tabs feat/session-tabs",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(!transcript.contains("fatal:"), "{transcript}");
    assert_eq!(
        git_stdout(&created, &["rev-parse", "--symbolic-full-name", "@{u}"]),
        "refs/remotes/origin/feat/session-tabs"
    );
    assert_eq!(git_stdout(&created, &["rev-parse", "HEAD"]), commit);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_fetches_each_remote_and_keeps_the_list_when_one_fails() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    // Every remote is a local path, so the fetch never reaches the network.
    let bare = temp.path().join("upstream.git");
    run_git(
        temp.path(),
        &["init", "-q", "--bare", bare.to_str().unwrap()],
    );
    run_git(&core, &["remote", "remove", "origin"]);
    run_git(
        &core,
        &["remote", "add", "upstream", bare.to_str().unwrap()],
    );
    let missing = temp.path().join("missing.git");
    run_git(
        &core,
        &["remote", "add", "broken", missing.to_str().unwrap()],
    );
    run_git(&core, &["push", "-q", "upstream", "main"]);
    let other = temp.path().join("other");
    run_git(
        temp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    run_git(&other, &["config", "user.email", "lager@example.invalid"]);
    run_git(&other, &["config", "user.name", "lager"]);
    run_git(&other, &["checkout", "-qb", "feat/fetched"]);
    fs::write(other.join("fetched"), "fetched\n").unwrap();
    run_git(&other, &["add", "fetched"]);
    run_git(&other, &["commit", "-qm", "fetched"]);
    run_git(&other, &["push", "-q", "origin", "feat/fetched"]);

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w]]".to_vec()),
            (
                vec![
                    "[Remote]",
                    "never fetched",
                    "upstream/main",
                    "absent: upstream/feat/fetched",
                ],
                b"\x12".to_vec(),
            ),
            (
                vec![
                    "! fetch broken failed: ",
                    "upstream/feat/fetched",
                    "upstream/main",
                    "last fetch ",
                    "fetch failed",
                    "absent: never fetched",
                    "[Remote]",
                ],
                b"w".to_vec(),
            ),
            // The fetched branch sorts first, and the selection stays on upstream/main.
            (
                vec![
                    "! main is checked out in core",
                    "absent: ! fetch broken",
                    "upstream/feat/fetched",
                    "absent: Add worktree / plan",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    // Git's own fetch output never reaches the terminal the inventory draws on.
    assert!(!transcript.contains("[new branch]"), "{transcript}");
    assert_eq!(
        git_stdout(&core, &["rev-parse", "refs/remotes/upstream/feat/fetched"]),
        git_stdout(&other, &["rev-parse", "HEAD"])
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_says_a_repository_without_remotes_has_nothing_to_fetch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["remote", "remove", "origin"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // Ctrl+r fetches from every tab.
            (POPUP_READY.to_vec(), b"w\x12".to_vec()),
            (
                vec!["! core has no remote to fetch", "[Worktrees]"],
                b"]]".to_vec(),
            ),
            (
                vec!["[Remote]", "no remotes", "No remote branches"],
                b"\x12".to_vec(),
            ),
            (
                vec!["! core has no remote to fetch", "No remote branches"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

/// `core.worktrees/draft` on branch `draft` with one modified and one untracked file.
#[cfg(unix)]
fn dirty_worktree(core: &std::path::Path) -> std::path::PathBuf {
    let draft = linked_worktree(core, "draft", &["-b", "draft"]);
    fs::write(draft.join("README"), "modified\n").unwrap();
    fs::write(draft.join("notes"), "untracked\n").unwrap();
    draft
}

#[cfg(unix)]
const LOSS_CONFIRMATION: [&str; 13] = [
    "DELETE · 1 row",
    "absent: Close session",
    "Delete · draft",
    "worktree of core",
    "[x] Worktree",
    "pair: Worktree core.worktrees/draft",
    "LOSSES",
    "~/repos/org/core.worktrees/draft",
    "1 modified file",
    "1 untracked file",
    "absent: Accept losing",
    "Space tick · Enter delete · Esc cancel",
    "absent: Worktrees / core",
];

/// A `git` that holds `worktree remove` until `release` exists, after writing `marker`.
#[cfg(unix)]
fn holding_worktree_remove(
    tools: &std::path::Path,
    marker: &std::path::Path,
    release: &std::path::Path,
) {
    fs::create_dir_all(tools).unwrap();
    support::write_stub(
        &tools.join("git"),
        &format!(
            "#!/bin/sh\ncase \" $* \" in\n*\" worktree remove \"*)\nprintf started > {}\nwhile [ ! -f {} ]; do /bin/sleep 0.02; done\n;;\nesac\nexec {} \"$@\"\n",
            shell_word(marker),
            shell_word(release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_worktree_removal_runs_in_the_job_popup_and_never_shows_the_plain_screen() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hot = linked_worktree(&core, "hot", &["-b", "hot"]);
    let tools = temp.path().join("tools");
    let (marker, release) = (temp.path().join("started"), temp.path().join("release"));
    holding_worktree_remove(&tools, &marker, &release);

    let transcript = run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec!["pair: ~/repos/org/core.worktrees/hot hot"],
                b"jd".to_vec(),
            ),
            (vec!["Delete · hot", "[x] Worktree"], b"\r".to_vec()),
            // Git holds the removal: the popup shows the running step over the inventory.
            (
                vec![
                    "JOB",
                    "Delete worktree · hot",
                    "0 / 1",
                    "▸ remove ~/repos/org/core.worktrees/hot  removing",
                    "Removing worktree ~/repos/org/core.worktrees/hot…",
                    "absent: NORMAL",
                    "absent: Worktrees /",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["! Delete worktree finishes once Git has removed it"],
                Vec::new(),
            ),
            (
                vec![
                    "RESULTS",
                    "Removed worktree ~/repos/org/core.worktrees/hot · branch hot kept",
                    "1 / 1",
                    "✓ remove ~/repos/org/core.worktrees/hot  removed",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "WORKTREES · 1 row",
                    "Worktrees / core",
                    "primary · clean",
                    "absent: core.worktrees/hot",
                    "absent: Delete worktree",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                wait_for_file(&marker);
                assert!(hot.exists());
            }
            if action == 4 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert!(!hot.exists());
    // The terminal left the alternate screen once, for the exit.
    assert_eq!(
        transcript.matches("\x1b[?1049l").count(),
        1,
        "{transcript:?}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_worktree_row_removes_it_in_the_job_popup_and_returns_without_the_row() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let cold = core.with_file_name("core.worktrees/cold");
    let tools = temp.path().join("tools");
    let (marker, release) = (temp.path().join("started"), temp.path().join("release"));
    holding_worktree_remove(&tools, &marker, &release);

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (vec!["Delete · cold", "[x] Worktree"], b"\r".to_vec()),
            (
                vec![
                    "JOB",
                    "Delete worktree · cold",
                    "▸ remove ~/repos/org/core.worktrees/cold  removing",
                    "absent: NORMAL",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/cold · branch fixcold kept",
                    "RESULTS",
                    "1 / 1",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL ·", "absent: RESULTS", "absent: ├ cold", "└ hot"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 4 {
                wait_for_file(&marker);
                assert!(cold.exists());
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert!(!cold.exists());
}

#[cfg(unix)]
#[test]
fn inventory_a_removed_worktree_row_is_gone_while_the_rescan_is_still_held() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let cold = core.with_file_name("core.worktrees/cold");
    let tools = temp.path().join("tools");
    let (armed, marker, release) = (
        temp.path().join("armed"),
        temp.path().join("rescan-started"),
        temp.path().join("release"),
    );
    fs::create_dir_all(&tools).unwrap();
    // Once Git has removed the worktree, every `git status` of the rescan waits.
    support::write_stub(
        &tools.join("git"),
        &format!(
            "#!/bin/sh\ncase \" $* \" in\n*\" worktree remove \"*)\n{real} \"$@\"; code=$?; printf armed > {armed}; exit $code;;\n*\" status \"*)\nif [ -f {armed} ]; then printf held > {marker}; while [ ! -f {release} ]; do /bin/sleep 0.02; done; fi;;\nesac\nexec {real} \"$@\"\n",
            real = shell_word(&support::real_tool("git")),
            armed = shell_word(&armed),
            marker = shell_word(&marker),
            release = shell_word(&release),
        ),
    )
    .unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (vec!["Delete · cold", "[x] Worktree"], b"\r".to_vec()),
            // The row is gone in the frame that shows the outcome, with the rescan still held.
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/cold · branch fixcold kept",
                    "RESULTS",
                    "absent: ├ cold",
                    "absent: └ cold",
                ],
                b"\r".to_vec(),
            ),
            (
                // The cursor goes to the repository, as it does when a worktree row is hidden.
                vec!["NORMAL ·", "absent: cold", "selected: core", "└ hot"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 4 {
                wait_for_file(&marker);
            }
            if action == 5 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert!(!cold.exists());
}

#[cfg(unix)]
#[test]
fn inventory_a_discovery_answer_that_lands_during_the_close_does_not_bring_the_row_back() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), SESSION_SECTION);
    let cold = core.with_file_name("core.worktrees/cold");
    create_sessions(temp.path(), &home, &config, &[&cold]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    let (hold, held, release) = (
        temp.path().join("hold"),
        temp.path().join("held"),
        temp.path().join("release"),
    );
    let (hold_scan, release_scan) = (
        temp.path().join("hold-scan"),
        temp.path().join("release-scan"),
    );
    // The worktree discovery reads `cold`, then waits with its answer; the rescan after the
    // removal waits at the primary, so nothing else refreshes the rows.
    support::write_stub(
        &temp.path().join("rex/bin/git"),
        &format!(
            "#!/bin/sh\ncase \" $* \" in\n*core.worktrees/cold*\" status \"*)\nif /bin/mv {hold} {held} 2>/dev/null; then\n{real} \"$@\" > {held}.out; code=$?\nwhile [ ! -f {release} ]; do /bin/sleep 0.02; done\n/bin/cat {held}.out; exit $code\nfi;;\n*org/core\" status \"*)\nif [ -f {hold_scan} ]; then while [ ! -f {release_scan} ]; do /bin/sleep 0.02; done; fi;;\nesac\nexec {real} \"$@\"\n",
            real = shell_word(&support::real_tool("git")),
            hold = shell_word(&hold),
            held = shell_word(&held),
            release = shell_word(&release),
            hold_scan = shell_word(&hold_scan),
            release_scan = shell_word(&release_scan),
        ),
    )
    .unwrap();

    run_inventory_pty_actions_with_hook(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"twq".to_vec(),
            ),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"\x12".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (vec!["Delete · cold", "[ ] Close session"], b"j \r".to_vec()),
            (vec!["JOB", "Removing worktree"], Vec::new()),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/cold",
                    "RESULTS",
                    "absent: ├ cold",
                    "absent: └ cold",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| match action {
            2 => fs::write(&hold, "").unwrap(),
            3 => wait_for_file(&held),
            4 => fs::write(state.join("hold-destroy"), "").unwrap(),
            5 => {
                // The UI waits for Rex; the discovery answers meanwhile.
                wait_for_file(&state.join("destroy-held"));
                fs::write(&hold_scan, "").unwrap();
                fs::write(&release, "go").unwrap();
                std::thread::sleep(Duration::from_millis(500));
                fs::write(state.join("release-destroy"), "").unwrap();
            }
            6 => fs::write(&release_scan, "go").unwrap(),
            _ => {}
        },
    );
    assert!(!cold.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_worktree_row_keeps_the_row_when_the_worktree_changed_after_the_confirmation() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);
    let tools = temp.path().join("tools");
    let (hold, release) = (temp.path().join("hold"), temp.path().join("release"));
    fs::create_dir_all(&tools).unwrap();
    // The rescan after the refusal waits at the primary, so only the row itself is on screen.
    support::write_stub(
        &tools.join("git"),
        &format!(
            "#!/bin/sh\ncase \" $* \" in\n*org/core\" status \"*)\nif [ -f {} ]; then while [ ! -f {} ]; do /bin/sleep 0.02; done; fi;;\nesac\nexec {} \"$@\"\n",
            shell_word(&hold),
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["└ hotfix"], b"j".to_vec()),
            (vec!["selected: hotfix"], b"d".to_vec()),
            (vec!["Delete · hotfix", "[x] Worktree"], b"\r".to_vec()),
            (
                vec![
                    "the worktree changed after it was inspected; nothing removed",
                    "RESULTS",
                    "└ hotfix",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL ·", "absent: RESULTS", "└ hotfix"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| match action {
            3 => {
                fs::write(hotfix.join("late"), "written after the summary\n").unwrap();
                fs::write(&hold, "").unwrap();
            }
            4 => fs::write(&release, "go").unwrap(),
            _ => {}
        },
    );
    assert!(hotfix.is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_a_hangup_during_a_worktree_removal_exits_129_and_never_reaches_git() {
    use std::os::fd::AsRawFd;
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let cold = core.with_file_name("core.worktrees/cold");
    let tools = temp.path().join("tools");
    let (marker, release, signals) = (
        temp.path().join("started"),
        temp.path().join("release"),
        temp.path().join("signals"),
    );
    fs::create_dir_all(&tools).unwrap();
    // The held removal records every signal that reaches it; Git runs after the release.
    support::write_stub(
        &tools.join("git"),
        &format!(
            "#!/bin/sh\ncase \" $* \" in\n*\" worktree remove \"*)\ntrap 'printf hup >> {}' HUP INT TERM\nprintf started > {}\nwhile [ ! -f {} ]; do /bin/sleep 0.02; done;;\nesac\nexec {} \"$@\"\n",
            shell_word(&signals),
            shell_word(&marker),
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    let mut command = support::lager_with_path(&home, &config, Some(&tools));
    command.arg("tui");

    let transcript = run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (vec!["Delete · cold", "[x] Worktree"], b"\r".to_vec()),
            (
                vec!["JOB", "Removing worktree ~/repos/org/core.worktrees/cold…"],
                Vec::new(),
            ),
            (
                vec![
                    "printed: lager: waiting for the worktree removal of ~/repos/org/core.worktrees/cold to finish…",
                ],
                Vec::new(),
            ),
        ],
        32,
        132,
        129,
        |action, terminal, _| match action {
            4 => {
                wait_for_file(&marker);
                // SAFETY: the PTY descriptor is live; the foreground group is this fixture's.
                unsafe {
                    let foreground = libc::tcgetpgrp(terminal.as_raw_fd());
                    assert!(foreground > 0);
                    assert_eq!(libc::kill(-foreground, libc::SIGHUP), 0);
                }
            }
            5 => {
                // Whatever reached the held call has been recorded by now.
                std::thread::sleep(Duration::from_millis(300));
                assert!(!signals.exists(), "Git was sent a signal");
                fs::write(&release, "go").unwrap();
            }
            _ => {}
        },
    );
    assert!(
        transcript.contains(
            "lager: Removed worktree ~/repos/org/core.worktrees/cold · branch fixcold kept · completed changes remain"
        ),
        "{transcript}"
    );
    assert!(!cold.exists());
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_worktree_removal_exits_130_once_git_finishes() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let cold = core.with_file_name("core.worktrees/cold");
    let tools = temp.path().join("tools");
    let (marker, release) = (temp.path().join("started"), temp.path().join("release"));
    holding_worktree_remove(&tools, &marker, &release);
    let mut command = support::lager_with_path(&home, &config, Some(&tools));
    command.arg("tui");

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (vec!["Delete · cold", "[x] Worktree"], b"\r".to_vec()),
            (
                vec!["JOB", "Removing worktree ~/repos/org/core.worktrees/cold…"],
                b"\x03".to_vec(),
            ),
            // The screen is gone at once; Git keeps the exit waiting until the test releases it.
            (
                vec![
                    "printed: lager: waiting for the worktree removal of ~/repos/org/core.worktrees/cold to finish…",
                ],
                Vec::new(),
            ),
        ],
        32,
        132,
        130,
        |action| {
            if action == 4 {
                wait_for_file(&marker);
            }
            if action == 5 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert!(
        transcript.contains(
            "lager: Removed worktree ~/repos/org/core.worktrees/cold · branch fixcold kept · completed changes remain"
        ),
        "{transcript}"
    );
    assert!(!cold.exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_removes_a_worktree_with_losses_only_after_yes() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let draft = dirty_worktree(&core);

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec!["pair: ~/repos/org/core.worktrees/draft draft"],
                b"jd".to_vec(),
            ),
            // Enter asks and keeps the worktree.
            (LOSS_CONFIRMATION.to_vec(), b"\r".to_vec()),
            (
                vec!["Delete · draft", "loses local work", "pair: y Delete"],
                b"\x1b".to_vec(),
            ),
            // Esc goes back to the ticks.
            (
                vec!["Delete · draft", "[x] Worktree", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            // Esc returns to the tab.
            (
                vec![
                    "Delete cancelled · nothing changed",
                    "Worktrees / core",
                    "[Worktrees]",
                    "absent: Delete ·",
                ],
                b"d".to_vec(),
            ),
            (LOSS_CONFIRMATION.to_vec(), b"\r".to_vec()),
            (
                vec!["Delete · draft", "loses local work", "pair: y Delete"],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/draft · branch draft kept",
                    "RESULTS",
                    "✓ remove ~/repos/org/core.worktrees/draft  removed",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["WORKTREES · 1 row", "primary · clean", "absent: Delete ·"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if (3..=7).contains(&action) {
                assert_eq!(
                    fs::read_to_string(draft.join("notes")).unwrap(),
                    "untracked\n"
                );
            }
        },
    );
    assert!(!draft.exists());
    assert_eq!(git_stdout(&core, &["branch", "--list", "draft"]), "draft");
    assert_eq!(
        fs::read_to_string(core.join("README")).unwrap(),
        "initial\n"
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_shows_blockers_without_offering_a_confirmation() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let locked = linked_worktree(&core, "locked", &["-b", "locked"]);
    run_git(
        &core,
        &[
            "worktree",
            "lock",
            "--reason",
            "on loan",
            locked.to_str().unwrap(),
        ],
    );
    let nested = linked_worktree(&core, "nested", &["-b", "nested"]);
    init_repo_without_origin(&nested.join("vendor/lib"));
    fs::write(nested.join("notes"), "untracked\n").unwrap();
    let tree = checkout_tree(&home);
    let no_confirmation = [
        "absent: Cancel",
        "absent: Delete ·",
        "absent: DELETE",
        "absent: Nothing was removed",
    ];

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec!["locked: on loan", "absent: reports the blocker"],
                b"jd".to_vec(),
            ),
            (
                [
                    &[
                        "Remove worktree / blocked",
                        "pair: blocked worktree",
                        "worktree is locked: on loan",
                        "pair: hint git",
                        "worktree unlock",
                        "j/k scroll · Esc back",
                    ][..],
                    &no_confirmation,
                ]
                .concat(),
                b"\r".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Remove worktree /"],
                b"jd".to_vec(),
            ),
            // Neither an answer nor a move to one does anything here.
            (
                [
                    &[
                        "Remove worktree / blocked",
                        "pair: blocked nested",
                        "nested repository vendor/lib",
                    ][..],
                    &no_confirmation,
                ]
                .concat(),
                b"jy\r".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Remove worktree /"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(checkout_tree(&home), tree);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_is_unavailable_on_rows_without_a_checkout() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        "\n[providers.\"github.com\"]\npreset = \"github\"\n\n[[repositories]]\nurl = \"github.com/org/ghost\"\n\n[[repositories]]\nurl = \"github.com/org/sealed\"\n",
    );
    let sealed = home.join("repos/org/sealed");
    fs::create_dir_all(&sealed).unwrap();
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).unwrap();

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                // Rows run core, ghost, sealed: the top, then one down.
                b"kkjw".to_vec(),
            ),
            (
                vec![
                    "Worktrees unavailable: no checkout at the destination",
                    "absent: Worktrees /",
                ],
                b"jw".to_vec(),
            ),
            (
                vec![
                    "selected: sealed",
                    "Worktrees unavailable: the checkout is unreadable",
                    "absent: Worktrees /",
                ],
                b"k".to_vec(),
            ),
            // The palette line is disabled with the same reason.
            (vec!["selected: ghost"], b"b".to_vec()),
            (
                vec![
                    "Branches unavailable: no checkout at the destination",
                    "absent: Branches /",
                ],
                b"\x10worktrees\r".to_vec(),
            ),
            (
                vec![
                    "Actions · ghost",
                    "Worktrees & branches …",
                    "no checkout at the destination",
                    "absent: Worktrees /",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 3 rows", "absent: Actions ·"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_keys_typed_before_the_confirmation_is_drawn_never_answer_it() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let draft = dirty_worktree(&core);

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wj".to_vec()),
            // Open, ask and answer: all in one burst.
            (
                vec!["pair: ~/repos/org/core.worktrees/draft draft"],
                b"d\ry".to_vec(),
            ),
            // Nothing was asked, so Enter asks, and the y behind it answers nothing.
            (LOSS_CONFIRMATION.to_vec(), b"\ry".to_vec()),
            (
                vec!["Delete · draft", "loses local work", "pair: y Delete"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete · draft", "[x] Worktree", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "Worktrees / core"],
                b"c".to_vec(),
            ),
            // The same holds for the plan of a new worktree.
            (vec!["Add worktree / core"], b"fix\r\r".to_vec()),
            (
                vec!["Add worktree / plan", "Create worktree", "absent: default"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree / core", "absent: / plan"],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "Add worktree cancelled · nothing changed",
                    "Worktrees / core",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Worktrees /",
                    "absent: Add worktree",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action >= 2 {
                assert!(draft.join("notes").exists(), "removed at action {action}");
            }
        },
    );
    assert!(draft.join("notes").exists());
    assert!(!core.parent().unwrap().join("core.worktrees/fix").exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_aborts_when_the_worktree_changed_after_the_confirmation() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wjd".to_vec()),
            (
                vec![
                    "Delete · hotfix",
                    "[x] Worktree",
                    "absent: LOSSES",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "the worktree changed after it was inspected; nothing removed",
                    "RESULTS",
                    "failed",
                    "✗ remove ~/repos/org/core.worktrees/hotfix",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Worktrees / core", "1 untracked", "absent: Delete ·"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                fs::write(hotfix.join("late"), "written after the summary\n").unwrap();
            }
        },
    );
    assert_eq!(
        fs::read_to_string(hotfix.join("late")).unwrap(),
        "written after the summary\n"
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_says_nothing_was_removed_when_a_lock_lands_after_the_confirmation() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wjd".to_vec()),
            (vec!["Delete · hotfix", "[x] Worktree"], b"\r".to_vec()),
            (
                vec![
                    "the worktree changed after it was inspected; nothing removed",
                    "RESULTS",
                    "✗ remove ~/repos/org/core.worktrees/hotfix",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Worktrees / core",
                    "pair: hotfix locked:",
                    "absent: Delete ·",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                run_git(
                    &core,
                    &[
                        "worktree",
                        "lock",
                        "--reason",
                        "on loan",
                        hotfix.to_str().unwrap(),
                    ],
                );
            }
        },
    );
    assert!(hotfix.is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_reports_a_failed_creation_and_returns_after_enter() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let destination = core.parent().unwrap().join("core.worktrees/fix");

    let transcript = run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wc".to_vec()),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            (vec!["Add worktree / plan"], b"\r".to_vec()),
            (
                vec!["lager: Enter returns to the inventory. Ctrl-C exits 130."],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Worktree was not created",
                    "Worktrees / core",
                    "primary · clean",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                fs::create_dir_all(&destination).unwrap();
            }
        },
    );
    assert!(
        transcript.contains("lager: failed · worktree was not created: destination exists: "),
        "{transcript}"
    );
    assert!(
        transcript.contains("lager: remaining: nothing"),
        "{transcript}"
    );
    assert_screen_left(&transcript);
    assert_eq!(git_stdout(&core, &["branch", "--list", "fix"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_ctrl_c_during_git_exits_130_with_the_terminal_restored() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hook = core.join(".git/hooks/post-checkout");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(
        &hook,
        "#!/bin/sh\nprintf 'hook-started\\033[0m\\n'\nexec /bin/sleep 30\n",
    )
    .unwrap();
    support::make_stub(&hook).unwrap();

    let transcript = run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wc".to_vec()),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            (vec!["Add worktree / plan"], b"\r".to_vec()),
            (vec!["hook-started"], b"\x03".to_vec()),
        ],
        32,
        132,
        130,
        |_| {},
    );
    assert!(
        transcript.contains(
            "lager: Git owns this terminal until it returns. Ctrl-C interrupts it and exits 130."
        ),
        "{transcript}"
    );
    assert_eq!(transcript.matches("\x1b[?1049h").count(), 1);
    assert_screen_left(&transcript);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_keys_follow_the_configured_maps() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        "\n[inventory.keys.normal]\nworktrees = [\"W\"]\n\n[inventory.keys.worktrees]\nadd = [\"n\"]\ndelete = [\"x\"]\n",
    );
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // The default key is dead: Help opens from normal mode, not from the popup.
            (POPUP_READY.to_vec(), b"w?".to_vec()),
            (
                vec![
                    "Keyboard / effective bindings",
                    "Inventory",
                    "pair: W worktrees",
                    "worktrees & branches … (config: worktrees = [\"W\"])",
                    "absent: Worktrees /",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Keyboard /"], b"W".to_vec()),
            (
                vec![
                    "Worktrees / core",
                    "n create · x delete · y yank · / filter · Ctrl+r fetch · Esc close",
                ],
                b"cjd".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Add worktree", "absent: Delete"],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Worktrees mode",
                    "create a worktree, or a branch on Local (config: add = [\"n\"])",
                    "delete the worktree or the branch … (config: delete = [\"x\"])",
                    "Local, Remote: check out the branch",
                    "pair: y yank",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Keyboard /"],
                b"n".to_vec(),
            ),
            (vec!["Add worktree / core"], b"\x1b".to_vec()),
            (
                vec!["Add worktree cancelled · nothing changed"],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Worktrees /",
                    "absent: Add worktree",
                ],
                b"q".to_vec(),
            ),
        ],
        52,
        132,
    );

    // A default key the configuration moves to another action leaves its action without a key;
    // the palette still reaches the popup, and Help names the action left without a key.
    fs::write(
        &config,
        "root = \"repos\"\n\n[inventory.keys.normal]\nmark = [\"w\"]\nworktrees = []\n\n[inventory.keys.worktrees]\ndown = [\"a\"]\nadd = []\n",
    )
    .unwrap();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec!["1 marked · 0 hidden", "absent: Worktrees /"],
                b"w?".to_vec(),
            ),
            (
                vec![
                    "Inventory",
                    "No key in normal mode: worktrees.",
                    "No key in worktrees mode: add.",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Keyboard /"],
                b"\x10worktrees\r".to_vec(),
            ),
            (
                vec![
                    "Worktrees / core",
                    "│  d delete · y yank · / filter · Ctrl+r fetch · Esc close  ",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Worktrees mode",
                    "previous / next row (config: down = [\"a\"])",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Keyboard /"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        52,
        132,
    );

    for (settings, expected) in [
        (
            "[inventory.keys.worktrees]\ncancel = []",
            "inventory worktrees.cancel must remain reachable",
        ),
        (
            "[inventory.keys.worktrees]\nadd = [\"x\"]\ndelete = [\"x\"]",
            "[inventory.keys.worktrees] binds x to add and to delete",
        ),
        (
            "[inventory.keys.worktrees]\nsession = [\"x\"]",
            "unknown inventory action `worktrees.session`",
        ),
        (
            "[inventory.keys.worktrees]\nmark = [\"x\"]",
            "unknown inventory action `worktrees.mark`",
        ),
    ] {
        fs::write(&config, format!("root = \"repos\"\n{settings}\n")).unwrap();
        let transcript = run_inventory_pty_with_exit(
            support::lager(&home, &config).arg("tui"),
            &[],
            24,
            80,
            1,
            |_| {},
        );
        assert!(transcript.contains(expected), "{settings}: {transcript}");
        assert!(!transcript.contains("\x1b[?1049h"), "{settings}");
    }
}

#[cfg(unix)]
const TOO_SMALL: &str = "Too small to choose here · enlarge the terminal";

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_never_removes_while_losses_and_choices_are_off_screen() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let draft = dirty_worktree(&core);

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"wjd".to_vec()),
            // 80×10: no loss is drawn, so paging counts none as seen, and Enter asks nothing.
            (
                vec![
                    "DELETE · 1 row",
                    "Delete · draft",
                    TOO_SMALL,
                    "absent: LOSSES",
                ],
                b"j\x1b[6~\x1b[6~\r".to_vec(),
            ),
            (
                vec![
                    "Delete unavailable: enlarge the terminal to show the whole popup",
                    "Delete · draft",
                ],
                b"k".to_vec(),
            ),
            // At 80×24 the same popup shows every loss and asks about them.
            (
                vec![
                    "LOSSES",
                    "~/repos/org/core.worktrees/draft",
                    "1 modified file",
                    "1 untracked file",
                    "Space tick · Enter delete · Esc cancel",
                    "absent: more line",
                ],
                b"\r".to_vec(),
            ),
            // The terminal shrinks while the question is open: y answers nothing.
            (vec!["loses local work", "pair: y Delete"], b"k".to_vec()),
            (vec![TOO_SMALL, "absent: LOSSES"], b"y".to_vec()),
            (
                vec![
                    "Delete unavailable: enlarge the terminal to show the whole popup",
                    "Delete · draft",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![TOO_SMALL, "Delete · draft", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "Worktrees / core"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        10,
        80,
        0,
        |action, terminal, _| {
            assert!(draft.join("notes").exists(), "removed at action {action}");
            if action == 2 {
                resize_pty(terminal, 24, 80);
            }
            if action == 4 {
                resize_pty(terminal, 10, 80);
            }
        },
    );
    assert_eq!(
        fs::read_to_string(draft.join("notes")).unwrap(),
        "untracked\n"
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_acts_at_80x12_only_once_the_choices_and_fields_fit() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let planned = core.parent().unwrap().join("core.worktrees/fix");

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"wc".to_vec()),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            // 80×12: the plan is cut and its default does not create.
            (
                vec!["Add worktree / plan", "Create worktree", TOO_SMALL],
                b"\r".to_vec(),
            ),
            (
                vec!["Add unavailable: enlarge the terminal to show the whole plan"],
                b"k".to_vec(),
            ),
            // 80×15: the plan and its choices fit.
            (
                vec![
                    "Add worktree / plan",
                    "Create worktree",
                    "absent: default",
                    "absent: Too small",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree / core", "absent: / plan"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree cancelled · nothing changed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        12,
        80,
        0,
        |action, terminal, _| {
            if action == 3 {
                resize_pty(terminal, 15, 80);
            }
        },
    );
    assert!(!planned.exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_delete_at_80x10_acts_only_once_the_popup_fits() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"wjd".to_vec()),
            // 80×10: a clean worktree has nothing to accept, and Enter still deletes nothing.
            (
                vec!["DELETE · 1 row", "Delete · hotfix", TOO_SMALL],
                b"\r".to_vec(),
            ),
            (
                vec!["Delete unavailable: enlarge the terminal to show the whole popup"],
                b"k".to_vec(),
            ),
            // 80×24: the tick is in view, and Enter deletes.
            (
                vec![
                    "[x] Worktree",
                    "Space tick · Enter delete · Esc cancel",
                    "absent: Too small",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/hotfix · branch hotfix kept",
                    "RESULTS",
                ],
                b"\r".to_vec(),
            ),
            (vec!["primary · clean"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        10,
        80,
        0,
        |action, terminal, _| {
            if action == 2 {
                assert!(hotfix.join("README").exists());
                resize_pty(terminal, 24, 80);
            }
        },
    );
    assert!(!hotfix.exists());
    assert_eq!(git_stdout(&core, &["branch", "--list", "hotfix"]), "hotfix");
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_reports_what_a_failed_removal_left() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let draft = dirty_worktree(&core);
    // Git can empty the worktree but not delete its directory, and says why on its stderr.
    let container = draft.parent().unwrap().to_path_buf();
    fs::set_permissions(&container, fs::Permissions::from_mode(0o555)).unwrap();

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"wjd".to_vec()),
            (LOSS_CONFIRMATION.to_vec(), b"\r".to_vec()),
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            // The inventory stays on screen; Git's answer and what it left show in the popup.
            (
                vec![
                    "Worktree removal failed: git worktree remove failed:",
                    "RESULTS",
                    "failed",
                    "✗ remove ~/repos/org/core.worktrees/draft  git worktree remove failed: error: failed to delete",
                    "Permission denied",
                    "remaining: directory ",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Worktrees / core", "primary · clean"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    fs::set_permissions(&container, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        !transcript.contains("Git owns this terminal"),
        "{transcript}"
    );
    // Git's own words reach the popup only; none lands raw on the inventory's screen.
    assert!(
        !transcript.contains("Permission denied\n"),
        "{transcript:?}"
    );
    assert!(
        !transcript.contains("Permission denied\r"),
        "{transcript:?}"
    );
    assert!(
        !transcript.contains("remaining: worktree metadata"),
        "{transcript}"
    );
    assert!(!transcript.contains("was not removed"), "{transcript}");
    assert!(!draft.join("notes").exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_starts_on_the_primary_and_scrolls_every_blocker_into_view() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    // Sorts before the primary and carries three blockers, with hints long enough to scroll.
    let first = home.join("aaa").join("0".repeat(200)).join("first");
    run_git(
        &core,
        &["worktree", "add", "-q", "--detach", first.to_str().unwrap()],
    );
    run_git(
        &first,
        &["commit", "-q", "--allow-empty", "-m", "unreachable"],
    );
    run_git(
        &core,
        &[
            "worktree",
            "lock",
            "--reason",
            "on loan",
            first.to_str().unwrap(),
        ],
    );
    init_repo_without_origin(&first.join("vendor/lib"));

    let mut scrolled = String::new();
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (vec!["Worktrees / core", "primary · clean"], b"kd".to_vec()),
            (
                vec![
                    "Remove worktree / blocked",
                    "worktree is locked: on loan",
                    "scroll",
                ],
                vec![b'j'; 30],
            ),
            (
                vec![
                    "Remove worktree / blocked",
                    "nested repository vendor/lib",
                    "j/k scroll · Esc back",
                    "absent: Nothing was removed",
                    "absent: path ",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Remove worktree /"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        24,
        80,
        0,
        |action, _, frame| {
            if action == 3 {
                scrolled = screen_text(frame, 24, 80);
            }
        },
    );
    // The last blocker is the last body line: the scroll reaches the end of the body.
    let body = scrolled
        .lines()
        .filter_map(|line| line.split('│').nth(1).map(str::trim))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    let hints = body
        .iter()
        .position(|line| *line == "j/k scroll · Esc back")
        .unwrap_or_else(|| panic!("{scrolled}"));
    assert!(
        body[hints - 1].ends_with("nested repository vendor/lib"),
        "{scrolled}"
    );
    assert!(first.join("vendor/lib/README").exists());
}

/// A Bitbucket Cloud stub with one workspace: `team/tool` and the archived `team/attic`. It
/// numbers its requests and answers those at or past `open_from`; the others wait.
#[cfg(unix)]
struct BitbucketStub {
    base: String,
    open_from: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    fail: std::sync::Arc<std::sync::atomic::AtomicBool>,
    requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

#[cfg(unix)]
impl BitbucketStub {
    fn start() -> Self {
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        use std::sync::{Arc, Mutex};

        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let stub = Self {
            base: format!("http://{}", listener.local_addr().unwrap()),
            open_from: Arc::new(AtomicUsize::new(0)),
            fail: Arc::new(AtomicBool::new(false)),
            requests: Arc::new(Mutex::new(Vec::new())),
        };
        let (open_from, fail, requests) = (
            Arc::clone(&stub.open_from),
            Arc::clone(&stub.fail),
            Arc::clone(&stub.requests),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (open_from, fail, requests) = (
                    Arc::clone(&open_from),
                    Arc::clone(&fail),
                    Arc::clone(&requests),
                );
                std::thread::spawn(move || {
                    let mut bytes = Vec::new();
                    let mut buffer = [0; 1024];
                    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                        match stream.read(&mut buffer) {
                            Ok(count) if count > 0 => bytes.extend_from_slice(&buffer[..count]),
                            _ => break,
                        }
                    }
                    let path = String::from_utf8_lossy(&bytes)
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .to_owned();
                    let sequence = {
                        let mut requests = requests.lock().unwrap();
                        requests.push(path.clone());
                        requests.len() - 1
                    };
                    while sequence < open_from.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let repository = |name: &str, archived: bool| {
                        format!(
                            r#"{{"is_archived":{archived},"links":{{"clone":[{{"name":"ssh","href":"ssh://git@bitbucket.org/team/{name}.git"}}]}}}}"#
                        )
                    };
                    let (status, body) = match path.as_str() {
                        _ if fail.load(Ordering::Relaxed) => {
                            ("500 Internal Server Error", "{}".to_owned())
                        }
                        "/2.0/user/permissions/workspaces" => (
                            "200 OK",
                            r#"{"values":[{"workspace":{"slug":"team"}}],"next":null}"#.to_owned(),
                        ),
                        "/2.0/repositories/team" => (
                            "200 OK",
                            format!(
                                r#"{{"values":[{},{}],"next":null}}"#,
                                repository("tool", false),
                                repository("attic", true)
                            ),
                        ),
                        _ => ("404 Not Found", "{}".to_owned()),
                    };
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    );
                });
            }
        });
        stub
    }

    fn hold(&self) {
        self.open_from.store(usize::MAX, Ordering::Relaxed);
    }

    fn open_from(&self, sequence: usize) {
        self.open_from.store(sequence, Ordering::Relaxed);
    }

    fn requests(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

/// Two providers and three local rows. A `gh` stub answers the viewer catalog with `me/zebra`
/// and `org/local`, and the wildcard `github.com/org/*` with `active`, the archived `old`, the
/// excluded `skip`, the explicitly declared `explicit` and the cloned `local`. With every
/// provider ready the inventory shows six rows, eight with archives. A repository lookup
/// fails, so it leaves the remote state unknown and the catalog request count alone.
#[cfg(unix)]
struct RemoteFixture {
    _temp: tempfile::TempDir,
    home: std::path::PathBuf,
    root: std::path::PathBuf,
    config: std::path::PathBuf,
    tools: std::path::PathBuf,
    state: std::path::PathBuf,
    bitbucket: BitbucketStub,
}

#[cfg(unix)]
const REMOTE_CONFIG: &str = r#"root = "repos"

[providers."github.com"]
preset = "github"

[providers."bitbucket.org"]
preset = "bitbucket-cloud"
api_url = "{BASE}"

[[repositories]]
url = "github.com/org/explicit"

[[repositories]]
url = "github.com/org/*"
exclude = ["skip"]
"#;

#[cfg(unix)]
impl RemoteFixture {
    fn new() -> Self {
        let temp = temp_dir();
        let home = temp.path().join("home");
        let root = home.join("repos");
        let config = temp.path().join("config.toml");
        let tools = temp.path().join("tools");
        let state = temp.path().join("state");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(&state).unwrap();
        let bitbucket = BitbucketStub::start();
        fs::write(&config, REMOTE_CONFIG.replace("{BASE}", &bitbucket.base)).unwrap();
        init_repo(
            &root.join("org/local"),
            "git@github.com:org/local.git",
            true,
        );
        let node = |owner: &str, name: &str, archived: bool| {
            format!(
                r#"{{"name":"{name}","isArchived":{archived},"sshUrl":"git@github.com:{owner}/{name}.git","owner":{{"login":"{owner}"}}}}"#
            )
        };
        let page = |field: &str, nodes: &[String]| {
            format!(
                r#"[{{"data":{{"{field}":{{"repositories":{{"nodes":[{}],"pageInfo":{{"hasNextPage":false,"endCursor":null}}}}}}}}}}]"#,
                nodes.join(",")
            )
        };
        fs::write(
            state.join("viewer.json"),
            page(
                "viewer",
                &[node("me", "zebra", false), node("org", "local", false)],
            ),
        )
        .unwrap();
        fs::write(
            state.join("organization.json"),
            page(
                "organization",
                &[
                    node("org", "active", false),
                    node("org", "old", true),
                    node("org", "skip", false),
                    node("org", "explicit", false),
                    node("org", "local", false),
                ],
            ),
        )
        .unwrap();
        let directory = shell_word(&state);
        let gh = tools.join("gh");
        fs::write(
            &gh,
            format!(
                "#!/bin/sh\nif [ \"$1 $2\" = 'repo view' ]; then exit 1; fi\n\
                 case \"$*\" in *viewer*) kind=viewer ;; *) kind=organization ;; esac\n\
                 echo \"$kind\" >> {directory}/gh.log\n\
                 echo $$ >> {directory}/gh.pids\n\
                 while [ -e {directory}/gh.hold ]; do /bin/sleep 0.02; done\n\
                 if [ -e {directory}/gh.fail-$kind ]; then echo 'gh: rate limited' >&2; exit 1; fi\n\
                 exec cat {directory}/$kind.json\n"
            ),
        )
        .unwrap();
        support::make_stub(&gh).unwrap();
        Self {
            _temp: temp,
            home,
            root,
            config,
            tools,
            state,
            bitbucket,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = support::lager_with_path(&self.home, &self.config, Some(&self.tools));
        command.args(args);
        command
    }

    fn hold_gh(&self) {
        fs::write(self.state.join("gh.hold"), "").unwrap();
    }

    fn release_gh(&self) {
        fs::remove_file(self.state.join("gh.hold")).unwrap();
    }

    /// How often `gh` ran; one fetch of github.com runs it twice.
    fn gh_requests(&self) -> usize {
        fs::read_to_string(self.state.join("gh.log"))
            .map(|log| log.lines().count())
            .unwrap_or(0)
    }
}

#[cfg(unix)]
const REMOTE_READY: [&str; 3] = [
    "NORMAL · 6 rows",
    "bitbucket.org: ready, 1 candidate",
    "github.com: ready, 3 candidates",
];

/// The regions every remote board draws, top to bottom: header bar, source line, search row,
/// table, status line and hint footer, which is empty under a popup.
#[cfg(unix)]
fn assert_remote_regions(screen: &str, header: &str, source: &str, status: &str, footer: &str) {
    let lines = screen.split('\n').collect::<Vec<_>>();
    assert!(
        lines[0].starts_with("  LAGER / inventory") && lines[0].ends_with(header),
        "{screen}"
    );
    assert_eq!(lines[1], format!("  {source}"), "{screen}");
    assert!(lines[2].starts_with("  / "), "{screen}");
    assert_eq!(lines[3], "", "{screen}");
    assert!(lines[4].trim_start().starts_with("repository"), "{screen}");
    let last = lines.len() - 1;
    assert!(lines[last].contains(footer), "{screen}");
    assert_eq!(lines[last].is_empty(), footer.is_empty(), "{screen}");
    assert_eq!(lines[last - 1], format!("  {status}"), "{screen}");
}

#[cfg(unix)]
#[test]
fn inventory_remote_keeps_local_rows_usable_while_providers_load_and_keeps_rows_beside_a_failure() {
    let fixture = RemoteFixture::new();
    fixture.hold_gh();
    fixture.bitbucket.hold();
    let mut frames = Vec::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local: ready",
                    "bitbucket.org: loading…",
                    "github.com: loading…",
                    "Remote on · local rows stay usable while providers load",
                ],
                b"kk/explicit\r".to_vec(),
            ),
            // Search, navigation and marks work on the local rows while both providers hang.
            (
                vec!["NORMAL · 1 row", "github.com: loading…"],
                b"\x7fjk ".to_vec(),
            ),
            (
                vec!["NORMAL · 2 rows", "1 marked · 0 hidden", "loading…"],
                b"j".to_vec(),
            ),
            // The first provider's rows arrive while the second still loads.
            (
                vec![
                    "NORMAL · 5 rows",
                    "github.com: ready, 3 candidates",
                    "bitbucket.org: loading…",
                    "1 marked · 0 hidden",
                    "remote only",
                ],
                b"j".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 5 rows · 1 problem",
                    "bitbucket.org: failed",
                    "! bitbucket.org failed: bitbucket request failed with status 500",
                    "github.com: ready, 3 candidates",
                    "1 marked · 0 hidden",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action, _, frame| {
            frames.push(screen_text(frame, 32, 132));
            match action {
                2 => fixture.release_gh(),
                3 => {
                    fixture.bitbucket.fail.store(true, Ordering::Relaxed);
                    fixture.bitbucket.open_from(0);
                }
                _ => {}
            }
        },
    );
    // RemoteLoading: local rows under a source line with per-provider progress.
    let loading = &frames[0];
    let source = loading.lines().nth(1).unwrap();
    assert!(
        source.starts_with("  Local: ready · bitbucket.org: loading… ")
            && source.contains(" s · github.com: loading… ")
            && source.ends_with(" s"),
        "{loading}"
    );
    assert_remote_regions(
        loading,
        "NORMAL · 2 rows",
        source.trim_start(),
        "Remote on · local rows stay usable while providers load · Ctrl+r refreshes local state, config and providers",
        "q quit",
    );
    assert_eq!(inventory_rows(loading).len(), 2, "{loading}");
    let partial = inventory_rows(&frames[3]);
    assert_eq!(
        partial
            .iter()
            .filter(|row| row[1] == "remote only")
            .map(|row| (row[0].as_str(), row[4].as_str()))
            .collect::<Vec<_>>(),
        [
            ("zebra", "unregistered"),
            ("active", "wildcard"),
            ("skip", "excluded")
        ],
        "{}",
        frames[3]
    );
    assert_eq!(inventory_rows(&frames[4]), partial, "{}", frames[4]);
}

#[cfg(unix)]
#[test]
fn inventory_palette_retries_only_the_failed_provider() {
    let fixture = RemoteFixture::new();
    fixture.bitbucket.fail.store(true, Ordering::Relaxed);
    let mut before_retry = (0, 0);
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec![
                    "NORMAL · 5 rows · 1 problem",
                    "github.com: ready, 3 candidates",
                    "bitbucket.org: failed",
                ],
                b"kk\x10retry".to_vec(),
            ),
            (
                vec!["PALETTE · 5 rows · 1 problem", "▸ Retry failed providers"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 6 rows · 1 problem",
                    "bitbucket.org: ready, 1 candidate",
                    "github.com: ready, 3 candidates",
                    "absent: Actions ·",
                ],
                b"\x10retry".to_vec(),
            ),
            // Nothing failed any more: retrying is unavailable and asks no provider.
            (
                vec!["▸ Retry failed providers", "none failed"],
                b"\r".to_vec(),
            ),
            (
                vec!["Retry failed providers unavailable: none failed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Actions ·"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action, _, _| {
            if action == 1 {
                fixture.bitbucket.fail.store(false, Ordering::Relaxed);
                before_retry = (fixture.gh_requests(), fixture.bitbucket.requests());
            }
        },
    );
    assert_eq!(before_retry, (2, 1));
    assert_eq!(fixture.gh_requests(), 2, "retry asked the ready provider");
    assert_eq!(fixture.bitbucket.requests(), 3);
}

#[cfg(unix)]
#[test]
fn inventory_add_shows_a_failed_provider_as_its_status() {
    let fixture = RemoteFixture::new();
    fixture.bitbucket.fail.store(true, Ordering::Relaxed);
    run_inventory_pty_with_exit(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec!["NORMAL · 5 rows · 1 problem", "bitbucket.org: failed"],
                b"jja".to_vec(),
            ),
            (
                vec![
                    "URL or reference",
                    "Enter preview · Esc close",
                    "! bitbucket.org failed: bitbucket request failed",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Enter preview"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_remote_refresh_keeps_cached_rows_stale_while_every_provider_reloads() {
    let fixture = RemoteFixture::new();
    let mut rows = Vec::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (REMOTE_READY.to_vec(), b"kk".to_vec()),
            (REMOTE_READY.to_vec(), vec![0x12]),
            (
                vec![
                    "NORMAL · 6 rows",
                    "bitbucket.org: refreshing, 1 cached, fetched ",
                    "github.com: refreshing, 3 cached, fetched ",
                ],
                b"j".to_vec(),
            ),
            (REMOTE_READY.to_vec(), b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, _, frame| {
            rows.push(inventory_rows(&screen_text(frame, 32, 132)));
            match action {
                1 => {
                    assert_eq!(
                        (fixture.gh_requests(), fixture.bitbucket.requests()),
                        (2, 2)
                    );
                    fixture.hold_gh();
                    fixture.bitbucket.hold();
                }
                2 => {
                    fixture.release_gh();
                    fixture.bitbucket.open_from(0);
                }
                _ => {}
            }
        },
    );
    assert_eq!(rows[0].len(), 6);
    // Staleness shows in the source line only: the cached rows stay as they were.
    assert_eq!(rows[2], rows[0]);
    assert_eq!(rows[3], rows[0]);
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 4)
    );
}

#[cfg(unix)]
#[test]
fn inventory_remote_disable_hides_candidates_removes_their_marks_and_keeps_the_cache() {
    let fixture = RemoteFixture::new();
    let mut frames = Vec::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                REMOTE_READY.to_vec(),
                [b"k".repeat(6), b" j".repeat(6)].concat(),
            ),
            (vec!["6 marked · 0 hidden"], b"tr".to_vec()),
            (vec!["r [ ] Remotes"], b"\x1b".to_vec()),
            // The removed marks are named once the popup closes.
            (
                vec![
                    "NORMAL · 2 rows",
                    "Remote off · 4 remote-only rows hidden · 4 marks removed: ",
                    "2 marked · 0 hidden",
                    "remote off · 4 cached, fetched ",
                    "absent: Toggle display",
                    "absent: vanished",
                    "absent: remote only",
                ],
                b"tr".to_vec(),
            ),
            // Enabling again brings the rows back; the marks stay removed.
            (vec!["r [x] Remotes"], b"\x1b".to_vec()),
            (
                [&REMOTE_READY[..], &["2 marked · 0 hidden"][..]].concat(),
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_, _, frame| frames.push(screen_text(frame, 32, 132)),
    );
    // RemoteOff: local and declaration rows, the cache named in the source line.
    let off = &frames[3];
    let status = off
        .lines()
        .find(|line| line.contains("Remote off · "))
        .unwrap();
    for name in ["tool", "zebra", "active", "skip"] {
        assert!(status.contains(name), "{off}");
    }
    let source = off.lines().nth(1).unwrap().trim_start();
    let fetched = source
        .strip_prefix("Local + registrations · remote off · 4 cached, fetched ")
        .unwrap_or_else(|| panic!("{off}"));
    assert!(fetched.len() == 5 && &fetched[2..3] == ":", "{off}");
    assert_remote_regions(
        off,
        "NORMAL · 2 rows",
        source,
        status.trim_start(),
        "q quit",
    );
    let names = |frame: &str| {
        inventory_rows(frame)
            .into_iter()
            .map(|row| row[0].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(off), ["explicit", "local"], "{off}");
    assert_eq!(names(&frames[5]).len(), 6, "{}", frames[5]);
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 4)
    );
}

#[cfg(unix)]
#[test]
fn inventory_a_on_a_remote_candidate_prefills_add_and_goes_straight_to_its_choices() {
    let fixture = RemoteFixture::new();
    let original = fs::read_to_string(&fixture.config).unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (REMOTE_READY.to_vec(), b"/zebra\r".to_vec()),
            (
                vec!["remote only", "absent: github.com/org/explicit"],
                b"a".to_vec(),
            ),
            (
                vec![
                    "ADD · ",
                    "Add repository",
                    "github.com/me/zebra",
                    "registration",
                    "hook",
                    "Register only",
                    "writes the registration, no checkout",
                    "Clone only",
                    "Clone + register",
                    "to the reference",
                    "j/k select · Enter choose · Esc close",
                    "absent: URL or reference",
                    "absent: destination",
                ],
                b"j\r".to_vec(),
            ),
            // Back returns to the reference field with the candidate filled in.
            (
                vec![
                    "Add repository",
                    "URL or reference",
                    "github.com/me/zebra█",
                    "Enter preview · Esc close",
                    "absent: Register only",
                ],
                b"\r".to_vec(),
            ),
            (vec!["Register only", "to the reference"], b"\x1b".to_vec()),
            // Esc on the choices closes Add, and discovery stays on.
            (
                [
                    &REMOTE_READY[1..],
                    &["Add cancelled · nothing changed", "absent: Add repository"][..],
                ]
                .concat(),
                [&[16][..], b"add"].concat(),
            ),
            // The palette's Add opens on the candidate too.
            (vec!["Add …", "pair: … a"], b"\r".to_vec()),
            (
                vec!["Add repository", "github.com/me/zebra", "to the reference"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add cancelled · nothing changed", "absent: Add repository"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&fixture.config).unwrap(), original);
    assert!(!fixture.root.join("me/zebra").exists());
}

#[cfg(unix)]
#[test]
fn inventory_a_on_a_cloned_row_opens_add_empty_and_leaves_remote_off() {
    let fixture = RemoteFixture::new();
    run_inventory_pty_actions(
        &mut fixture.command(&["tui"]),
        &[
            (
                vec!["NORMAL · 2 rows", "Local + registrations · remote off"],
                b"/local\r".to_vec(),
            ),
            (
                vec!["~/repos/org/local", "absent: github.com/org/explicit"],
                b"a".to_vec(),
            ),
            (
                vec![
                    "ADD · ",
                    "Add repository",
                    "reference",
                    "URL or reference",
                    "Enter preview · Esc close",
                    "Local + registrations · remote off",
                    "absent: github.com/org/local█",
                    "absent: Register only",
                    "absent: Browse remote candidates",
                    "absent: loading",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "Add cancelled · nothing changed",
                    "Local + registrations · remote off",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (0, 0)
    );
}

#[cfg(unix)]
#[test]
fn inventory_add_leaves_remote_discovery_as_it_was() {
    let fixture = RemoteFixture::new();
    let original = fs::read_to_string(&fixture.config).unwrap();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui"]),
        &[
            (
                vec!["NORMAL · 2 rows", "Local + registrations · remote off"],
                b"kka".to_vec(),
            ),
            // Off stays off: Add asks no provider, typing works.
            (
                vec![
                    "ADD · 2 rows",
                    "URL or reference",
                    "Local + registrations · remote off",
                    "absent: loading",
                    "absent: Remote enabled",
                ],
                b"org/thing".to_vec(),
            ),
            (vec!["org/thing█"], b"\x1b".to_vec()),
            (
                vec![
                    "NORMAL · 2 rows",
                    "Add cancelled · nothing changed",
                    "Local + registrations · remote off",
                    "absent: URL or reference",
                ],
                b"t".to_vec(),
            ),
            // Candidates come with t r, and a on one opens Add on it.
            (vec!["r [ ] Remotes"], b"r\x1b".to_vec()),
            (REMOTE_READY.to_vec(), b"/org/local\r".to_vec()),
            // With discovery on, a on a cloned row still opens Add empty.
            (
                vec!["~/repos/org/local", "absent: remote only"],
                b"a".to_vec(),
            ),
            (
                vec![
                    "URL or reference",
                    "absent: github.com/org/local█",
                    "absent: to the reference",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add cancelled · nothing changed"],
                b"\x7f/zebra\r".to_vec(),
            ),
            (
                vec!["remote only", "absent: github.com/org/explicit"],
                b"a".to_vec(),
            ),
            (
                vec!["github.com/me/zebra", "to the reference"],
                b"\x1b".to_vec(),
            ),
            // On stays on.
            (
                [
                    &REMOTE_READY[1..],
                    &["Add cancelled · nothing changed", "absent: Add repository"][..],
                ]
                .concat(),
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action, _, _| {
            if action < 4 {
                assert_eq!(
                    (fixture.gh_requests(), fixture.bitbucket.requests()),
                    (0, 0)
                );
            }
        },
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (2, 2)
    );
    // Discovery only reads: nothing was registered or cloned.
    assert_eq!(fs::read_to_string(&fixture.config).unwrap(), original);
    assert!(!fixture.root.join("org/active").exists());
}

#[cfg(unix)]
#[test]
fn inventory_opening_add_from_the_palette_leaves_remote_off_and_without_providers_asks_nothing() {
    let fixture = RemoteFixture::new();
    run_inventory_pty_actions(
        &mut fixture.command(&["tui"]),
        &[
            (
                vec!["NORMAL · 2 rows", "Local + registrations · remote off"],
                b"kk\x10add\r".to_vec(),
            ),
            (
                vec!["URL or reference", "Local + registrations · remote off"],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "Add cancelled · nothing changed",
                    "Local + registrations · remote off",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (0, 0)
    );

    // No provider configured: remote stays off, nothing is asked, nothing is a problem.
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    support::clear_outbound_requests();
    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 0 rows", "absent: Scanning"], b"a".to_vec()),
            (
                vec![
                    "URL or reference",
                    "Scan complete · 0 repositories · 0 registrations",
                    "absent: nothing is saved yet",
                    "Local + registrations · remote off",
                    "absent: problem",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add cancelled · nothing changed", "absent: problem"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(support::outbound_requests().is_empty());
}

#[cfg(unix)]
#[test]
fn inventory_remote_archive_toggle_refetches_and_survives_disabling() {
    let fixture = RemoteFixture::new();
    let with_archives = [
        "NORMAL · 8 rows",
        "attic",
        "bitbucket.org: ready, 2 candidates",
        "github.com: ready, 4 candidates",
    ];
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                [&REMOTE_READY[..], &["absent: attic"][..]].concat(),
                b"kkt".to_vec(),
            ),
            (vec!["a [ ] Archived repositories"], b"a".to_vec()),
            (vec!["a [x] Archived repositories"], b"\x1b".to_vec()),
            (with_archives.to_vec(), b"tr".to_vec()),
            (
                vec!["r [ ] Remotes", "a [x] Archived repositories"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 2 rows", "remote off"], b"tr".to_vec()),
            // The preference outlives disabling and applies to the next fetch.
            (
                vec!["r [x] Remotes", "a [x] Archived repositories"],
                b"\x1b".to_vec(),
            ),
            (with_archives.to_vec(), b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                assert_eq!(
                    (fixture.gh_requests(), fixture.bitbucket.requests()),
                    (2, 2)
                );
            }
        },
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (6, 6)
    );

    run_inventory_pty_actions(
        &mut fixture.command(&["tui", "--remote", "--include-archived"]),
        &[
            (with_archives.to_vec(), b"/attic\ri".to_vec()),
            (
                vec!["Inspect / attic", "pair: Remote archived"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"q".to_vec()),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_refresh_applies_the_new_config_to_the_remote_rows_and_fetches_the_providers_again() {
    let fixture = RemoteFixture::new();
    let mut rows = Vec::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (REMOTE_READY.to_vec(), b"kkj".to_vec()),
            (REMOTE_READY.to_vec(), vec![0x12]),
            (
                // The failed lookup of the new `added` row is a session problem, so it exits 1.
                vec![
                    "NORMAL · 7 rows · 1 problem",
                    "No active operation",
                    "bitbucket.org: ready, 1 candidate",
                    "github.com: ready, 3 candidates",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action, _, frame| {
            rows.push(inventory_rows(&screen_text(frame, 32, 132)));
            if action == 1 {
                let config = REMOTE_CONFIG
                    .replace("{BASE}", &fixture.bitbucket.base)
                    .replace("exclude = [\"skip\"]\n", "")
                    + "\n[[repositories]]\nurl = \"github.com/org/added\"\n";
                fs::write(&fixture.config, config).unwrap();
            }
        },
    );
    let registration = |rows: &[Vec<String>], name: &str| {
        rows.iter()
            .find(|row| row[0] == name)
            .map(|row| (row[4].clone(), row[1].clone()))
    };
    assert_eq!(
        registration(&rows[1], "skip"),
        Some(("excluded".to_owned(), "remote only".to_owned()))
    );
    assert_eq!(
        registration(&rows[2], "skip"),
        Some(("wildcard".to_owned(), "remote only".to_owned()))
    );
    assert_eq!(
        registration(&rows[2], "added"),
        Some(("explicit".to_owned(), "missing".to_owned()))
    );
    // One fetch per provider at the start and one more for the refresh.
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 4)
    );
}

#[cfg(unix)]
#[test]
fn inventory_remote_rows_agree_with_status_remote() {
    let fixture = RemoteFixture::new();
    for (flags, ready, extras) in [
        (&["--remote"][..], "NORMAL · 6 rows", 3),
        (
            &["--remote", "--include-archived"][..],
            "NORMAL · 8 rows",
            4,
        ),
    ] {
        let transcript = run_inventory_pty_with_size(
            fixture.command(&["tui"]).args(flags),
            &[ready, "absent: loading…", "No active operation"],
            b"q",
            40,
            220,
        );
        let (_, screen) = inventory_grid(&screen_text(&transcript, 40, 220));
        let status = output(fixture.command(&["status"]).args(flags));
        assert!(status.status.success(), "{status:?}");
        let printed = status_rows(&String::from_utf8(status.stdout).unwrap());
        assert!(
            printed.iter().any(|row| row[2] == "remote only"),
            "{printed:?}"
        );
        // Every status row is on the screen with the same cells, in the same order.
        assert_eq!(
            screen
                .iter()
                .filter(|row| printed.contains(row))
                .collect::<Vec<_>>(),
            printed.iter().collect::<Vec<_>>(),
            "{flags:?}"
        );
        // What the screen adds are catalog candidates: repositories no wildcard registers.
        let candidates = screen
            .iter()
            .filter(|row| !printed.contains(row))
            .collect::<Vec<_>>();
        assert_eq!(candidates.len(), extras, "{candidates:?}");
        for row in candidates {
            assert!(
                row[2] == "remote only" && ["unregistered", "excluded"].contains(&row[5].as_str()),
                "{row:?}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn inventory_remote_without_providers_starts_and_says_so() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    support::clear_outbound_requests();
    run_inventory_pty_with_size(
        support::lager(&home, &config).args(["tui", "--remote"]),
        &[
            "Local: ready · no providers configured",
            "No repositories yet.",
        ],
        b"q",
        24,
        132,
    );
    assert!(support::outbound_requests().is_empty());
}

#[cfg(unix)]
#[test]
fn inventory_registers_a_remote_candidate_without_asking_a_provider_again() {
    let fixture = RemoteFixture::new();
    run_inventory_pty_actions(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            // The candidate `tool` has the owner `team`, the last of the rows.
            (REMOTE_READY.to_vec(), b"jjjjjjj".to_vec()),
            (vec!["selected: tool"], b"R".to_vec()),
            (
                vec![
                    "RESULTS · 6 rows",
                    "Batch done · 1 succeeded",
                    "bitbucket.org: ready, 0 candidates",
                    "github.com: ready, 3 candidates",
                ],
                b"qq".to_vec(),
            ),
        ],
        32,
        132,
    );
    let config = fs::read_to_string(&fixture.config).unwrap();
    assert!(config.contains("bitbucket.org:team/tool.git"), "{config}");
    assert!(!fixture.root.join("team/tool").exists());
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (2, 2)
    );
}

#[cfg(unix)]
#[test]
fn inventory_quit_ends_a_hanging_provider_request() {
    let fixture = RemoteFixture::new();
    fixture.hold_gh();
    let mut quit_sent = Instant::now();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(&["tui", "--remote"]),
        &[(
            vec![
                "NORMAL · 3 rows",
                "github.com: loading…",
                "bitbucket.org: ready, 1 candidate",
            ],
            b"q".to_vec(),
        )],
        32,
        132,
        |_| {
            wait_for_file(&fixture.state.join("gh.pids"));
            quit_sent = Instant::now();
        },
    );
    // The cancellation bound is 2 s; the margin covers a loaded machine reaping the process.
    let quit_took = quit_sent.elapsed();
    assert!(quit_took < Duration::from_secs(6), "{quit_took:?}");
    let pids = fs::read_to_string(fixture.state.join("gh.pids")).unwrap_or_else(|error| {
        panic!(
            "{error}: {:?}",
            fs::read_dir(&fixture.state)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>()
        )
    });
    assert_eq!(pids.lines().count(), 1, "{pids}");
    let pid: libc::pid_t = pids.trim().parse().unwrap();
    let deadline = quit_sent + Duration::from_secs(6);
    // SAFETY: signal 0 only asks whether the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(Instant::now() < deadline, "gh {pid} survived the quit");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn inventory_remote_keeps_a_provider_catalog_when_one_of_its_wildcards_fails() {
    let fixture = RemoteFixture::new();
    let failing = fixture.state.join("gh.fail-organization");
    fs::write(&failing, "").unwrap();
    run_inventory_pty_with_exit(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            // The viewer catalog arrived; the wildcard's members did not.
            (
                vec![
                    "NORMAL · 4 rows · 1 problem",
                    "zebra",
                    "bitbucket.org: ready, 1 candidate",
                    "github.com: failed, 1 cached, fetched ",
                    "! github.com failed: github.com/org/*: gh: rate limited",
                ],
                b"kk\x10retry".to_vec(),
            ),
            (vec!["▸ Retry failed providers"], b"\r".to_vec()),
            (REMOTE_READY.to_vec(), b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if action == 1 {
                fs::remove_file(&failing).unwrap();
            }
        },
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 2)
    );
}

/// A `.git/config` that is a FIFO holds the scan's traversal in `open`, as an unresponsive
/// network mount under the root does.
#[cfg(unix)]
fn blocked_scan_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::ffi::OsStrExt;
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    let git = home.join("repos/stalled/.git");
    fs::create_dir_all(&git).unwrap();
    let fifo = std::ffi::CString::new(git.join("config").as_os_str().as_bytes()).unwrap();
    // SAFETY: the path is a valid NUL-terminated string.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
    fs::write(&config, "root = \"repos\"\n").unwrap();
    (temp, home, config)
}

/// Reads the PTY until the alternate screen is left, and returns how long that took.
#[cfg(unix)]
fn time_until_screen_left(terminal: &mut fs::File, since: Instant) -> Duration {
    let mut bytes = Vec::new();
    while !String::from_utf8_lossy(&bytes).contains("\x1b[?1049l")
        && since.elapsed() < Duration::from_secs(10)
    {
        read_pty(terminal, &mut bytes);
        std::thread::sleep(Duration::from_millis(5));
    }
    since.elapsed()
}

/// Exits through `key` or `signal` while the scan is blocked: the terminal is restored at once
/// and the process ends within the cancellation bound.
#[cfg(unix)]
fn exit_while_the_scan_is_blocked(key: &[u8], signal: Option<i32>, code: i32) {
    use std::os::fd::AsRawFd;
    let (_temp, home, config) = blocked_scan_fixture();
    let mut asked = None;
    let mut restored = Duration::ZERO;
    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[(vec!["Scanning local repositories"], Vec::new())],
        24,
        132,
        code,
        |_, terminal, _| {
            let since = Instant::now();
            asked = Some(since);
            terminal.write_all(key).unwrap();
            if let Some(signal) = signal {
                // SAFETY: the PTY descriptor is live; the foreground PID belongs to this fixture.
                unsafe {
                    let foreground = libc::tcgetpgrp(terminal.as_raw_fd());
                    assert!(foreground > 0);
                    assert_eq!(libc::kill(foreground, signal), 0);
                }
            }
            restored = time_until_screen_left(terminal, since);
        },
    );
    let exited = asked.unwrap().elapsed();
    assert!(
        restored < Duration::from_secs(1),
        "the terminal was restored after {restored:?}"
    );
    // The 2 s cancellation bound, plus scheduling slack on a loaded machine.
    assert!(
        exited < Duration::from_millis(3000),
        "exited after {exited:?}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_quit_while_the_scan_is_blocked_restores_the_terminal_within_the_bound() {
    exit_while_the_scan_is_blocked(b"q", None, 0);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_while_the_scan_is_blocked_restores_the_terminal_within_the_bound() {
    exit_while_the_scan_is_blocked(b"\x03", None, 130);
}

#[cfg(unix)]
#[test]
fn inventory_sigint_while_the_scan_is_blocked_restores_the_terminal_within_the_bound() {
    exit_while_the_scan_is_blocked(b"", Some(libc::SIGINT), 130);
}

#[cfg(unix)]
#[test]
fn inventory_sigterm_while_the_scan_is_blocked_restores_the_terminal_within_the_bound() {
    exit_while_the_scan_is_blocked(b"", Some(libc::SIGTERM), 143);
}

#[cfg(unix)]
#[test]
fn inventory_refresh_keeps_drawing_while_the_previous_scan_is_blocked() {
    let (_temp, home, config) = blocked_scan_fixture();
    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["Scanning local repositories"], b"\x12?".to_vec()),
            (vec!["Keyboard / effective bindings"], b"\x03".to_vec()),
        ],
        24,
        132,
        130,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_sighup_restores_the_terminal_and_exits_129() {
    use std::os::fd::AsRawFd;
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let transcript = run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[(vec!["Local + registrations"], Vec::new())],
        24,
        132,
        129,
        |_, terminal, _| {
            // SAFETY: the PTY descriptor is live; the foreground PID belongs to this fixture.
            unsafe {
                let foreground = libc::tcgetpgrp(terminal.as_raw_fd());
                assert!(foreground > 0);
                assert_eq!(libc::kill(foreground, libc::SIGHUP), 0);
            }
        },
    );
    assert!(transcript.contains("\x1b[?1049l"));
    assert!(transcript.contains("\x1b[?25h"));
    // Nothing was left running, so nothing is waited for.
    assert!(!transcript.contains("waiting up to"), "{transcript}");
}

/// A checkout `slow` whose `git status` writes `started` into the returned state directory and
/// then waits while `slow` exists there.
#[cfg(unix)]
fn slow_probe_fixture() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let state = temp.path().join("state");
    fs::create_dir_all(&tools).unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("slow"), "").unwrap();
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &home.join("repos/slow"),
        "git@github.com:org/slow.git",
        true,
    );
    let state_word = shell_word(&state);
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\ncase \"$2:$3\" in */slow:status) : > {state_word}/started; while [ -e {state_word}/slow ]; do /bin/sleep 0.05; done ;; esac\nexec {} \"$@\"\n",
            shell_word(&support::real_tool("git"))
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    (temp, home, config, tools, state)
}

#[cfg(unix)]
#[test]
fn inventory_half_saved_config_during_a_scan_is_a_notice_and_the_repaired_save_completes() {
    let (_temp, home, config, tools, state) = slow_probe_fixture();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["slow", "pending"], Vec::new()),
            (
                vec![
                    "Ctrl+r retries · config changed on disk but did not load:",
                    "· previous configuration stays",
                    "absent: problem",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Local + registrations",
                    "clean",
                    "Config changed on disk · reloaded",
                    "absent: ! Config changed on disk · reloaded",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        132,
        |action| match action {
            0 => {
                wait_for_file(&state.join("started"));
                fs::write(&config, "root = [\n").unwrap();
            }
            1 => {
                // The repaired save lands while the first probe is still held.
                fs::write(&config, "root = \"repos\"\n# repaired\n").unwrap();
                fs::remove_file(state.join("slow")).unwrap();
            }
            _ => {}
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_broken_config_saved_during_a_scan_completes_the_scan_with_the_previous_one() {
    let (_temp, home, config, tools, state) = slow_probe_fixture();
    // The notice names the refresh key of the configuration that stays.
    fs::write(
        &config,
        "root = \"repos\"\n[inventory.keys.normal]\nrefresh = [\"Ctrl+o\"]\n",
    )
    .unwrap();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["slow", "pending"], Vec::new()),
            (
                vec![
                    "Ctrl+o retries · config changed on disk but did not load:",
                    "· previous configuration stays",
                    "absent: Ctrl+r",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "clean",
                    "absent: pending",
                    "absent: Scanning local repositories",
                    "Ctrl+o retries · config changed on disk but did not load:",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        132,
        |action| match action {
            0 => {
                wait_for_file(&state.join("started"));
                fs::write(&config, "root = [\n").unwrap();
            }
            1 => fs::remove_file(state.join("slow")).unwrap(),
            _ => {}
        },
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), "root = [\n");
}

#[cfg(unix)]
#[test]
fn inventory_config_reload_waits_until_an_open_confirmation_closes() {
    let (_temp, home, config, tools, state) = slow_probe_fixture();
    tracked_repo(&home.join("repos/ok"), "git@github.com:org/ok.git");
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["ok", "clean", "pending"], b"k".to_vec()),
            (vec!["selected: ok", "pending"], b"d".to_vec()),
            // `x` is the new cancel key; with the old bindings still active it does nothing,
            // and Esc closes the popup. A reload under the popup would make `x` cancel and
            // Esc then quit, so the reload notice never shows.
            (
                vec!["DELETE", "pair: Esc cancel", "Delete · ok"],
                b"x\x1b".to_vec(),
            ),
            (
                vec![
                    "NORMAL ·",
                    "Config changed on disk · reloaded",
                    "clean",
                    "absent: stale",
                    "selected: ok",
                ],
                b"d".to_vec(),
            ),
            (vec!["DELETE", "Delete · ok"], b"x".to_vec()),
            (
                vec!["NORMAL ·", "Delete cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        24,
        132,
        |action| {
            if action == 2 {
                wait_for_file(&state.join("started"));
                let mut text = fs::read_to_string(&config).unwrap();
                text.push_str("[inventory.keys.popup]\ncancel = [\"x\"]\n");
                fs::write(&config, text).unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_exit_shares_one_bound_between_a_blocked_scan_and_a_stuck_provider() {
    use std::os::unix::ffi::OsStrExt;
    let fixture = RemoteFixture::new();
    fixture.bitbucket.hold();
    let git = fixture.root.join("stalled/.git");
    fs::create_dir_all(&git).unwrap();
    let fifo = std::ffi::CString::new(git.join("config").as_os_str().as_bytes()).unwrap();
    // SAFETY: the path is a valid NUL-terminated string.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
    let mut asked = None;
    let transcript = run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[(
            vec!["Scanning local repositories", "bitbucket.org: loading"],
            b"q".to_vec(),
        )],
        32,
        132,
        0,
        |_, _, _| asked = Some(Instant::now()),
    );
    let exited = asked.unwrap().elapsed();
    // One 2 s budget for both waits, plus load headroom; two budgets in a row take 4 s.
    assert!(
        exited < Duration::from_millis(3000),
        "exited after {exited:?}"
    );
    assert!(
        transcript.contains("lager: waiting up to 2 s for background work to stop…"),
        "{transcript}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_refresh_during_a_held_provider_request_fetches_again_with_the_new_wildcards() {
    let fixture = RemoteFixture::new();
    fixture.hold_gh();
    let pids = fixture.state.join("gh.pids");
    let mut screen = String::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec!["bitbucket.org: ready", "github.com: loading"],
                vec![0x12],
            ),
            (
                vec!["NORMAL · 4 rows", "github.com: loading"],
                b"j".to_vec(),
            ),
            (vec!["github.com: ready", "2 problems"], b"p".to_vec()),
            // Both problems are lookups of declared repositories the fake does not list.
            (
                vec![
                    "Problems / 2",
                    "lookup · github.com/org/added",
                    "lookup · github.com/org/explicit",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action, _, frame| match action {
            0 => {
                // The request is running with the previous wildcards when Ctrl+r arrives.
                wait_for_file(&pids);
                let config = REMOTE_CONFIG
                    .replace("{BASE}", &fixture.bitbucket.base)
                    .replace(
                        "[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"skip\"]\n",
                        "[[repositories]]\nurl = \"github.com/org/added\"\n",
                    );
                assert!(!config.contains("org/*"));
                fs::write(&fixture.config, config).unwrap();
            }
            1 => {
                // The refresh starts a second request while the first is still held.
                let deadline = Instant::now() + Duration::from_secs(10);
                while fs::read_to_string(&pids)
                    .unwrap_or_default()
                    .split_whitespace()
                    .count()
                    < 2
                {
                    assert!(Instant::now() < deadline, "no second gh request");
                    std::thread::sleep(Duration::from_millis(10));
                }
                fixture.release_gh();
            }
            _ => screen = screen_text(frame, 32, 132),
        },
    );
    assert!(screen.contains("github.com: ready"), "{screen}");
}

/// A home with a fake `gh` on PATH that logs its calls and keeps the repository's state.
#[cfg(unix)]
struct GhFixture {
    temp: tempfile::TempDir,
    home: std::path::PathBuf,
    config: std::path::PathBuf,
    bin: std::path::PathBuf,
    state: std::path::PathBuf,
    log: std::path::PathBuf,
}

#[cfg(unix)]
impl GhFixture {
    fn new(config: &str) -> Self {
        let temp = temp_dir();
        let home = temp.path().join("home");
        fs::create_dir_all(home.join("repos")).unwrap();
        let (bin, state) = support::install_fake_gh(temp.path());
        let path = temp.path().join("config.toml");
        fs::write(&path, format!("root = \"repos\"\n\n{config}")).unwrap();
        Self {
            log: temp.path().join("gh-args"),
            temp,
            home,
            config: path,
            bin,
            state,
        }
    }

    fn command(&self) -> Command {
        let mut command = support::lager_with_path(&self.home, &self.config, Some(&self.bin));
        command
            .env("GH_ARGS_LOG", &self.log)
            .env("GH_STATE", &self.state)
            .arg("tui");
        command
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The calls apart from the owner lookup that opening Create repository starts.
    fn calls_without_owners(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| !call.contains(" api user"))
            .collect()
    }

    /// The calls apart from `repo view`, which also looks up declared rows without a checkout.
    fn actions(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| !call.contains(" repo view "))
            .collect()
    }

    fn config_text(&self) -> String {
        fs::read_to_string(&self.config).unwrap()
    }

    /// A clean checkout of `org/<name>` whose branch is level with its remote-tracking ref.
    fn checkout(&self, name: &str) -> std::path::PathBuf {
        let path = self.home.join("repos/org").join(name);
        init_repo(&path, &format!("git@github.com:org/{name}.git"), true);
        run_git(&path, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        run_git(&path, &["branch", "--set-upstream-to=origin/main"]);
        path
    }
}

#[cfg(unix)]
#[test]
fn inventory_github_rows_offer_the_remote_actions_and_bitbucket_rows_do_not() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"archive\"]\n\n\
         [providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n\n\
         [[repositories]]\nurl = \"bitbucket.org/team/tool\"\n",
    );
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning"],
                b"/demo\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "/ demo"], b"r".to_vec()),
            (
                vec![
                    "Remote · demo",
                    "github.com",
                    "not in remote_actions (add \"visibility\")",
                    "not in remote_actions (add \"rename\")",
                    "pair: a Archive",
                    "absent: Unarchive",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], b"\x10everywhere".to_vec()),
            (vec!["PALETTE", "▸ Delete everywhere…"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: PALETTE"], b"\x7f".to_vec()),
            (vec!["NORMAL · 2 rows"], b"/tool\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ tool"], b"\x10everywhere".to_vec()),
            (
                vec!["PALETTE", "> everywhere█", "absent: Delete everywhere"],
                [vec![127; 10], b"delete".to_vec()].concat(),
            ),
            // The row's own Delete stays: the palette lists it, only GitHub's line is missing.
            (
                vec![
                    "PALETTE",
                    "> delete█",
                    "▸ Delete …",
                    "absent: Delete everywhere",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: PALETTE"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(fixture.actions().is_empty(), "{:?}", fixture.calls());
}

#[cfg(unix)]
#[test]
fn inventory_remote_states_come_from_the_catalog_and_lookups_and_missing_blocks_clone() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\n\n\
         [[repositories]]\nurl = \"github.com/org/listed\"\n\n\
         [[repositories]]\nurl = \"github.com/org/gone\"\n\n\
         [[repositories]]\nurl = \"github.com/org/old\"\n\n\
         [[repositories]]\nurl = \"github.com/other/broken\"\n\n\
         [[repositories]]\nurl = \"github.com/other/kept\"\n",
    );
    // The catalog lists only org/listed; other/kept exists beyond what the account lists.
    fs::write(
        fixture.state.join("catalog"),
        r#"[{"data":{"viewer":{"repositories":{"nodes":[{"name":"listed","isArchived":false,"isPrivate":false,"sshUrl":"git@github.com:org/listed.git","owner":{"login":"org"}}],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}}]"#,
    )
    .unwrap();
    fs::write(fixture.state.join("free"), "org/gone").unwrap();
    // org/old is a former name GitHub redirects; other/broken fails the lookup otherwise.
    fs::write(fixture.state.join("redirects"), "org/old org/new\n").unwrap();
    fs::write(fixture.state.join("broken"), "other/broken").unwrap();
    let mut command = fixture.command();
    command.arg("--remote");
    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 5 rows · 1 problem", "github.com: ready"],
                b"/gone\r".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "gone",
                    "pair: org missing",
                    "absent: github.com/org/gone",
                ],
                b"i".to_vec(),
            ),
            (
                vec![
                    "Inspect / gone",
                    "pair: Remote missing",
                    "absent: not found",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x10clone".to_vec(),
            ),
            (
                vec![
                    "Actions · gone",
                    "pair: only not",
                    "pair: register not",
                    "not found on github.com",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Actions ·"], b"\x7f".to_vec()),
            (vec!["NORMAL · 5 rows"], b"/kept\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ kept"], b"i".to_vec()),
            (
                vec!["Inspect / kept", "pair: Remote private", "absent: not on"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 5 rows"], b"/listed\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ listed"], b"i".to_vec()),
            (
                vec!["Inspect / listed", "pair: Remote public"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 5 rows"], b"/org/old\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ org/old"], b"i".to_vec()),
            (
                vec!["Inspect / old", "pair: Remote private", "absent: not on"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 5 rows"], b"/broken\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ broken"], b"i".to_vec()),
            // A failed lookup leaves the state unknown, never missing.
            (
                vec!["Inspect / broken", "absent: Remote  ", "absent: not on"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Inspect /"], b"q".to_vec()),
        ],
        32,
        132,
        // The failed lookup is a session problem.
        1,
        |_| {},
    );
    // Only the repositories the catalog did not list are looked up.
    let mut views = fixture
        .calls()
        .into_iter()
        .filter(|call| call.contains("repo view"))
        .collect::<Vec<_>>();
    views.sort();
    assert_eq!(
        views,
        [
            "github.com repo view org/gone --json nameWithOwner,isArchived,visibility",
            "github.com repo view org/old --json nameWithOwner,isArchived,visibility",
            "github.com repo view other/broken --json nameWithOwner,isArchived,visibility",
            "github.com repo view other/kept --json nameWithOwner,isArchived,visibility",
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_looks_up_declared_repositories_without_a_checkout_while_discovery_is_off() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\n\n\
         [[repositories]]\nurl = \"github.com/org/gone\"\n\n\
         [[repositories]]\nurl = \"github.com/org/kept\"\n\n\
         [[repositories]]\nurl = \"github.com/other/broken\"\n",
    );
    fs::write(fixture.state.join("free"), "org/gone").unwrap();
    fs::write(fixture.state.join("broken"), "other/broken").unwrap();
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (
                vec![
                    "NORMAL · 3 rows",
                    "gone",
                    "pair: org missing",
                    "broken",
                    "kept",
                ],
                b"/gone\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "/ gone"], b"i".to_vec()),
            (
                vec![
                    "Inspect / gone",
                    "pair: Remote missing",
                    "absent: not found",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 3 rows"], b"/kept\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ kept"], b"i".to_vec()),
            (
                vec!["Inspect / kept", "pair: Remote private", "absent: not on"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /"],
                b"\x7f".to_vec(),
            ),
            (vec!["NORMAL · 3 rows"], b"/broken\r".to_vec()),
            (vec!["NORMAL · 1 row", "/ broken"], b"i".to_vec()),
            // A failed lookup leaves the state unknown, never missing.
            (
                vec!["Inspect / broken", "absent: Remote  ", "absent: not on"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Inspect /", "absent: problem"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        // A failed lookup with discovery off is no session problem.
        0,
        |_| {},
    );
    let mut calls = fixture.calls();
    calls.sort();
    assert_eq!(
        calls,
        [
            "github.com repo view org/gone --json nameWithOwner,isArchived,visibility",
            "github.com repo view org/kept --json nameWithOwner,isArchived,visibility",
            "github.com repo view other/broken --json nameWithOwner,isArchived,visibility",
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_c_creates_a_github_repository_and_clones_it_into_a_new_row() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    let remotes = fixture.temp.path().join("remotes");
    let remote = remotes.join("org/demo.git");
    fs::create_dir_all(&remote).unwrap();
    run_git(&remote, &["init", "--bare", "-q"]);
    let gitconfig = fixture.temp.path().join("gitconfig");
    fs::write(
        &gitconfig,
        format!(
            "[url \"file://{}/\"]\n    insteadOf = git@github.com:\n",
            remotes.display()
        ),
    )
    .unwrap();
    let mut command = fixture.command();
    command.env("GIT_CONFIG_GLOBAL", &gitconfig);
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL", "absent: Scanning"],
                b"\x10create repository".to_vec(),
            ),
            (
                vec!["PALETTE", "pair: repository… c", "absent: New repository"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: PALETTE"], b"c".to_vec()),
            (
                vec![
                    "CREATE",
                    "Create repository",
                    "on GitHub",
                    "pair: org you",
                    "absent: Visibility",
                    "absent: Register",
                    "↑↓ choose · Tab take · Esc cancel",
                    "Scan complete · 0 repositories · 0 registrations",
                ],
                b"org\tdemo".to_vec(),
            ),
            (
                vec![
                    "pair: Name demo█",
                    "pair: Remote [x]",
                    "pair: [x] github.com/org/demo",
                    "pair: Visibility (•)",
                    "(•) private   ( ) public",
                    "pair: Clone [x]",
                    "pair: [x] ~/repos/org/demo",
                    "pair: Register [x]",
                    "description",
                    "absent: .gitignore",
                    "absent: License",
                    "absent: Template",
                    "absent: not with Template",
                    "absent: needs Remote",
                    "absent: git init",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"\t\t\t ".to_vec(),
            ),
            (vec!["( ) private   (•) public"], b"\x1b[D".to_vec()),
            (vec!["(•) private   ( ) public"], b"\r".to_vec()),
            (
                vec![
                    "Batch / Clone + register",
                    "pair: SUCCEEDED github.com/org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /", "explicit"], b"q".to_vec()),
        ],
        40,
        132,
    );
    assert_eq!(
        fixture.calls(),
        [
            "github.com api user --hostname github.com --jq .login",
            "github.com api user/orgs --hostname github.com --paginate --jq .[].login",
            "github.com auth status --hostname github.com",
            "github.com repo view org/demo --json nameWithOwner,isArchived,visibility",
            "github.com repo create org/demo --private",
        ]
    );
    assert!(fixture.home.join("repos/org/demo/.git").is_dir());
    assert!(fixture.config_text().contains("org/demo"));
}

/// The Job popup is modal: keys typed while GitHub works open no popup, and the clone batch
/// follows the finished create in the same popup.
#[cfg(unix)]
#[test]
fn inventory_c_create_runs_in_the_job_popup_then_goes_on_to_its_clone_batch() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    let hold = fixture.state.join("hold-create");
    fs::write(&hold, "").unwrap();
    let remotes = fixture.temp.path().join("remotes");
    let remote = remotes.join("org/demo.git");
    fs::create_dir_all(&remote).unwrap();
    run_git(&remote, &["init", "--bare", "-q"]);
    let gitconfig = fixture.temp.path().join("gitconfig");
    fs::write(
        &gitconfig,
        format!(
            "[url \"file://{}/\"]\n    insteadOf = git@github.com:\n",
            remotes.display()
        ),
    )
    .unwrap();
    let mut command = fixture.command();
    command.env("GIT_CONFIG_GLOBAL", &gitconfig);
    run_inventory_pty_actions_with_hook(
        &mut command,
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (vec!["CREATE", "Create repository"], b"org\tdemo".to_vec()),
            (vec!["demo█"], b"\r".to_vec()),
            (
                vec![
                    "JOB",
                    "Create · org/demo",
                    "0 / 1",
                    "▸ create on GitHub",
                    "Creating org/demo on github.com…",
                    "absent: CREATE",
                ],
                b"\x10\x1b".to_vec(),
            ),
            // The palette key never opens the palette; Esc answers once it was read.
            (
                vec![
                    "! Create finishes once GitHub has created",
                    "absent: PALETTE",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Batch / Clone + register",
                    "pair: SUCCEEDED github.com/org/demo",
                    "absent: Create ·",
                    "absent: PALETTE",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /", "explicit"], b"q".to_vec()),
        ],
        40,
        132,
        |index| {
            if index == 4 {
                fs::remove_file(&hold).unwrap();
            }
        },
    );
    assert!(fixture.home.join("repos/org/demo/.git").is_dir());
    assert!(fixture.config_text().contains("org/demo"));
}

#[cfg(unix)]
#[test]
#[ignore = "the popup hides .gitignore, License and Template until it lists GitHub's choices"]
fn inventory_c_passes_description_readme_gitignore_and_license_to_gh() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    let before = fixture.config_text();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "on GitHub", "pair: org you"],
                b"org\tdemo\t-a demo".to_vec(),
            ),
            (vec!["-a demo█"], b"\t\t\t ".to_vec()),
            (vec!["pair: README [x]"], b"\t-Rust\tmit\t\t \t ".to_vec()),
            (
                vec![
                    "pair: .gitignore -Rust",
                    "pair: License mit",
                    "pair: Clone [",
                    "pair: Register [",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "github.com/org/demo: created",
                    "absent: CREATE",
                    "✓ create on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Create ·"], b"q".to_vec()),
        ],
        40,
        132,
    );
    assert_eq!(
        fixture.calls_without_owners(),
        [
            "github.com auth status --hostname github.com",
            "github.com repo view org/demo --json nameWithOwner,isArchived,visibility",
            "github.com repo create org/demo --private --description=-a demo --add-readme --gitignore=-Rust --license=mit",
        ]
    );
    assert_eq!(fixture.config_text(), before);
}

/// A filled Template disables README, .gitignore and License; their earlier values stay in the
/// form and never reach gh, and Tab steps over them.
#[cfg(unix)]
#[test]
#[ignore = "the popup hides .gitignore, License and Template until it lists GitHub's choices"]
fn inventory_c_template_disables_readme_gitignore_and_license() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    fs::write(fixture.state.join("readable"), "org/starter\n").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "on GitHub", "pair: org you"],
                b"org\tdemo\t\t\t\t \tRust\t\torg/starter".to_vec(),
            ),
            (
                vec![
                    "org/starter█",
                    "pair: README [x]",
                    "pair: [x] not",
                    "pair: .gitignore not",
                    "pair: License not",
                    "absent: Rust",
                ],
                b"\x1b[Z ".to_vec(),
            ),
            (vec!["( ) private   (•) public"], b"\t\t \t ".to_vec()),
            (vec!["pair: Clone [", "pair: Register ["], b"\r".to_vec()),
            (
                vec![
                    "github.com/org/demo: created",
                    "absent: CREATE",
                    "✓ create on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Create ·"], b"q".to_vec()),
        ],
        40,
        132,
    );
    assert_eq!(
        fixture.calls_without_owners(),
        [
            "github.com auth status --hostname github.com",
            "github.com repo view org/demo --json nameWithOwner,isArchived,visibility",
            "github.com repo view org/starter --json nameWithOwner,isArchived,visibility",
            "github.com repo create org/demo --public --template=org/starter",
        ]
    );
}

#[cfg(unix)]
#[test]
#[ignore = "the popup hides .gitignore, License and Template until it lists GitHub's choices"]
fn inventory_c_clearing_template_brings_back_readme_gitignore_and_license() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "on GitHub", "pair: org you"],
                b"org\tdemo\t\t\t\t \tRust\tmit\torg/starter".to_vec(),
            ),
            (
                vec![
                    "org/starter█",
                    "pair: [x] not",
                    "pair: License not",
                    "absent: Rust",
                    "absent: mit",
                ],
                b"\x15".to_vec(),
            ),
            (
                vec![
                    "pair: README [x]",
                    "pair: .gitignore Rust",
                    "pair: License mit",
                    "absent: not with Template",
                ],
                b"\t \t ".to_vec(),
            ),
            (vec!["pair: Clone [", "pair: Register ["], b"\r".to_vec()),
            (
                vec![
                    "github.com/org/demo: created",
                    "absent: CREATE",
                    "✓ create on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Create ·"], b"q".to_vec()),
        ],
        40,
        132,
    );
    assert_eq!(
        fixture.calls_without_owners(),
        [
            "github.com auth status --hostname github.com",
            "github.com repo view org/demo --json nameWithOwner,isArchived,visibility",
            "github.com repo create org/demo --private --add-readme --gitignore=Rust --license=mit",
        ]
    );
}

/// A description wider than the form stays on its line: focused it shows its end and the
/// cursor, unfocused its start, and the lines below keep their place. The form is 104 columns
/// wide, narrower only on a narrower terminal.
#[cfg(unix)]
#[test]
fn inventory_c_keeps_a_long_description_on_one_line() {
    // 40×80 leaves a 48-column box, 40×132 the 74 columns of the 104-column form; the text
    // starts after the border and a space and ends before a space and the border.
    for (rows, cols, tail, head) in [(40, 80, 39, 43), (40, 132, 65, 69)] {
        keeps_a_long_description_on_one_line(rows, cols, tail, head);
    }
}

#[cfg(unix)]
fn keeps_a_long_description_on_one_line(rows: u16, cols: u16, tail: usize, head: usize) {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    let description = format!("{}end", "x".repeat(400));
    let tail = format!("pair: Description …{}end█", "x".repeat(tail));
    let head = format!("pair: Description {}…", "x".repeat(head));
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "on GitHub", "pair: org you"],
                format!("org\tdemo\t{description}").into_bytes(),
            ),
            (
                vec![
                    &tail,
                    "pair: [x] github.com/org/demo",
                    "(•) private   ( ) public",
                    "pair: Register [x]",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"\t".to_vec(),
            ),
            (
                vec![
                    &head,
                    "pair: Register [x]",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        rows,
        cols,
    );
    assert!(fixture.calls_without_owners().is_empty());
}

#[cfg(unix)]
#[test]
#[ignore = "the popup hides .gitignore, License and Template until it lists GitHub's choices"]
fn inventory_c_refuses_an_unreadable_template_before_creating() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    // The refusal is recorded in Problems, so the inventory exits with 1.
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "on GitHub", "pair: org you"],
                b"org\tdemo\t\t\t\t\t\t\torg/nope\r".to_vec(),
            ),
            (
                vec![
                    "CREATE",
                    "Rejected: template org/nope not found or not readable",
                    "github.com/org/demo: failed, the form shows why",
                    "org/nope",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
        1,
        |_| {},
    );
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo create"))
    );
    assert!(!fixture.home.join("repos/org/demo").exists());
}

#[cfg(unix)]
#[test]
fn inventory_c_creates_a_local_only_repository_without_a_provider() {
    let fixture = GhFixture::new("");
    let before = fixture.config_text();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec![
                    "CREATE",
                    "Create repository",
                    "local only",
                    "pair: Remote [",
                    "no GitHub provider",
                    "pair: Description needs",
                    "pair: Visibility needs",
                    "pair: README [",
                    "pair: Clone [x]",
                    "pair: Register [x]",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"org\tdemo".to_vec(),
            ),
            (vec!["git init at ~/repos/org/demo"], b"\r".to_vec()),
            (
                vec![
                    "Created org/demo at ~/repos/org/demo",
                    "absent: CREATE",
                    "pair: demo org",
                    "unregistered",
                ],
                b"i".to_vec(),
            ),
            (vec!["Inspect / demo", "No origin"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: Inspect /"], b"q".to_vec()),
        ],
        40,
        132,
    );
    assert!(fixture.home.join("repos/org/demo/.git").is_dir());
    assert_eq!(fixture.config_text(), before);
    assert!(fixture.calls().is_empty());
}

#[cfg(unix)]
#[test]
fn inventory_c_refuses_a_local_only_repository_where_the_folder_is_taken() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    let taken = fixture.home.join("repos/org/taken");
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, "keep\n").unwrap();
    let folder = fixture.home.join("repos/org/folder");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes"), "keep\n").unwrap();
    let before = fixture.config_text();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["on GitHub", "pair: org you"],
                b"org\ttaken\t\t ".to_vec(),
            ),
            (
                vec![
                    "local only",
                    "pair: Remote [",
                    "pair: ] github.com/org/taken",
                    "pair: Description needs",
                    "pair: Visibility needs",
                    "pair: README [",
                    "pair: Clone [x]",
                    "git init at ~/repos/org/taken",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Rejected: destination already exists", "CREATE"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"c".to_vec(),
            ),
            (
                vec!["on GitHub", "pair: org you"],
                b"org\tfolder\t\t ".to_vec(),
            ),
            (vec!["git init at ~/repos/org/folder"], b"\r".to_vec()),
            (
                vec!["Rejected: destination already exists", "CREATE"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
    );
    assert_eq!(fs::read_to_string(&taken).unwrap(), "keep\n");
    assert_eq!(fs::read_to_string(folder.join("notes")).unwrap(), "keep\n");
    assert!(!folder.join(".git").exists());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(fixture.config_text(), before);
    assert!(fixture.calls_without_owners().is_empty());
}

#[cfg(unix)]
#[test]
fn inventory_c_refuses_an_owner_or_name_that_is_not_one_path_segment() {
    let fixture = GhFixture::new("");
    let before = fixture.config_text();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (vec!["local only"], b"-x\tdemo\r".to_vec()),
            (
                vec![
                    "Rejected: owner: use letters, digits, -, _ and . without a",
                    "leading -",
                    "git init at …",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"\x1b[Z\x15a/b\r".to_vec(),
            ),
            (
                vec!["Rejected: owner:", "a/b█"],
                b"\x15org\t\x15..\r".to_vec(),
            ),
            (vec!["Rejected: name:", "..█"], b"\x15\r".to_vec()),
            (
                vec!["Rejected: name:", "absent: ..█", "absent: demo"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        // The tallest form, local only with a two-row rejection, fits 40 rows.
        40,
        80,
    );
    assert_eq!(fs::read_dir(fixture.home.join("repos")).unwrap().count(), 0);
    assert_eq!(fixture.config_text(), before);
}

/// While Owner has focus, the login and its organizations take the place of the lines below
/// it; typing filters them, ↓ moves the highlight and Tab takes it.
#[cfg(unix)]
#[test]
fn inventory_c_owner_picker_takes_an_organization_from_gh() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    fs::write(fixture.state.join("user"), "nikbrunner\n").unwrap();
    fs::write(fixture.state.join("orgs"), "black-atom-industries\nacme\n").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec![
                    "CREATE",
                    "pair: nikbrunner you",
                    "pair: black-atom-industries org",
                    "pair: acme org",
                    "absent: Register",
                    "↑↓ choose · Tab take · Esc cancel",
                ],
                b"A".to_vec(),
            ),
            (
                vec![
                    "A█",
                    "pair: black-atom-industries org",
                    "pair: acme org",
                    "absent: nikbrunner",
                ],
                b"\x1b[B\x1b[B\x1b[A\t".to_vec(),
            ),
            (
                vec![
                    "pair: Owner black-atom-industries",
                    "pair: [x] github.com/black-atom-industries/name",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"some-longer-name-x\t\t\t\x1b[C".to_vec(),
            ),
            // The whole address shows at 100 columns.
            (
                vec![
                    "pair: [x] github.com/black-atom-industries/some-longer-name-x",
                    "( ) private   (•) public",
                ],
                b"\t\t \t ".to_vec(),
            ),
            (vec!["pair: Clone [", "pair: Register ["], b"\r".to_vec()),
            (
                vec![
                    "github.com/black-atom-industries/some-longer-name-x: created",
                    "absent: CREATE",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Create ·"], b"q".to_vec()),
        ],
        40,
        100,
    );
    assert_eq!(
        fixture.calls(),
        [
            "github.com api user --hostname github.com --jq .login",
            "github.com api user/orgs --hostname github.com --paginate --jq .[].login",
            "github.com auth status --hostname github.com",
            "github.com repo view black-atom-industries/some-longer-name-x --json nameWithOwner,isArchived,visibility",
            "github.com repo create black-atom-industries/some-longer-name-x --public",
        ]
    );
}

/// Enter on Owner creates from the typed text; its rejection shows in place of the picker until
/// the next key, and the picker takes that key as usual.
#[cfg(unix)]
#[test]
fn inventory_c_enter_on_owner_shows_the_rejection_over_the_picker() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("orgs"), "acme\n").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (vec!["CREATE", "pair: acme org"], b"org\r".to_vec()),
            (
                vec![
                    "Rejected: name:",
                    "pair: Remote [x]",
                    "absent: you",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"\x7f".to_vec(),
            ),
            (
                vec!["or█", "pair: org you", "absent: Rejected"],
                b"\x15\r".to_vec(),
            ),
            (vec!["Rejected: owner:", "absent: you"], b"\x1b[B".to_vec()),
            (
                vec!["pair: org you", "pair: acme org", "absent: Rejected"],
                b"\t".to_vec(),
            ),
            (
                vec!["pair: Owner acme", "Tab next · Space tick"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
    );
    assert!(fixture.calls_without_owners().is_empty());
}

/// With Remote off, Owner offers the owner folders under root; a name that matches none is
/// taken as typed.
#[cfg(unix)]
#[test]
fn inventory_c_owner_picker_offers_root_folders_without_remote() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    for folder in ["alpha", "beta", ".hidden"] {
        fs::create_dir_all(fixture.home.join("repos").join(folder)).unwrap();
    }
    fs::write(fixture.home.join("repos/notes"), "keep\n").unwrap();
    // A repository directly under root is no owner.
    init_repo_without_origin(&fixture.home.join("repos/solo"));
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "pair: org you", "absent: alpha"],
                b"org\t\t\t ".to_vec(),
            ),
            (
                vec!["local only", "pair: Remote ["],
                b"\x1b[Z\x1b[Z".to_vec(),
            ),
            (
                vec!["org█", "no match", "↑↓ choose · Tab take · Esc cancel"],
                b"\t".to_vec(),
            ),
            (
                vec!["pair: Owner org", "Tab next · Space tick"],
                b"\x1b[Z\x15".to_vec(),
            ),
            (
                vec![
                    "alpha",
                    "beta",
                    "absent: .hidden",
                    "absent: notes",
                    "absent: you",
                ],
                b"sol".to_vec(),
            ),
            (vec!["sol█", "no match"], b"\x15be\t".to_vec()),
            (vec!["pair: Owner beta"], b"demo".to_vec()),
            (vec!["git init at ~/repos/beta/demo"], b"\r".to_vec()),
            (
                vec!["Created beta/demo at ~/repos/beta/demo", "absent: CREATE"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
    );
    assert!(fixture.home.join("repos/beta/demo/.git").is_dir());
}

/// A text field is a box: its label stands on the middle row, the text starts after the border
/// and a space, and the owners list opens below the box in the control column.
#[cfg(unix)]
#[test]
fn inventory_c_draws_a_box_around_a_text_field() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (vec!["CREATE", "pair: org you"], b"org".to_vec()),
            (vec!["│ org█", "pair: org you"], b"\x1b".to_vec()),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        40,
        132,
        0,
        |action, _, frame| {
            if action != 2 {
                return;
            }
            let screen = screen_text(frame, 40, 132);
            let lines: Vec<&str> = screen.lines().collect();
            let column = |line: &str, needle: &str| {
                line.find(needle)
                    .map(|byte| line[..byte].chars().count())
                    .unwrap()
            };
            let text = lines
                .iter()
                .position(|line| line.contains("│ org█"))
                .unwrap();
            assert!(lines[text].contains("Owner"), "{}", lines[text]);
            // The first corner is the popup's own.
            let top = lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line.contains('┌'))
                .nth(1)
                .map(|(row, _)| row)
                .unwrap();
            let bottom = lines
                .iter()
                .position(|line| line.contains('└') && line.contains("──"))
                .unwrap();
            assert_eq!((top + 1, bottom), (text, text + 1), "{screen}");
            let left = column(lines[top], "┌");
            assert_eq!(column(lines[text], "│ org█"), left, "{screen}");
            let owner = lines
                .iter()
                .position(|line| line.contains("org") && line.contains("you"))
                .unwrap();
            assert_eq!(owner, bottom + 1, "{screen}");
            assert_eq!(column(lines[owner], "org"), left, "{screen}");
        },
    );
}

/// Below 72 columns every label stands on its own row above its control, and labels, boxes and
/// ticks start on one column.
#[cfg(unix)]
#[test]
fn inventory_c_stacks_the_labels_on_a_narrow_terminal() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (vec!["CREATE", "pair: org you"], b"org\tdemo\t".to_vec()),
            (
                vec![
                    "pair: [x] github.com/org/demo",
                    "pair: [x] ~/repos/org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        48,
        60,
        0,
        |action, _, frame| {
            if action != 2 {
                return;
            }
            let screen = screen_text(frame, 48, 60);
            let lines: Vec<&str> = screen.lines().collect();
            let column = |line: &str, needle: &str| {
                line.find(needle)
                    .map(|byte| line[..byte].chars().count())
                    .unwrap()
            };
            // The popup spans the rows from its top to its bottom corner.
            let popup = lines.iter().position(|line| line.contains('┌')).unwrap()
                ..lines.iter().rposition(|line| line.contains('┘')).unwrap();
            let row = |needle: &str| {
                popup
                    .clone()
                    .find(|row| lines[*row].contains(needle))
                    .unwrap()
            };
            let (owner, remote) = (row("Owner"), row("Remote"));
            let boxes: Vec<usize> = popup
                .clone()
                .skip(1)
                .filter(|row| lines[*row].contains('┌'))
                .collect();
            assert_eq!(boxes.len(), 3, "{screen}");
            assert_eq!(boxes[0], owner + 1, "{screen}");
            assert_eq!(remote + 1, row("[x] github.com/org/demo"), "{screen}");
            let left = column(lines[owner], "Owner");
            for label in [
                "Name",
                "Description",
                "Remote",
                "Visibility",
                "README",
                "Register",
            ] {
                assert_eq!(column(lines[row(label)], label), left, "{label}\n{screen}");
            }
            for top in &boxes {
                assert_eq!(column(lines[*top], "┌"), left, "{screen}");
            }
            for tick in ["[x] github.com", "(•) private", "[x] ~/repos"] {
                assert_eq!(column(lines[row(tick)], tick), left, "{tick}\n{screen}");
            }
        },
    );
}

/// A form taller than the terminal scrolls to keep the focused line in view, also while a
/// rejection stands.
#[cfg(unix)]
#[test]
fn inventory_c_scrolls_to_the_focused_line_on_a_short_terminal() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec!["CREATE", "pair: org you"],
                b"org\t\t\t\t\t\t\t".to_vec(),
            ),
            (
                vec![
                    "pair: Register [x]",
                    "Tab next · Space tick · Enter create · Esc cancel",
                    "absent: Owner",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: CREATE"], b"c".to_vec()),
            (vec!["CREATE", "pair: org you"], b"\x15a/b\r".to_vec()),
            (
                vec!["pair: Owner a/b█", "absent: Register"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Create repository cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
}

/// While gh answers, Owner shows a loading line. gh failing to list owners leaves Owner a plain
/// field, says why for as long as the form stays open, and creating still works.
#[cfg(unix)]
#[test]
fn inventory_c_says_why_gh_lists_no_owners_and_still_creates() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    fs::write(
        fixture.state.join("owners-fails"),
        "HTTP 401: Bad credentials (https://api.github.com/user)\n",
    )
    .unwrap();
    let hold = fixture.state.join("hold-owners");
    fs::write(&hold, "").unwrap();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(),
        &[
            (vec!["NORMAL", "absent: Scanning"], b"c".to_vec()),
            (
                vec![
                    "CREATE",
                    "loading owners…",
                    "absent: Visibility",
                    "↑↓ choose · Tab take · Esc cancel",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Owners unavailable: HTTP 401: Bad credentials",
                    "absent: loading owners…",
                    "pair: Remote [x]",
                    "Tab next · Space tick · Enter create · Esc cancel",
                ],
                b"org\tdemo".to_vec(),
            ),
            (
                vec!["demo█", "Owners unavailable: HTTP 401: Bad credentials"],
                b"\t\t\t\t\t \t ".to_vec(),
            ),
            (
                vec![
                    "pair: Owner org",
                    "pair: Clone [",
                    "pair: Register [",
                    "Owners unavailable: HTTP 401: Bad credentials",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "github.com/org/demo: created",
                    "absent: CREATE",
                    "✓ create on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Create ·"], b"q".to_vec()),
        ],
        40,
        132,
        |index| {
            if index == 1 {
                fs::remove_file(&hold).unwrap();
            }
        },
    );
    assert_eq!(
        fixture.calls(),
        [
            "github.com api user --hostname github.com --jq .login",
            "github.com auth status --hostname github.com",
            "github.com repo view org/demo --json nameWithOwner,isArchived,visibility",
            "github.com repo create org/demo --private",
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_renames_a_github_repository_and_moves_its_row() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"rename\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("free"), "org/demo-cli").unwrap();
    let checkout = fixture.checkout("demo");
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"rm".to_vec(),
            ),
            (
                vec!["Rename on github.com", "absent: same owner"],
                b"-cli".to_vec(),
            ),
            (
                vec![
                    "org/demo → org/demo-cli",
                    "~/repos/org/demo → ~/repos/org/demo-cli",
                    "repointed to github.com/org/demo-cli",
                    "registration rewritten",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "renamed to org/demo-cli, moved, redeclared",
                    "absent: Rename on",
                    "Rename · org/demo",
                    "4 / 4",
                    "✓ rename on GitHub",
                    "renamed to org/demo-cli",
                    "✓ set origin",
                    "✓ move the checkout",
                    "✓ rename the declaration",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo-cli"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(
        fixture
            .calls()
            .contains(&"github.com repo rename demo-cli --repo org/demo --yes".to_owned())
    );
    assert!(!checkout.exists());
    assert!(fixture.home.join("repos/org/demo-cli/.git").is_dir());
    assert!(
        fixture
            .config_text()
            .contains("\"github.com/org/demo-cli\"")
    );
}

/// The catalog lists `org/demo` as public and not archived.
#[cfg(unix)]
const PUBLIC_DEMO_CATALOG: &str = r#"[{"data":{"viewer":{"repositories":{"nodes":[{"name":"demo","isArchived":false,"isPrivate":false,"sshUrl":"git@github.com:org/demo.git","owner":{"login":"org"}}],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}}]"#;

#[cfg(unix)]
#[test]
fn inventory_r_shows_the_remote_lines_and_o_asks_which_remote_when_there_are_several() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\n\
         remote_actions = [\"archive\", \"rename\", \"visibility\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("catalog"), PUBLIC_DEMO_CATALOG).unwrap();
    let checkout = fixture.checkout("demo");
    run_git(
        &checkout,
        &[
            "remote",
            "add",
            "mirror",
            "https://bitbucket.org/org/demo.git",
        ],
    );
    let opened = fixture.temp.path().join("opened");
    desktop_stubs(
        &fixture.bin,
        &["open", "xdg-open"],
        &format!(
            "printf '%s\\n' \"$@\" > {tmp} && /bin/mv {tmp} {}",
            shell_word(&opened),
            tmp = shell_word(&opened.with_extension("tmp"))
        ),
    );
    let mut command = fixture.command();
    command.arg("--remote");
    run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "github.com: ready",
                    "absent: Scanning",
                    "selected: demo",
                ],
                b"r".to_vec(),
            ),
            (
                vec![
                    "REMOTE · 1 row",
                    "Remote · demo",
                    "github.com",
                    "pair: o Open",
                    "pair: browser origin,",
                    "pair: origin, mirror",
                    "pair: Visibility public",
                    "pair: a Archive",
                    "pair: m Move:",
                    "pair: name org",
                    "pair: p Publish",
                    "pair: GitHub already",
                    "j/k select · Enter choose · Esc close",
                ],
                b"o".to_vec(),
            ),
            (
                vec![
                    "REMOTE",
                    "pair: origin https://github.com/org/demo",
                    "pair: mirror https://bitbucket.org/org/demo",
                    "absent: Move:",
                ],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Opening https://bitbucket.org/org/demo in the browser",
                    "absent: REMOTE",
                ],
                b"rp".to_vec(),
            ),
            (
                vec!["Publish to GitHub unavailable: already on GitHub", "REMOTE"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], vec![0x10]),
            (vec!["PALETTE"], b"browse".to_vec()),
            (
                vec!["pair: browser r", "absent: No matching actions"],
                b"\x7f\x7f\x7f\x7f\x7f\x7frenam".to_vec(),
            ),
            (vec!["PALETTE", "No matching actions"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: PALETTE"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, _, frame| {
            if action == 7 {
                let screen = screen_text(frame, 32, 132);
                assert_eq!(
                    screen.matches("Open in browser").count(),
                    1,
                    "the palette lists Open in browser once:\n{screen}"
                );
            }
            if action == 3 {
                wait_for_file(&opened);
                assert_eq!(
                    fs::read_to_string(&opened).unwrap(),
                    "https://bitbucket.org/org/demo\n"
                );
            }
        },
    );
    assert!(
        !fixture.calls().iter().any(|call| {
            ["repo edit", "repo archive", "repo rename", "repo create"]
                .iter()
                .any(|verb| call.contains(verb))
        }),
        "{:?}",
        fixture.calls()
    );
}

#[cfg(unix)]
#[test]
fn inventory_r_v_a_and_m_change_visibility_archive_and_rename_on_github() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\n\
         remote_actions = [\"archive\", \"rename\", \"visibility\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("catalog"), PUBLIC_DEMO_CATALOG).unwrap();
    fs::write(fixture.state.join("visibility"), "PUBLIC").unwrap();
    fs::write(fixture.state.join("free"), "org/demo-cli").unwrap();
    let checkout = fixture.checkout("demo");
    let mut command = fixture.command();
    command.arg("--remote");
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "github.com: ready",
                    "absent: Scanning",
                    "selected: demo",
                ],
                b"rv".to_vec(),
            ),
            (
                vec!["Make private / org/demo", "absent: REMOTE"],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "github.com/org/demo: made private",
                    "Make private · org/demo",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Make private ·"], b"r".to_vec()),
            (vec!["REMOTE", "pair: Visibility private"], b"a".to_vec()),
            (
                vec!["github.com/org/demo: archived", "Archive · org/demo"],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Archive ·"], b"r".to_vec()),
            (vec!["REMOTE", "pair: a Unarchive"], b"m".to_vec()),
            (
                vec!["Rename on github.com", "absent: REMOTE"],
                b"-cli".to_vec(),
            ),
            (vec!["org/demo → org/demo-cli"], b"\r".to_vec()),
            (
                vec![
                    "renamed to org/demo-cli, moved, redeclared",
                    "absent: Rename on",
                    "Rename · org/demo",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Rename ·"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(
        fixture
            .actions()
            .into_iter()
            .filter(|call| call.contains(" repo "))
            .collect::<Vec<_>>(),
        [
            "github.com repo edit org/demo --visibility private --accept-visibility-change-consequences",
            "github.com repo archive org/demo --yes",
            "github.com repo rename demo-cli --repo org/demo --yes",
        ]
    );
    assert!(!checkout.exists());
    assert!(fixture.home.join("repos/org/demo-cli/.git").is_dir());
}

#[cfg(unix)]
#[test]
fn inventory_r_keeps_lines_the_provider_does_not_allow_visible_with_their_reason() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\n\n\
         [providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n\n\
         [[repositories]]\nurl = \"bitbucket.org/team/tool\"\n",
    );
    fixture.checkout("demo");
    init_repo_without_origin(&fixture.home.join("repos/org/scratch"));
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 3 rows", "absent: Scanning"],
                b"/demo\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "selected: demo"], b"r".to_vec()),
            (
                vec![
                    "Remote · demo",
                    "not in remote_actions (add \"visibility\")",
                    "not in remote_actions (add \"archive\")",
                    "not in remote_actions (add \"rename\")",
                    "pair: GitHub already",
                ],
                b"a".to_vec(),
            ),
            (
                vec![
                    "Archive unavailable: not in remote_actions (add \"archive\")",
                    "REMOTE",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], b"\x7f/scratch\r".to_vec()),
            (vec!["NORMAL · 1 row", "selected: scratch"], b"r".to_vec()),
            (
                vec![
                    "Remote · scratch",
                    "pair: Visibility no",
                    "not in remote_actions (add \"create\")",
                ],
                b"p".to_vec(),
            ),
            (
                vec![
                    "Publish to GitHub unavailable: not in remote_actions (add \"create\")",
                    "REMOTE",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], b"\x7f/tool\r".to_vec()),
            (vec!["NORMAL · 1 row", "selected: tool"], b"r".to_vec()),
            (
                vec![
                    "Remote · tool",
                    "bitbucket.org",
                    "pair: Visibility no",
                    "pair: GitHub already",
                    "pair: on bitbucket.org",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: REMOTE"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(
        fixture
            .calls()
            .iter()
            .all(|call| call.contains(" repo view ")),
        "{:?}",
        fixture.calls()
    );
}

/// A fixture allowing `create` whose pushes to `git@github.com:` land in bare repositories it
/// holds, with the bare `org/demo` ready. Only pushes are rewritten, so the scan still reads the
/// origin as GitHub.
#[cfg(unix)]
fn publish_fixture() -> (GhFixture, std::path::PathBuf) {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"create\"]\n",
    );
    fs::write(fixture.state.join("missing"), "").unwrap();
    let remotes = fixture.temp.path().join("remotes");
    let remote = remotes.join("org/demo.git");
    fs::create_dir_all(&remote).unwrap();
    run_git(&remote, &["init", "--bare", "-q"]);
    let gitconfig = fixture.temp.path().join("gitconfig");
    fs::write(
        &gitconfig,
        format!(
            "[url \"file://{}/\"]\n    pushInsteadOf = git@github.com:\n",
            remotes.display()
        ),
    )
    .unwrap();
    (fixture, gitconfig)
}

#[cfg(unix)]
#[test]
fn inventory_r_p_publishes_a_local_repository_moves_it_to_its_path_and_registers_it() {
    let (fixture, gitconfig) = publish_fixture();
    let source = fixture.home.join("repos/org/nested/demo");
    init_repo_without_origin(&source);
    let canonical = fs::canonicalize(&source).unwrap();
    let mut command = fixture.command();
    command.env("GIT_CONFIG_GLOBAL", &gitconfig);
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "selected: demo",
                    "~/repos/org/nested/demo",
                ],
                b"r".to_vec(),
            ),
            (vec!["REMOTE", "pair: p Publish"], b"p".to_vec()),
            (
                vec![
                    "Publish to GitHub",
                    "github.com/org/demo",
                    "[x] Private",
                    "[x] Register",
                    "~/repos/org/nested/demo → ~/repos/org/demo",
                    "absent: REMOTE",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "github.com/org/demo: published",
                    "absent: Publish to GitHub",
                    "Publish · org/demo",
                    "3 / 3",
                    "✓ create and push",
                    "✓ move into ~/repos/org/demo",
                    "✓ register",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: nested", "explicit"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        fixture.actions(),
        [
            "github.com auth status --hostname github.com".to_owned(),
            format!(
                "github.com repo create org/demo --private --source {} --remote origin --push",
                canonical.display()
            ),
        ]
    );
    assert!(!source.exists());
    let checkout = fixture.home.join("repos/org/demo");
    assert_eq!(
        fs::read_to_string(checkout.join("README")).unwrap(),
        "local\n"
    );
    let origin = std::process::Command::new("git")
        .current_dir(&checkout)
        .args(["config", "remote.origin.url"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&origin.stdout).trim(),
        "git@github.com:org/demo.git"
    );
    let pushed = std::process::Command::new("git")
        .current_dir(fixture.temp.path().join("remotes/org/demo.git"))
        .arg("for-each-ref")
        .output()
        .unwrap();
    assert!(!pushed.stdout.is_empty());
    assert!(fixture.config_text().contains("github.com/org/demo"));
}

#[cfg(unix)]
#[test]
fn inventory_r_p_publishes_a_repository_at_its_path_in_place_without_registering() {
    let (fixture, gitconfig) = publish_fixture();
    let checkout = fixture.home.join("repos/org/demo");
    init_repo_without_origin(&checkout);
    let original = fixture.config_text();
    let mut command = fixture.command();
    command.env("GIT_CONFIG_GLOBAL", &gitconfig);
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"rp".to_vec(),
            ),
            (
                vec![
                    "Publish to GitHub",
                    "github.com/org/demo",
                    "stays at ~/repos/org/demo",
                    "[x] Register",
                ],
                b"\t\t\t ".to_vec(),
            ),
            (vec!["[ ] Register"], b"\t\r".to_vec()),
            // In place and unregistered, the publish is one step.
            (
                vec![
                    "github.com/org/demo: published",
                    "Publish · org/demo",
                    "1 / 1",
                    "✓ create and push",
                    "absent: move into",
                    "absent: ✓ register",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "unregistered"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(
        fixture
            .actions()
            .iter()
            .any(|call| call.starts_with("github.com repo create org/demo --private --source ")),
        "{:?}",
        fixture.calls()
    );
    assert_eq!(
        fs::read_to_string(checkout.join("README")).unwrap(),
        "local\n"
    );
    let origin = std::process::Command::new("git")
        .current_dir(&checkout)
        .args(["config", "remote.origin.url"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&origin.stdout).trim(),
        "git@github.com:org/demo.git"
    );
    assert_eq!(fixture.config_text(), original);
}

#[cfg(unix)]
#[test]
fn inventory_r_p_whose_push_fails_after_gh_created_shows_the_failed_board_with_its_finish() {
    let (fixture, gitconfig) = publish_fixture();
    fs::write(fixture.state.join("push-fails"), "").unwrap();
    let checkout = fixture.home.join("repos/org/demo");
    init_repo_without_origin(&checkout);
    let original = fixture.config_text();
    let mut command = fixture.command();
    command.env("GIT_CONFIG_GLOBAL", &gitconfig);
    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"rp".to_vec(),
            ),
            (
                vec!["Publish to GitHub", "stays at ~/repos/org/demo"],
                b"\t\t\t ".to_vec(),
            ),
            (vec!["[ ] Register"], b"\t\r".to_vec()),
            // GitHub has the repository, so the form does not come back.
            (
                vec![
                    "org/demo: failed, see Problems",
                    "Publish · org/demo",
                    "failed",
                    "✗ create and push",
                    "created github.com/org/demo; push failed",
                    "Finish with: set origin, push, then `lager register github.com/org/demo`",
                    "Enter close · Esc close",
                    "absent: Rejected:",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Publish ·"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert_eq!(fixture.config_text(), original);
}

#[cfg(unix)]
#[test]
fn inventory_delete_stays_disabled_until_the_typed_name_matches() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/jqk\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("jqk");
    let mut before_final = Vec::new();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: jqk"],
                b"\x10everywhere\r".to_vec(),
            ),
            (
                vec![
                    "Delete · jqk",
                    "[x] Checkout",
                    "[x] Registration · explicit",
                    "[x] GitHub",
                    "LOSSES",
                    "org/jqk on GitHub, permanently",
                    "  - issues, pull requests and releases",
                    "Type org/jqk to confirm",
                    "absent: Accept losing",
                    "Space tick · Enter delete · Esc cancel",
                    "No active operation",
                ],
                b"org/jq".to_vec(),
            ),
            (vec!["Delete · jqk", "org/jq█"], b"\r".to_vec()),
            (
                vec!["! Delete: the typed name does not match yet", "org/jq█"],
                b"k\r".to_vec(),
            ),
            // The outcome stays in the Job popup until Enter.
            (
                vec![
                    "org/jqk: deleted remote, removed, unregistered",
                    "RESULTS ·",
                    "absent: Delete · jqk",
                    "Delete · org/jqk",
                    "3 / 3",
                    "████████████████████████████████████████████████",
                    "✓ delete on GitHub",
                    "deleted permanently",
                    "✓ remove ~/",
                    "removed",
                    "✓ unregister",
                    "unregistered",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                before_final = fixture.calls();
            }
        },
    );
    assert!(before_final.is_empty(), "{before_final:?}");
    assert!(
        fixture
            .calls()
            .contains(&"github.com repo delete org/jqk --yes".to_owned())
    );
    assert!(!checkout.exists());
    assert!(!fixture.config_text().contains("org/jqk"));
}

/// Registered org/jqk with a clean checkout, on a provider allowed to delete it.
#[cfg(unix)]
fn github_delete_fixture() -> (GhFixture, std::path::PathBuf) {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/jqk\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("jqk");
    (fixture, checkout)
}

/// Opens Delete everywhere… on jqk and confirms it with the typed name.
#[cfg(unix)]
fn github_delete_steps() -> Vec<(Vec<&'static str>, Vec<u8>)> {
    vec![
        (
            vec!["NORMAL · 1 row", "absent: Scanning", "selected: jqk"],
            b"\x10everywhere\r".to_vec(),
        ),
        (
            vec!["Delete · jqk", "Type org/jqk to confirm"],
            b"org/jqk\r".to_vec(),
        ),
    ]
}

#[cfg(unix)]
#[test]
fn inventory_a_running_github_delete_shows_its_steps_and_keeps_every_key() {
    let (fixture, checkout) = github_delete_fixture();
    let hold = fixture.state.join("hold");
    fs::write(&hold, "").unwrap();
    let mut steps = github_delete_steps();
    steps.extend([
        (
            vec![
                "JOB · 1 row",
                "Delete · org/jqk",
                "0 / 3",
                // The running third pulses; the two pending thirds stay empty.
                "░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░",
                "▸ delete on GitHub",
                "deleting",
                "· remove ~/repos/org/jqk",
                "· unregister",
                "Deleting org/jqk on github.com…",
                "absent: quitting waits",
                "absent: Esc close",
                "absent: cancel",
            ],
            b"\r/\x1b".to_vec(),
        ),
        // Enter and `/` did nothing, and Esc answers after both were read; the popup stays.
        (
            vec![
                "! Delete finishes once GitHub has deleted",
                "Delete · org/jqk",
                "▸ delete on GitHub",
                "absent: SEARCH",
            ],
            // Typed as GitHub answers: it never closes the outcome unseen.
            b"\r".to_vec(),
        ),
        (
            vec![
                "org/jqk: deleted remote, removed, unregistered",
                "RESULTS",
                "3 / 3",
                "✓ remove ~/repos/org/jqk",
                "Enter close · Esc close",
            ],
            b"\r".to_vec(),
        ),
        (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
    ]);
    run_inventory_pty_actions_with_hook(&mut fixture.command(), &steps, 32, 132, |action| {
        if action == 3 {
            fs::remove_file(&hold).unwrap();
        }
    });
    assert!(!checkout.exists());
    assert!(!fixture.config_text().contains("org/jqk"));
}

#[cfg(unix)]
#[test]
fn inventory_a_github_delete_failing_after_github_names_the_command_that_finishes_it() {
    let (fixture, checkout) = github_delete_fixture();
    fs::write(
        fixture.state.join("dirty-on-delete"),
        checkout.join("late.txt").to_str().unwrap(),
    )
    .unwrap();
    let mut steps = github_delete_steps();
    steps.extend([
        (
            vec![
                "org/jqk: failed, see Problems",
                "Delete · org/jqk",
                "failed",
                "▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░░░░░░░░░░░",
                "✓ delete on GitHub",
                "deleted permanently",
                "✗ remove ~/repos/org/jqk",
                "local removal failed",
                "· unregister",
                "not attempted",
                "Finish with `lager remove github.com/org/jqk --unregister`",
                "Enter close · Esc close",
            ],
            b"\r".to_vec(),
        ),
        (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
    ]);
    run_inventory_pty_with_exit(&mut fixture.command(), &steps, 32, 132, 1, |_| {});
    assert!(checkout.join("late.txt").exists());
    assert!(fixture.config_text().contains("org/jqk"));
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_cloned_row_lists_every_place_and_removes_only_the_ticked_checkout() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let checkout = fixture.checkout("demo");
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "selected: demo",
                    "pair: d delete",
                ],
                b"d".to_vec(),
            ),
            (
                vec![
                    "DELETE · 1 row",
                    "Delete · demo",
                    "cloned, registered",
                    "[x] Checkout",
                    "~/repos/org/demo",
                    "[ ] Registration · explicit",
                    "[ ] GitHub",
                    "absent: Accept losing",
                    "absent: Type org/demo",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                vec![0x10],
            ),
            (vec!["Actions"], b"delete".to_vec()),
            (vec!["Delete …", "pair: … d"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Actions"], b"d".to_vec()),
            (vec!["Delete · demo", "[x] Checkout"], b"\r".to_vec()),
            (
                vec![
                    "Batch / Remove only",
                    "pair: SUCCEEDED demo",
                    "Batch done · 1 succeeded",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!checkout.exists());
    assert!(fixture.config_text().contains("github.com/org/demo"));
    assert!(fixture.actions().is_empty(), "{:?}", fixture.calls());
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_registered_row_without_a_checkout_ticks_and_removes_the_registration() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [inventory.keys.normal]\nremove = [\"X\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/koyo\"\n",
    );
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "missing"],
                b"X".to_vec(),
            ),
            // Remove only has no checkout here; it never turns into an unregister.
            (
                vec![
                    "Remove only unavailable: no checkout at the configured destination",
                    "absent: Delete ·",
                ],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete · koyo",
                    "registered, not cloned",
                    "[x] Registration · explicit",
                    "[ ] GitHub",
                    "org/koyo",
                    "absent: Checkout",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Unregister", "Batch done · 1 succeeded"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!fixture.config_text().contains("org/koyo"));
    assert!(fixture.actions().is_empty(), "{:?}", fixture.calls());
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_remote_candidate_ticks_github_and_deletes_it_after_the_typed_name() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    fs::write(
        fixture.state.join("catalog"),
        r#"[{"data":{"viewer":{"repositories":{"nodes":[{"name":"lab","isArchived":false,"isPrivate":false,"sshUrl":"git@github.com:org/lab.git","owner":{"login":"org"}}],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}}]"#,
    )
    .unwrap();
    let mut command = fixture.command();
    command.arg("--remote");
    let mut before_final = Vec::new();
    run_inventory_pty_actions_with_hook(
        &mut command,
        &[
            (
                vec!["github.com: ready, 1 candidate", "remote only"],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete · lab",
                    "remote candidate",
                    "[x] GitHub",
                    "org/lab · public",
                    "absent: Checkout",
                    "absent: Registration",
                    "LOSSES",
                    "org/lab on GitHub, permanently",
                    "  - issues, pull requests and releases",
                    "Type org/lab to confirm",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"org/la\r".to_vec(),
            ),
            (
                vec!["! Delete: the typed name does not match yet", "org/la█"],
                b"b\r".to_vec(),
            ),
            // Without a checkout the delete has two steps.
            (
                vec![
                    "org/lab: deleted remote",
                    "absent: Delete · lab",
                    "Delete · org/lab",
                    "2 / 2",
                    "✓ delete on GitHub",
                    "✓ unregister",
                    "absent: remove ~",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                before_final = fixture.actions();
            }
        },
    );
    assert!(
        !before_final.iter().any(|call| call.contains("repo delete")),
        "{before_final:?}"
    );
    assert!(
        fixture
            .calls()
            .contains(&"github.com repo delete org/lab --yes".to_owned())
    );
}

#[cfg(unix)]
#[test]
fn inventory_d_ticking_github_ticks_registration_and_asks_while_the_checkout_would_lose_work() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("demo");
    fs::write(checkout.join("notes"), "untracked\n").unwrap();
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (
                vec![
                    "[x] Checkout",
                    "[ ] Registration · explicit",
                    "[ ] GitHub",
                    "LOSSES",
                    "untracked files",
                    "absent: org/demo on GitHub",
                ],
                b"jj ".to_vec(),
            ),
            (
                vec![
                    "[x] Checkout",
                    "[x] Registration · explicit",
                    "[x] GitHub",
                    "Type org/demo to confirm",
                    "LOSSES",
                    "org/demo on GitHub, permanently",
                    "  - issues, pull requests and releases",
                    "  - untracked files",
                    "absent: Accept losing",
                ],
                b"\x1b[A ".to_vec(),
            ),
            (
                vec![
                    "! Delete: deleting on GitHub removes the checkout and the registration too",
                    "[x] Registration · explicit",
                ],
                b"org/demo\r".to_vec(),
            ),
            // The question lists GitHub first, then the checkout, and Esc goes back with the
            // ticks and the typed name.
            (
                vec![
                    "loses local work",
                    "org/demo on GitHub, permanently",
                    "  - untracked files",
                    "pair: y Delete",
                    "j/k select · Enter choose · Esc back",
                    "absent: Type org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "[x] GitHub",
                    "Type org/demo to confirm",
                    "org/demo█",
                    "absent: loses local work",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(checkout.join("notes").exists());
    assert!(fixture.config_text().contains("github.com/org/demo"));
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo delete")),
        "{:?}",
        fixture.calls()
    );
}

#[cfg(unix)]
#[test]
fn inventory_d_github_with_local_losses_asks_and_deletes_the_listed_losses_on_y() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("demo");
    fs::write(checkout.join("notes"), "untracked\n").unwrap();
    let mut before_answer = Vec::new();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (
                vec!["[ ] GitHub", "LOSSES", "untracked files"],
                b"jj ".to_vec(),
            ),
            (
                vec![
                    "[x] GitHub",
                    "Type org/demo to confirm",
                    "absent: Accept losing",
                ],
                b"org/demo\r\r".to_vec(),
            ),
            // The second Enter was typed before the question was drawn and answers nothing.
            (
                vec![
                    "loses local work",
                    "org/demo on GitHub, permanently",
                    "  - untracked files",
                    "pair: y Delete",
                ],
                b"y".to_vec(),
            ),
            (
                vec![
                    "org/demo: deleted remote, removed, unregistered",
                    "RESULTS ·",
                    "✓ delete on GitHub",
                    "✓ remove ~/",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                before_answer = fixture.actions();
            }
        },
    );
    assert!(
        !before_answer
            .iter()
            .any(|call| call.contains("repo delete")),
        "{before_answer:?}"
    );
    assert!(
        fixture
            .calls()
            .contains(&"github.com repo delete org/demo --yes".to_owned())
    );
    assert!(!checkout.exists());
    assert!(!fixture.config_text().contains("org/demo"));
}

/// The GitHub delete accepts the losses the question listed and nothing else: work that
/// appears while the question is open stops it before GitHub is touched.
#[cfg(unix)]
#[test]
fn inventory_d_github_refuses_a_loss_that_appears_while_the_question_is_open() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("demo");
    fs::write(checkout.join("notes"), "untracked\n").unwrap();
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (vec!["[ ] GitHub", "LOSSES"], b"jj ".to_vec()),
            (
                vec!["[x] GitHub", "Type org/demo to confirm"],
                b"org/demo\r".to_vec(),
            ),
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            (
                vec![
                    "local state changed; GitHub was not touched",
                    "absent: ✓ delete on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| {
            if action == 3 {
                fs::write(checkout.join("README"), "modified late\n").unwrap();
            }
        },
    );
    assert!(checkout.join("notes").exists());
    assert!(fixture.config_text().contains("github.com/org/demo"));
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo delete")),
        "{:?}",
        fixture.calls()
    );
}

/// Ticking Registration freezes the removal again, so the question lists the work that arrived
/// since the popup opened.
#[cfg(unix)]
#[test]
fn inventory_d_registration_tick_lists_work_that_arrived_and_the_question_asks_about_it() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/draft\"\n",
    )
    .unwrap();
    let draft = root.join("org/draft");
    tracked_repo(&draft, "git@github.com:org/draft.git");
    fs::write(draft.join("README"), "modified\n").unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · draft",
                    "[x] Checkout",
                    "[ ] Registration · explicit",
                    "unstaged changes",
                    "absent: untracked files",
                ],
                b"j ".to_vec(),
            ),
            (
                vec![
                    "[x] Registration · explicit",
                    "unstaged changes",
                    "untracked files",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "  - unstaged changes",
                    "  - untracked files",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Registration · explicit", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        32,
        132,
        |index| {
            // Work arrives in the checkout before Registration is ticked.
            if index == 1 {
                fs::write(draft.join("notes"), "late\n").unwrap();
            }
        },
    );
    assert_eq!(fs::read_to_string(draft.join("notes")).unwrap(), "late\n");
    assert_eq!(
        fs::read_to_string(draft.join("README")).unwrap(),
        "modified\n"
    );
}

#[cfg(unix)]
#[test]
fn inventory_d_registration_alone_unregisters_and_keeps_the_checkout() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let checkout = fixture.checkout("demo");
    let tree = checkout_tree(&checkout);
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (vec!["[x] Checkout", "[ ] Registration"], b"j k ".to_vec()),
            (
                vec!["[ ] Checkout", "[x] Registration · explicit", "[ ] GitHub"],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Unregister", "Batch done · 1 succeeded"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(checkout_tree(&checkout), tree);
    assert!(!fixture.config_text().contains("org/demo"));
    assert!(fixture.actions().is_empty(), "{:?}", fixture.calls());
}

/// A checkout found away from its configured destination: the GitHub delete would act on the
/// destination, so its line is disabled and no preset ticks it.
#[cfg(unix)]
#[test]
fn inventory_d_disables_github_for_a_checkout_away_from_its_destination() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [inventory.keys.normal]\ndelete_remote = [\"X\"]\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let away = fixture.home.join("repos/archive/demo");
    init_repo(&away, "git@github.com:org/demo.git", true);
    run_git(&away, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run_git(&away, &["branch", "--set-upstream-to=origin/main"]);
    let tree = checkout_tree(&away);
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete · demo",
                    "[x] Checkout",
                    "~/repos/archive/demo",
                    "[ ] GitHub",
                    "checkout is not at its configured destination",
                ],
                b"j ".to_vec(),
            ),
            (
                vec![
                    "! GitHub unavailable: checkout is not at its configured destination",
                    "[ ] GitHub",
                    "absent: Type org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"X".to_vec()),
            // The GitHub preset falls back to the row's own first tick and says why.
            (
                vec![
                    "Delete · demo",
                    "[x] Checkout",
                    "[ ] GitHub",
                    "! GitHub unavailable: checkout is not at its configured destination",
                    "absent: Type org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["Delete cancelled · nothing changed"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(checkout_tree(&away), tree);
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo delete")),
        "{:?}",
        fixture.calls()
    );
}

#[cfg(unix)]
#[test]
fn inventory_bound_archive_key_archives_the_current_row() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"archive\"]\n\n\
         [inventory.keys.normal]\narchive = [\"A\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"A".to_vec()),
            (
                vec!["org/demo: archived", "Enter close · Esc close"],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Archive ·"], b"r".to_vec()),
            (vec!["REMOTE", "pair: a Unarchive"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: REMOTE"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(
        fixture.actions(),
        [
            "github.com auth status --hostname github.com",
            "github.com repo archive org/demo --yes",
        ]
    );
    let calls = fixture.calls();
    let archive = calls.iter().position(|call| call.contains("repo archive"));
    assert!(
        calls[..archive.unwrap()]
            .iter()
            .any(|call| call.contains("repo view org/demo")),
        "{calls:?}"
    );
    assert_eq!(
        fs::read_to_string(fixture.state.join("archived")).unwrap(),
        "true"
    );
}

#[cfg(unix)]
#[test]
fn inventory_github_failure_names_the_fix_in_session_problems_and_exits_one() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"archive\"]\n\n\
         [inventory.keys.normal]\narchive = [\"A\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("logged-out"), "").unwrap();
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"A".to_vec()),
            (
                vec![
                    "org/demo: failed, see Problems",
                    "1 problem",
                    "Archive · org/demo",
                    "✗ archive on GitHub",
                    "Enter close · Esc close",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Archive ·"], b"p".to_vec()),
            (
                vec!["Problems / 1", "gh auth login --hostname github.com"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Problems /"], b"q".to_vec()),
        ],
        24,
        80,
        1,
        |_| {},
    );
    assert_eq!(
        fixture.actions(),
        ["github.com auth status --hostname github.com"]
    );
}

#[cfg(unix)]
#[test]
fn inventory_keys_never_reach_the_table_while_a_github_action_runs() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"archive\"]\n\n\
         [inventory.keys.normal]\narchive = [\"A\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let hold = fixture.state.join("hold");
    fs::write(&hold, "").unwrap();
    let before = fixture.config_text();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"A".to_vec()),
            (
                vec![
                    "JOB · 1 row",
                    "Archive · org/demo",
                    "0 / 1",
                    "▸ archive on GitHub",
                    "archiving",
                    "Archiving org/demo on github.com…",
                    "absent: quitting waits",
                ],
                b"Rq\x1b".to_vec(),
            ),
            // Esc answers after R and q were read: R toggled no registration and q quit nothing.
            (
                vec![
                    "! Archive finishes once GitHub has archived",
                    "JOB · 1 row",
                    "Archive · org/demo",
                    "absent: Batch /",
                    "absent: A GitHub action is running",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "org/demo: archived",
                    "RESULTS · 1 row",
                    "1 / 1",
                    "✓ archive on GitHub",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Archive ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 2 {
                fs::remove_file(&hold).unwrap();
            }
        },
    );
    assert_eq!(fixture.config_text(), before);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_github_action_exits_130_once_it_finishes() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"archive\"]\n\n\
         [inventory.keys.normal]\narchive = [\"A\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let hold = fixture.state.join("hold");
    fs::write(&hold, "").unwrap();
    let transcript = run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"A".to_vec()),
            (
                vec!["JOB · 1 row", "Archiving org/demo on github.com…"],
                b"\x03".to_vec(),
            ),
            // The screen is gone at once; the held action keeps the exit waiting until the
            // test releases it.
            (
                vec!["printed: lager: waiting for the archive of org/demo to finish…"],
                Vec::new(),
            ),
        ],
        32,
        132,
        130,
        |action| {
            if action == 2 {
                fs::remove_file(&hold).unwrap();
            }
        },
    );
    assert!(
        transcript.contains("lager: github.com/org/demo: archived · completed changes remain"),
        "{transcript}"
    );
    assert_eq!(
        fs::read_to_string(fixture.state.join("archived")).unwrap(),
        "true"
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_github_action_its_checks_refuse_names_no_completed_changes() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"rename\"]\n\n\
         [inventory.keys.normal]\nrename = [\"N\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let hold = fixture.state.join("hold-view");
    let transcript = run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"N".to_vec()),
            (vec!["Rename on github.com", "demo█"], b"-cli\r".to_vec()),
            (
                vec!["JOB", "Rename · org/demo", "▸ rename on GitHub"],
                b"\x03".to_vec(),
            ),
            // The held lookup keeps the exit waiting until the test releases it.
            (
                vec!["printed: lager: waiting for the rename of org/demo to finish…"],
                Vec::new(),
            ),
        ],
        32,
        132,
        130,
        |action| match action {
            1 => fs::write(&hold, "").unwrap(),
            3 => fs::remove_file(&hold).unwrap(),
            _ => {}
        },
    );
    assert!(
        transcript.contains(
            "lager: github.com/org/demo: github.com/org/demo-cli already exists on github.com"
        ),
        "{transcript}"
    );
    assert!(
        !transcript.contains("completed changes remain"),
        "{transcript}"
    );
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo rename"))
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_github_delete_github_refuses_names_no_completed_changes() {
    let (fixture, checkout) = github_delete_fixture();
    let hold = fixture.state.join("hold");
    fs::write(&hold, "").unwrap();
    fs::write(fixture.state.join("fail-delete"), "").unwrap();
    let mut steps = github_delete_steps();
    steps.extend([
        (
            vec!["JOB · 1 row", "Delete · org/jqk", "▸ delete on GitHub"],
            b"\x03".to_vec(),
        ),
        // The held delete keeps the exit waiting until the test releases it.
        (
            vec!["printed: lager: waiting for the delete of org/jqk to finish…"],
            Vec::new(),
        ),
    ]);
    let transcript =
        run_inventory_pty_with_exit(&mut fixture.command(), &steps, 32, 132, 130, |action| {
            if action == 3 {
                fs::remove_file(&hold).unwrap();
            }
        });
    assert!(
        transcript.contains("lager: github.com/org/jqk: "),
        "{transcript}"
    );
    assert!(
        transcript.contains("Must have admin rights to Repository."),
        "{transcript}"
    );
    assert!(
        !transcript.contains("completed changes remain"),
        "{transcript}"
    );
    assert!(checkout.exists());
    assert!(fixture.config_text().contains("org/jqk"));
}

#[cfg(unix)]
#[test]
fn inventory_a_rename_github_refuses_reopens_its_form_with_the_reason() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"rename\"]\n\n\
         [inventory.keys.normal]\nrename = [\"N\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("free"), "org/demo-cli").unwrap();
    fs::write(fixture.state.join("fail-rename"), "").unwrap();
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"N".to_vec()),
            (vec!["Rename on github.com", "demo█"], b"-cli\r".to_vec()),
            (
                vec![
                    "Rename on github.com",
                    "demo-cli█",
                    "Rejected: ",
                    "Must have admin rights",
                    "org/demo: failed, the form shows why",
                    "absent: Rename · org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Rename on"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert!(
        fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo rename"))
    );
    assert!(!fixture.state.join("renamed").exists());
    assert!(fixture.config_text().contains("org/demo\""));
}

#[cfg(unix)]
#[test]
fn inventory_make_private_asks_first_with_its_consequences() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"visibility\"]\n\n\
         [inventory.keys.normal]\nvisibility = [\"V\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("visibility"), "PUBLIC").unwrap();
    // With remote off, a row with a checkout takes no lookup, so its visibility stays unknown.
    fixture.checkout("demo");
    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"V".to_vec()),
            (
                vec!["Remote · demo", "Make public…", "Make private…"],
                b"j\r".to_vec(),
            ),
            (
                vec![
                    "Make private / org/demo",
                    "its stars and watchers",
                    "Cancel",
                    "absent: default",
                    "j/k focus · Enter choose · Esc cancel",
                    "No active operation",
                ],
                b"j".to_vec(),
            ),
            (vec!["Make private / org/demo"], b"\r".to_vec()),
            (
                vec![
                    "org/demo: made private",
                    "Make private · org/demo",
                    "✓ make private on GitHub",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Make private ·"], b"r".to_vec()),
            (vec!["REMOTE", "pair: Visibility private"], b"\x1b".to_vec()),
            (vec!["NORMAL", "absent: REMOTE"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(
        fs::read_to_string(fixture.state.join("visibility")).unwrap(),
        "PRIVATE"
    );
}

#[cfg(unix)]
#[test]
fn inventory_a_refused_rename_reopens_its_form_with_the_reason() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"rename\"]\n\n\
         [inventory.keys.normal]\nrename = [\"N\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let hold = fixture.state.join("hold-view");
    run_inventory_pty_with_exit(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"N".to_vec()),
            (vec!["Rename on github.com", "demo█"], b"-cli\r".to_vec()),
            // Enter typed during the checks is read by the Job popup.
            (
                vec!["JOB", "Rename · org/demo", "▸ rename on GitHub"],
                b"\r".to_vec(),
            ),
            // Typed as GitHub answers: it never resubmits the reopened form.
            (vec!["Rename · org/demo"], b"\r".to_vec()),
            (
                vec![
                    "Rename on github.com",
                    "demo-cli█",
                    "Rejected: github.com/org/demo-cli already exists on github.com",
                    "org/demo: failed, the form shows why",
                    "INPUT",
                    "absent: Rename · org/demo",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Rename on"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |action| match action {
            1 => fs::write(&hold, "").unwrap(),
            3 => fs::remove_file(&hold).unwrap(),
            _ => {}
        },
    );
    assert!(
        !fixture
            .calls()
            .iter()
            .any(|call| call.contains("repo rename"))
    );
    // One submission looked the new name up once.
    assert_eq!(
        fixture
            .calls()
            .iter()
            .filter(|call| call.contains("repo view org/demo-cli"))
            .count(),
        1,
        "{:?}",
        fixture.calls()
    );
}

#[cfg(unix)]
#[test]
fn inventory_rename_form_holds_one_hint_row_over_an_empty_hint_bar_and_refuses_a_bad_name() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"rename\"]\n\n\
         [inventory.keys.normal]\nrename = [\"N\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    let mut refused = String::new();
    run_inventory_pty_with_exit_observing(
        &mut fixture.command(),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"N".to_vec()),
            (
                vec![
                    "Rename on github.com",
                    "demo█",
                    "pair: GitHub org/demo",
                    "Enter choose · Esc back",
                    "No active operation",
                    "absent: same owner",
                    "absent: redirects",
                    "absent: Cancel",
                ],
                b"/x\r".to_vec(),
            ),
            (
                vec![
                    "Rejected: use letters, digits, -, _ and . without a leading -",
                    "Enter choose · Esc back",
                    "absent: q quit",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL", "Rename cancelled · nothing changed"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        0,
        |action, _, frame| {
            if action == 2 {
                refused = frame.to_owned();
            }
        },
    );
    let screen = screen_text(&refused, 24, 80);
    let lines = screen.split('\n').collect::<Vec<_>>();
    assert!(
        lines.iter().any(|line| line
            .split('│')
            .nth(1)
            .is_some_and(|body| body.trim() == "Enter choose · Esc back")),
        "{screen}"
    );
    assert_eq!(lines[23], "", "{screen}");
    assert!(
        styled_screen(&refused, 24, 80)[23]
            .iter()
            .all(|(_, reversed)| *reversed),
        "the empty hint bar stays a bar:\n{screen}"
    );
    assert!(fixture.calls().iter().all(|call| !call.contains("rename")));
}

/// A `lazygit` that logs its working directory, modifies a file of the checkout and fails.
#[cfg(unix)]
fn lazygit_stub(tools: &std::path::Path, log: &std::path::Path) {
    desktop_stubs(
        tools,
        &["lazygit"],
        &format!(
            "pwd -P >> {}\nprintf 'changed\\n' > README\nexit 3",
            shell_word(log)
        ),
    );
}

#[cfg(unix)]
#[test]
fn inventory_g_runs_lazygit_in_the_checkout_and_probes_the_row_again() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let tools = temp.path().join("tools");
    let log = temp.path().join("lazygit.log");
    lazygit_stub(&tools, &log);

    let transcript = run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "selected: core",
                    "clean",
                ],
                b"?".to_vec(),
            ),
            (
                vec!["Keyboard / effective bindings", "pair: g lazygit"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Keyboard /"], b"g".to_vec()),
            (
                vec![
                    "NORMAL · 1 row",
                    "selected: core",
                    "1 modified",
                    "absent: clean",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        format!("{}\n", fs::canonicalize(&core).unwrap().display())
    );
    assert_eq!(
        fs::read_to_string(core.join("README")).unwrap(),
        "changed\n"
    );
    // The terminal left the alternate screen for lazygit and came back to it.
    assert!(
        transcript.matches("\x1b[?1049l").count() >= 2,
        "{transcript:?}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_g_on_a_worktree_row_runs_lazygit_there_and_refreshes_that_row() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let cold = core.parent().unwrap().join("core.worktrees/cold");
    let tools = temp.path().join("tools");
    let log = temp.path().join("lazygit.log");
    lazygit_stub(&tools, &log);

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: core"],
                b"twq".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Toggle display"],
                b"jg".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row · 2 worktrees",
                    "absent: (copy)",
                    "pair: fixcold 1",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        format!("{}\n", fs::canonicalize(&cold).unwrap().display())
    );
}

/// A `git` that waits for `release` before any call that names a linked worktree.
#[cfg(unix)]
fn held_worktree_git(tools: &std::path::Path, release: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    let git = tools.join("git");
    fs::write(
        &git,
        format!(
            "#!/bin/sh\ncase \"$*\" in *core.worktrees*) while [ ! -e {} ]; do /bin/sleep 0.05; done ;; esac\nexec {} \"$@\"\n",
            shell_word(release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&git).unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_hiding_worktree_rows_moves_the_cursor_to_their_repository() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    for name in ["x1", "x2", "x3"] {
        tracked_repo(
            &core.parent().unwrap().join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 4 rows", "absent: Scanning", "selected: core"],
                b"twq".to_vec(),
            ),
            // The cursor goes to `└ hot`, the third row, then the rows are hidden again.
            (
                vec!["NORMAL · 4 rows · 2 worktrees", "└ hot"],
                b"jjtwq".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 4 rows",
                    "absent: Toggle display",
                    "absent: └ hot",
                    "selected: core",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_a_filter_kept_only_by_a_worktree_starts_the_cursor_on_that_worktree() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), "");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"twq".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Toggle display"],
                b"\x04".to_vec(),
            ),
            // Only `hot` is dirty: clean core stays above it, and the cursor starts on `hot`,
            // so `w` opens the popup of core on `hot`.
            (
                vec![
                    "NORMAL · 1 of 1 rows · 1 worktree",
                    "filter: dirty",
                    "└ hot",
                    "absent: ├ cold",
                ],
                b"w".to_vec(),
            ),
            (vec!["Worktrees / core", "[Worktrees]"], b"d".to_vec()),
            (vec!["Delete · hot", "[x] Worktree"], b"\x1b".to_vec()),
            (
                vec!["Delete cancelled · nothing changed", "Worktrees / core"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 of 1 rows", "absent: Worktrees /"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_d_shows_worktree_rows_and_hides_only_those_it_switched_on() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), "");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "absent: └ hot"],
                b"\x04".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 of 1 rows · 1 worktree",
                    "filter: dirty",
                    "└ hot",
                    "absent: ├ cold",
                ],
                b"\x04".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: filter:",
                    "absent: └ hot",
                    "selected: core",
                ],
                b"twq".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Toggle display"],
                b"\x04".to_vec(),
            ),
            (
                vec!["NORMAL · 1 of 1 rows · 1 worktree", "filter: dirty"],
                b"\x04".to_vec(),
            ),
            // Switched on by hand, the rows outlast the filter.
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: filter:"],
                b"\x04".to_vec(),
            ),
            // Hidden by hand, they stay hidden under the filter.
            (
                vec!["NORMAL · 1 of 1 rows · 1 worktree", "filter: dirty"],
                b"twq".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 0 of 1 rows",
                    "filter: dirty",
                    "absent: Toggle display",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

/// The popup offers `dirty` only once the worktree rows are there, above the cursor.
#[cfg(unix)]
#[test]
fn inventory_filter_popup_keeps_its_cursor_when_a_tick_shows_worktree_rows() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), SESSION_SECTION);
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    run_inventory_pty_with_exit(
        &mut command,
        &[(
            vec!["NORMAL · 1 row", "absent: Scanning", "selected: core"],
            b"\r".to_vec(),
        )],
        32,
        132,
        0,
        |_| {},
    );

    let (mut command, _) = session_tui(temp.path(), &home, &config);
    run_inventory_pty_actions(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● core"],
                b"f".to_vec(),
            ),
            (
                vec!["pair: clean 1", "pair: open 1", "absent: dirty"],
                b"jjj ".to_vec(),
            ),
            (
                vec![
                    "filter: session open",
                    "pair: dirty 1",
                    "pair: none 2",
                    "> [x] open",
                ],
                b" ".to_vec(),
            ),
            (
                vec!["absent: filter:", "absent: dirty", "> [ ] open"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: └ hot"], b"q".to_vec()),
        ],
        32,
        132,
    );
}

/// A `git` whose `status` fails in a linked worktree.
#[cfg(unix)]
fn failing_worktree_status_git(tools: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    let git = tools.join("git");
    fs::write(
        &git,
        format!(
            "#!/bin/sh\ncase \"$*\" in *core.worktrees*status*) echo 'injected' >&2; exit 1 ;; esac\nexec {} \"$@\"\n",
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&git).unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_a_failed_worktree_observation_is_a_problem_only_while_the_rows_are_shown() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), "");
    let tools = temp.path().join("tools");
    failing_worktree_status_git(&tools);

    // Hidden: discovery has run, yet nothing is a problem and the exit status stays 0.
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[(
            vec!["NORMAL · 1 row", "absent: Scanning", "absent: problem"],
            b"q".to_vec(),
        )],
        32,
        132,
        0,
        |_| {},
    );

    // Shown: each failed worktree observation is a problem behind exit 1.
    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"twq".to_vec()),
            (
                vec![
                    "NORMAL · 1 row · 2 worktrees · 2 problems",
                    "├ cold",
                    "absent: Toggle display",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_worktree_rows_asked_for_before_discovery_say_loading_then_appear() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), "");
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    held_worktree_git(&tools, &release);

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            // The repository rows are complete while discovery waits on Git.
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "selected: core",
                    "clean",
                ],
                b"twq".to_vec(),
            ),
            (
                vec![
                    "Worktrees loading…",
                    "absent: ├ cold",
                    "absent: Toggle display",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "NORMAL · 1 row · 2 worktrees",
                    "Worktrees shown",
                    "├ cold",
                    "└ hot",
                ],
                b"twq".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Toggle display", "absent: ├ cold"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                fs::write(&release, "").unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn inventory_g_on_a_row_without_a_checkout_names_the_reason_and_spawns_nothing() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::create_dir_all(home.join("repos")).unwrap();
    fs::write(
        &config,
        "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    let tools = temp.path().join("tools");
    let log = temp.path().join("lazygit.log");
    lazygit_stub(&tools, &log);

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: alpha"],
                b"g".to_vec(),
            ),
            (
                vec!["Open lazygit unavailable: no checkout at the destination"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        !log.exists(),
        "lazygit was started for a row without a checkout"
    );
}

#[cfg(unix)]
#[test]
fn inventory_g_without_lazygit_on_the_path_says_so_and_keeps_running() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), "");

    run_inventory_pty_with_exit(
        support::lager(&home, &config).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: core"],
                b"g".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "lazygit not found on PATH"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_g_searches_once_the_configuration_empties_lazygit() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        "\n[inventory.keys.normal]\nsearch = [\"g\"]\nlazygit = []\n",
    );
    let tools = temp.path().join("tools");
    let log = temp.path().join("lazygit.log");
    lazygit_stub(&tools, &log);

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: core"],
                b"g".to_vec(),
            ),
            (vec!["SEARCH ·"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        !log.exists(),
        "lazygit took a key the configuration gave to search"
    );
}

#[cfg(unix)]
#[test]
fn inventory_lazygit_follows_a_rebound_key() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        "\n[inventory.keys.normal]\nlazygit = [\"L\"]\n",
    );
    let tools = temp.path().join("tools");
    let log = temp.path().join("lazygit.log");
    lazygit_stub(&tools, &log);

    run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: core"],
                b"g".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "selected: core", "absent: 1 modified"],
                b"L".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "1 modified"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), 1);
}

#[cfg(unix)]
const SESSION_SECTION: &str = "\n[session]\nhost = \"rex\"\n\n[session.layouts.default.tabs.Shells]\nroot = { pane = \"Shell I\" }\n";

/// `core` with the linked worktrees `cold` on branch `fixcold` and `hot` on `hot`, which holds
/// one untracked file; returns home, config, core.
#[cfg(unix)]
fn nested_fixture(
    temp: &std::path::Path,
    settings: &str,
) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let (home, config, core) = worktree_fixture(temp, settings);
    linked_worktree(&core, "cold", &["-b", "fixcold"]);
    let hot = linked_worktree(&core, "hot", &["-b", "hot"]);
    fs::write(hot.join("notes"), "untracked\n").unwrap();
    (home, config, core)
}

#[cfg(unix)]
#[test]
fn inventory_nests_linked_worktrees_below_their_repository_and_refuses_repository_keys() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), "");

    let transcript = run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            // Hidden by default.
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: 2 worktrees",
                    "absent: Scanning",
                    "selected: core",
                    "absent: ├ cold",
                ],
                b"twq".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row · 2 worktrees",
                    "absent: Toggle display",
                    "├ cold",
                    "└ hot",
                    "~/repos/org/core.worktrees/cold",
                    "fixcold",
                    "1 modified",
                ],
                b"jw".to_vec(),
            ),
            // `w` opens the popup of the repository above.
            (vec!["Worktrees / core", "[Worktrees]"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Worktrees /"],
                b" ".to_vec(),
            ),
            (
                vec!["Mark unavailable: a worktree row cannot be marked"],
                b"d".to_vec(),
            ),
            // `d` offers the worktree itself, never the repository's checkout.
            (
                vec![
                    "Delete · cold",
                    "worktree of core",
                    "[x] Worktree",
                    "absent: Checkout",
                    "absent: Registration",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec![
                    "Delete cancelled · nothing changed",
                    "absent: ignored repositories",
                ],
                b"i".to_vec(),
            ),
            (
                vec![
                    "pair: Worktree cold",
                    "pair: Repository github.com/org/core",
                    "pair: Branch fixcold",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["absent: Primary path"], b"/fixcold\r".to_vec()),
            // Only the worktree matches: its repository stays above it, and the cursor goes to
            // the worktree, so `w` opens on it.
            (
                vec![
                    "NORMAL · 1 row · 1 worktree",
                    "/ fixcold",
                    "└ cold",
                    "absent: core.worktrees/hot",
                ],
                b"wd".to_vec(),
            ),
            (vec!["Delete · cold", "worktree of core"], b"\x1b".to_vec()),
            (
                vec!["Delete cancelled · nothing changed", "Worktrees / core"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    // The repository row keeps its owner; a worktree row leaves its mark gutter and owner empty.
    let screen = screen_text(&transcript, 32, 132);
    let line = |name: &str| {
        screen
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("no {name} row:\n{screen}"))
            .to_owned()
    };
    let (repository, worktree) = (line("   core "), line("└ cold"));
    assert!(repository.contains(" org "), "{repository}");
    assert!(
        worktree.starts_with("   ") && !worktree.contains(" org "),
        "{worktree}"
    );
    let column = |line: &str, text: &str| line[..line.find(text).unwrap()].chars().count();
    assert_eq!(
        column(&repository, "core") + 2,
        column(&worktree, "cold"),
        "the worktree name sits after the tree glyph:\n{repository}\n{worktree}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_w_and_b_on_a_worktree_row_open_the_popup_of_its_repository() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    let tools = temp.path().join("tools");
    let copied = temp.path().join("copied");
    desktop_stubs(
        &tools,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(&copied)),
    );
    fs::write(&copied, "").unwrap();

    let mut values = Vec::new();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "├ cold", "└ hot"],
                b"jw".to_vec(),
            ),
            // `w` opens on the worktree of the row, so `y` yanks its path.
            (
                vec![
                    "Worktrees / core",
                    "[Worktrees]",
                    "3 worktrees",
                    "primary · clean",
                    "absent: Worktrees unavailable",
                ],
                b"y".to_vec(),
            ),
            // `w` on the Worktrees tab says where it works.
            (vec!["Copied path of cold"], b"w".to_vec()),
            (
                vec![
                    "Worktree from branch unavailable: pick a branch on Local or Remote",
                    "[Worktrees]",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Worktrees /"],
                b"b".to_vec(),
            ),
            // `b` opens the same repository on Local.
            (
                vec![
                    "Branches / core",
                    "[Local]",
                    "3 local branches",
                    "fixcold",
                    "core.worktrees/cold",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                values.push(fs::read(&copied).unwrap());
            }
        },
    );
    assert_eq!(
        values,
        [
            fs::canonicalize(core.parent().unwrap().join("core.worktrees/cold"))
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        ]
    );
}

#[cfg(unix)]
#[test]
fn inventory_b_opens_the_worktree_popup_on_local() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "topic"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (
                vec![
                    "BRANCHES · 1 row",
                    "Branches / core",
                    "absent: Worktrees /",
                    "[Local]",
                    " Worktrees ",
                    " Remote ",
                    "[ ] tabs",
                    "2 local branches",
                    "topic",
                    LOCAL_FOOTER,
                ],
                b"[".to_vec(),
            ),
            (
                vec![
                    "WORKTREES · 1 row",
                    "Worktrees / core",
                    "absent: Branches /",
                    "[Worktrees]",
                    "1 worktree",
                    "primary · clean",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
}

#[cfg(unix)]
const LOCAL_FOOTER: &str =
    "│  Space check out · c create · d delete · w worktree · y yank · / filter · Ctrl+r fetch  ";
#[cfg(unix)]
const REMOTE_FOOTER: &str =
    "│  Space check out · w worktree · d delete · y yank · / filter · Ctrl+r fetch  ";

/// `worktree_fixture` with the bare `upstream.git` as the remote `upstream`, holding `main` and
/// `feat/remote`, both fetched. Every push goes there; the fixture's origin is never reached.
#[cfg(unix)]
fn upstream_fixture(
    temp: &std::path::Path,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let (home, config, core) = worktree_fixture(temp, "");
    let bare = temp.join("upstream.git");
    run_git(temp, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    run_git(
        &core,
        &["remote", "add", "upstream", bare.to_str().unwrap()],
    );
    run_git(
        &core,
        &["push", "-q", "upstream", "main", "main:feat/remote"],
    );
    run_git(&core, &["fetch", "-q", "upstream"]);
    (home, config, core, bare)
}

/// Adds a commit titled `subject` on `branch` without checking it out.
#[cfg(unix)]
fn commit_on_branch(core: &std::path::Path, branch: &str, subject: &str) {
    let parent = git_stdout(core, &["rev-parse", branch]);
    let commit = git_stdout(
        core,
        &["commit-tree", "HEAD^{tree}", "-p", &parent, "-m", subject],
    );
    run_git(
        core,
        &["update-ref", &format!("refs/heads/{branch}"), &commit],
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_space_checks_out_a_local_branch_and_tracks_a_remote_one() {
    let temp = temp_dir();
    let (home, config, core, _) = upstream_fixture(temp.path());
    run_git(&core, &["branch", "topic"]);
    // Ignored files are no changes: they never block a checkout.
    fs::write(core.join(".git/info/exclude"), "target/\n").unwrap();
    fs::create_dir_all(core.join("target")).unwrap();
    fs::write(core.join("target/build"), "ignored\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "topic", LOCAL_FOOTER], b"/main\r ".to_vec()),
            (
                vec![
                    "! Check out: main is already checked out in core",
                    "[Local]",
                ],
                b"/\x1b".to_vec(),
            ),
            (vec!["absent: / main", "[Local]"], b"/topic\r ".to_vec()),
            (
                vec!["Checked out topic in core", "[Local]"],
                b"/\x1b".to_vec(),
            ),
            (vec!["absent: / topic", "[Local]"], b"]/feat\r ".to_vec()),
            (
                vec![
                    "Checked out feat/remote in core, tracking upstream/feat/remote",
                    "[Remote]",
                    REMOTE_FOOTER,
                    "feat/remote · same commit · primary",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        git_stdout(&core, &["rev-parse", "--abbrev-ref", "HEAD", "@{u}"]),
        "feat/remote\nupstream/feat/remote"
    );
    assert_eq!(
        git_stdout(&core, &["rev-parse", "--abbrev-ref", "@{-1}"]),
        "topic"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_space_refuses_a_dirty_checkout_and_a_branch_of_another_worktree() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    linked_worktree(&core, "draft", &["-b", "draft"]);
    fs::write(core.join("README"), "modified\n").unwrap();
    let readme = core.join("README");

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "draft"], b"/draft\r ".to_vec()),
            (
                vec!["! Check out: core has 1 modified file · commit or stash first"],
                b" ".to_vec(),
            ),
            // The checkout is clean again, so the other worktree is what refuses.
            (
                vec!["! Check out: draft is checked out in core.worktrees/draft"],
                b"\x1b\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |index| {
            if index == 2 {
                run_git(&core, &["checkout", "--", "README"]);
            }
        },
    );
    assert_eq!(fs::read_to_string(readme).unwrap(), "initial\n");
    assert_eq!(
        git_stdout(&core, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_space_refuses_to_leave_a_detached_head_no_ref_holds() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["switch", "-q", "--detach"]);
    run_git(&core, &["commit", "-q", "--allow-empty", "-m", "lone"]);
    let lone = git_stdout(&core, &["rev-parse", "HEAD"]);
    let refused = format!(
        "! Check out: detached HEAD {} is not reachable from a branch, tag or remote ref · create a branch first",
        &lone[..7]
    );

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "main"], b"/main\r ".to_vec()),
            (vec![refused.as_str(), "[Local]"], b" ".to_vec()),
            // A branch holds the commit now, so the switch goes ahead.
            (
                vec!["Checked out main in core", "[Local]"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |index| {
            if index == 2 {
                run_git(&core, &["branch", "keep"]);
            }
        },
    );
    assert_eq!(
        git_stdout(&core, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
    assert_eq!(git_stdout(&core, &["rev-parse", "keep"]), lone);
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_c_creates_a_branch_from_the_checked_out_one() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "taken"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "2 local branches"], b"c".to_vec()),
            (
                vec!["Create branch / core", "name", "Enter create · Esc back"],
                b"bad..name\r".to_vec(),
            ),
            (
                vec!["Create branch / core", "Rejected: "],
                b"\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7ftaken\r".to_vec(),
            ),
            (
                vec!["Create branch / core", "Rejected: ", "already exists"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Create branch cancelled · nothing changed", "[Local]"],
                b"cfeat/new\r".to_vec(),
            ),
            (
                vec![
                    "Created branch feat/new",
                    "[Local]",
                    "3 local branches",
                    "feat/new",
                    "absent: Create branch /",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        git_stdout(&core, &["rev-parse", "feat/new"]),
        git_stdout(&core, &["rev-parse", "main"])
    );
    assert_eq!(
        git_stdout(&core, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_removes_a_merged_branch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "merged"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "merged"], b"/merged\rd".to_vec()),
            (
                vec![
                    "Delete branch · core",
                    "local",
                    "pair: BRANCH merged",
                    "absent: NOT MERGED",
                    "absent: Accept losing",
                    "Enter delete · Esc cancel",
                    "absent: Space tick",
                    "absent: [Local]",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Deleted branch merged",
                    "RESULTS",
                    "Delete branch · merged",
                    "1 / 1",
                    "████████",
                    "✓ delete merged  deleted",
                    "Enter close · Esc close",
                    "absent: [Local]",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "[Local]",
                    "No branch matches the filter",
                    "absent: Delete branch",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "merged"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_asks_before_deleting_commits_no_other_branch_holds() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    commit_on_branch(&core, "spike", "spike: first sketch");
    commit_on_branch(&core, "spike", "spike: second sketch");

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec![
                    "Delete branch · core",
                    "pair: BRANCH spike",
                    "NOT MERGED",
                    "2 commits that no other branch holds",
                    "spike: first sketch",
                    "spike: second sketch",
                    "absent: Accept losing",
                    "Enter delete · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "[Local]", "spike"],
                b"d".to_vec(),
            ),
            (vec!["Delete branch · core", "NOT MERGED"], b"\r".to_vec()),
            // A second Enter chooses nothing: the question has no selected line.
            (
                vec![
                    "loses local work",
                    "spike: second sketch",
                    "pair: y Delete",
                    "j/k select · Enter choose · Esc back",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["loses local work", "absent: Deleted branch"],
                b"\x1b".to_vec(),
            ),
            // Esc goes back to the popup, where Enter asks again.
            (
                vec![
                    "Delete branch · core",
                    "NOT MERGED",
                    "absent: loses local work",
                ],
                b"\r".to_vec(),
            ),
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_keeps_a_branch_that_changed_after_the_popup_opened() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    commit_on_branch(&core, "spike", "spike: shown");

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (vec!["Delete branch · core", "NOT MERGED"], b"\r".to_vec()),
            // A commit lands on the branch while the question is open.
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            (
                vec![
                    "! Delete: spike changed since the popup opened · nothing deleted",
                    "Delete branch · spike",
                    "failed",
                    "✗ delete spike  changed since the popup opened · nothing deleted",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["[Local]", "spike", "absent: Delete branch"],
                b"d".to_vec(),
            ),
            (vec!["Delete branch · core", "NOT MERGED"], b"\r".to_vec()),
            // The branch is rewritten to as many commits as the popup counted.
            (vec!["loses local work", "pair: y Delete"], b"y".to_vec()),
            (
                vec![
                    "! Delete: spike changed since the popup opened · nothing deleted",
                    "✗ delete spike",
                ],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |index| match index {
            3 => commit_on_branch(&core, "spike", "spike: late"),
            7 => {
                run_git(&core, &["update-ref", "refs/heads/spike", "main"]);
                commit_on_branch(&core, "spike", "spike: rewritten one");
                commit_on_branch(&core, "spike", "spike: rewritten two");
            }
            _ => {}
        },
    );
    assert_eq!(
        git_stdout(&core, &["log", "-1", "--format=%s", "spike"]),
        "spike: rewritten two"
    );
}

#[cfg(unix)]
// Slow because 205 separate `git commit` processes build the branch; one `git fast-import` would build it in a single process.
#[test]
fn inventory_branch_delete_lists_the_newest_200_commits_and_deletes_them_all_on_y() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    for index in 1..=205 {
        commit_on_branch(&core, "spike", &format!("spike step {index}"));
    }

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec![
                    "205 commits that no other branch holds",
                    "spike step 205",
                    "absent: Accept losing",
                    "absent: … and 5 more",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["loses local work", "spike step 205", "pair: y Delete"],
                b"y".to_vec(),
            ),
            (
                vec!["Scroll through every loss before deleting · PageDown"],
                b"\x1b[6~".repeat(15),
            ),
            // The oldest five are counted, not listed.
            (
                vec!["spike step 6", "… and 5 more", "absent: spike step 5 "],
                b"y".to_vec(),
            ),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_answers_y_only_once_every_commit_was_shown() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    for index in 1..=30 {
        commit_on_branch(&core, "spike", &format!("spike step {index}"));
    }

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec![
                    "30 commits that no other branch holds",
                    "spike step 30",
                    "absent: spike step 1 ",
                    "more lines",
                    "absent: Accept losing",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["loses local work", "pair: y Delete", "more lines"],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Scroll through every loss before deleting · PageDown",
                    "loses local work",
                ],
                b"\x1b[6~\x1b[6~\x1b[6~".to_vec(),
            ),
            (vec!["spike step 1", "absent: more lines"], b"y".to_vec()),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
}

/// The commits that were on screen at one width do not count at another: after a resize, `y`
/// waits until every commit has been shown at the new layout.
#[cfg(unix)]
#[test]
fn inventory_branch_delete_counts_a_loss_as_shown_only_at_the_layout_it_was_shown_in() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    for index in 1..=30 {
        commit_on_branch(
            &core,
            "spike",
            &format!("spike step {index}: the quick brown fox jumps over the lazy dog"),
        );
    }

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec!["30 commits that no other branch holds", "more lines"],
                b"\r".to_vec(),
            ),
            // Four pages were shown at 80 columns, where the subjects wrap, and the oldest
            // commits were not among them.
            (
                vec!["loses local work", "more lines", "pair: y Delete"],
                b"\x1b[6~\x1b[6~\x1b[6~\x1b[6~".to_vec(),
            ),
            (vec!["loses local work", "… 10 more lines"], b"y".to_vec()),
            (
                vec![
                    "Scroll through every loss before deleting · PageDown",
                    "loses local work",
                ],
                b"\x1b[6~\x1b[6~\x1b[6~".to_vec(),
            ),
            (vec!["absent: more lines", "spike step 1:"], b"y".to_vec()),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        0,
        |action, terminal, _| {
            if action == 4 {
                resize_pty(terminal, 24, 132);
                // The resize reaches the popup before the key does.
                std::thread::sleep(Duration::from_millis(500));
            }
            if action == 6 {
                assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "spike");
            }
        },
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
}

/// The first key after a resize only resets what was counted as shown: a page key typed then
/// does not also count the top page of the new layout, which was never drawn scrolled.
#[cfg(unix)]
#[test]
fn inventory_branch_delete_shows_the_new_layout_before_a_page_key_after_a_resize_counts() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    for index in 1..=60 {
        commit_on_branch(
            &core,
            "spike",
            &format!("spike step {index}: the quick brown fox jumps over the lazy dog"),
        );
    }

    run_inventory_pty_with_exit_observing(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec!["60 commits that no other branch holds", "more lines"],
                b"\r".to_vec(),
            ),
            (
                vec!["loses local work", "more lines", "pair: y Delete"],
                b"\x1b[6~\x1b[6~\x1b[6~".to_vec(),
            ),
            (vec!["loses local work", "… 80 more lines"], Vec::new()),
            // The resize leaves the old scroll on screen. The page key typed first only starts
            // counting again from the top, which is drawn next.
            (
                vec!["loses local work", "… 4 more lines"],
                b"\x1b[6~".to_vec(),
            ),
            (vec!["spike step 60:", "more lines"], b"\x1b[6~".to_vec()),
            (vec!["absent: spike step 60:", "more lines"], b"y".to_vec()),
            (
                vec![
                    "Scroll through every loss before deleting · PageDown",
                    "loses local work",
                ],
                b"\x1b[6~\x1b[6~".to_vec(),
            ),
            (vec!["absent: more lines"], b"y".to_vec()),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        0,
        |action, terminal, _| {
            if action == 4 {
                resize_pty(terminal, 40, 132);
            }
        },
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_refuses_a_branch_checked_out_in_a_worktree() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    linked_worktree(&core, "draft", &["-b", "draft"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "draft"], b"/draft\rd".to_vec()),
            (
                vec![
                    "! Delete: draft is checked out in core.worktrees/draft",
                    "[Local]",
                    "absent: Delete branch",
                ],
                b"/\x1b".to_vec(),
            ),
            (vec!["absent: / draft", "[Local]"], b"/main\rd".to_vec()),
            (
                vec![
                    "! Delete: main is checked out in core",
                    "absent: Delete branch",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        git_stdout(
            &core,
            &["branch", "--format=%(refname:short)", "--list", "draft"]
        ),
        "draft"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_on_remote_pushes_the_delete_after_the_confirm() {
    let temp = temp_dir();
    let (home, config, core, bare) = upstream_fixture(temp.path());
    run_git(&core, &["push", "-q", "upstream", "main:feat/gone"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (vec!["[Remote]", "upstream/feat/gone"], b"/gone\rd".to_vec()),
            (
                vec![
                    "Delete branch · core",
                    "remote",
                    "pair: BRANCH upstream/feat/gone",
                    "Enter delete · Esc cancel",
                    "absent: Accept losing",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "upstream/feat/gone"],
                b"d".to_vec(),
            ),
            (vec!["Delete branch · core"], b"\r".to_vec()),
            (
                vec![
                    "Deleted remote branch upstream/feat/gone",
                    "RESULTS",
                    "Delete branch · upstream/feat/gone",
                    "1 / 1",
                    "████████",
                    "✓ delete upstream/feat/gone on upstream  deleted",
                    "Enter close · Esc close",
                    "absent: [Remote]",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["[Remote]", "No branch matches the filter"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&bare, &["branch", "--list", "feat/gone"]), "");
    assert_eq!(
        git_stdout(&bare, &["branch", "--list", "feat/remote"]),
        "feat/remote"
    );
}

/// A `git` stub in the returned tools directory that holds every `git push --delete` until the
/// release file exists, after it wrote the holding file; returns tools, holding, release.
#[cfg(unix)]
fn held_push_git(
    temp: &std::path::Path,
) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let tools = temp.join("tools");
    let holding = temp.join("holding");
    let release = temp.join("release");
    fs::create_dir_all(&tools).unwrap();
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nfor arg in \"$@\"; do if [ \"$arg\" = --delete ]; then : > {}; while [ ! -f {} ]; do /bin/sleep 0.02; done; fi; done\nexec {} \"$@\"\n",
            shell_word(&holding),
            shell_word(&release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
    (tools, holding, release)
}

#[cfg(unix)]
#[test]
fn inventory_a_held_branch_push_runs_in_the_job_popup_and_keeps_every_key() {
    let temp = temp_dir();
    let (home, config, core, bare) = upstream_fixture(temp.path());
    run_git(&core, &["push", "-q", "upstream", "main:feat/gone"]);
    let (tools, holding, release) = held_push_git(temp.path());

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (vec!["[Remote]", "upstream/feat/gone"], b"/gone\rd".to_vec()),
            (vec!["Delete branch · core", "remote"], b"\r".to_vec()),
            (
                vec![
                    "JOB · 1 row",
                    "Delete branch · upstream/feat/gone",
                    "0 / 1",
                    "▸ delete upstream/feat/gone on upstream  deleting",
                    "Deleting remote branch upstream/feat/gone…",
                    "absent: [Remote]",
                    "absent: Esc close",
                    "absent: cancel",
                ],
                // `[` would switch the tab behind, `/` open its filter, `q` quit.
                b"[/q\x1b".to_vec(),
            ),
            (
                vec![
                    "! Delete branch finishes once Git has pushed",
                    "JOB · 1 row",
                    "▸ delete upstream/feat/gone on upstream  deleting",
                    "absent: [Local]",
                    "absent: [Remote]",
                    "absent: SEARCH",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "Deleted remote branch upstream/feat/gone",
                    "RESULTS",
                    "1 / 1",
                    "✓ delete upstream/feat/gone on upstream  deleted",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "BRANCHES",
                    "[Remote]",
                    "No branch matches the filter",
                    "absent: Delete branch",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 3 {
                // The keys are written only once Git holds the push.
                wait_for_file(&holding);
            }
            if action == 4 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert_eq!(git_stdout(&bare, &["branch", "--list", "feat/gone"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_branch_push_exits_130_once_it_finishes() {
    let temp = temp_dir();
    let (home, config, core, bare) = upstream_fixture(temp.path());
    run_git(&core, &["push", "-q", "upstream", "main:feat/gone"]);
    let (tools, holding, release) = held_push_git(temp.path());

    let transcript = run_inventory_pty_with_exit(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (vec!["[Remote]", "upstream/feat/gone"], b"/gone\rd".to_vec()),
            (vec!["Delete branch · core", "remote"], b"\r".to_vec()),
            (
                vec!["JOB · 1 row", "Delete branch · upstream/feat/gone"],
                b"\x03".to_vec(),
            ),
            // The held push keeps the exit waiting until the test releases it.
            (
                vec![
                    "printed: lager: waiting for the branch delete of upstream/feat/gone to finish…",
                ],
                Vec::new(),
            ),
        ],
        32,
        132,
        130,
        |action| {
            if action == 3 {
                wait_for_file(&holding);
            }
            if action == 4 {
                fs::write(&release, "go").unwrap();
            }
        },
    );
    assert!(
        transcript
            .contains("lager: Deleted remote branch upstream/feat/gone · completed changes remain"),
        "{transcript}"
    );
    assert_eq!(git_stdout(&bare, &["branch", "--list", "feat/gone"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_on_remote_asks_before_deleting_commits_only_it_holds() {
    let temp = temp_dir();
    let (home, config, core, bare) = upstream_fixture(temp.path());
    run_git(&core, &["branch", "lonely"]);
    commit_on_branch(&core, "lonely", "lonely: only on the remote");
    run_git(&core, &["push", "-q", "upstream", "lonely:feat/lonely"]);
    run_git(&core, &["branch", "-D", "lonely"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (
                vec!["[Remote]", "upstream/feat/lonely"],
                b"/lonely\rd".to_vec(),
            ),
            (
                vec![
                    "Delete branch · core",
                    "remote",
                    "NOT MERGED",
                    "1 commit held by no other ref",
                    "lonely: only on the remote",
                    "absent: Accept losing",
                    "Enter delete · Esc cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "lonely: only on the remote",
                    "pair: y Delete",
                ],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Deleted remote branch upstream/feat/lonely",
                    "✓ delete upstream/feat/lonely on upstream  deleted",
                ],
                b"\r".to_vec(),
            ),
            (vec!["[Remote]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&bare, &["branch", "--list", "feat/lonely"]), "");
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_on_remote_deletes_nothing_once_the_remote_moved() {
    let temp = temp_dir();
    let (home, config, _, bare) = upstream_fixture(temp.path());
    // A second clone moves feat/remote after core last fetched it.
    let other = temp.path().join("other");
    run_git(
        temp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    run_git(&other, &["config", "user.email", "lager@example.invalid"]);
    run_git(&other, &["config", "user.name", "lager"]);
    run_git(&other, &["switch", "-q", "feat/remote"]);
    fs::write(other.join("moved"), "moved\n").unwrap();
    run_git(&other, &["add", "moved"]);
    run_git(&other, &["commit", "-qm", "moved"]);
    run_git(&other, &["push", "-q", "origin", "feat/remote"]);
    let moved = git_stdout(&other, &["rev-parse", "HEAD"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (
                vec!["[Remote]", "upstream/feat/remote"],
                b"/feat\rd".to_vec(),
            ),
            (
                vec!["Delete branch · core", "absent: Accept losing"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "! Delete failed: ! [rejected] (delete) -> feat/remote (stale info)",
                    "Delete branch · upstream/feat/remote",
                    "failed",
                    "✗ delete upstream/feat/remote on upstream  ! [rejected] (delete) -> feat/remote (stale info)",
                    "Enter close · Esc close",
                ],
                b"\r".to_vec(),
            ),
            (vec!["[Remote]", "upstream/feat/remote"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&bare, &["rev-parse", "feat/remote"]), moved);
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_on_remote_keeps_a_branch_whose_holder_went_after_the_popup_opened() {
    let temp = temp_dir();
    let (home, config, core, bare) = upstream_fixture(temp.path());
    run_git(&core, &["branch", "lonely"]);
    commit_on_branch(&core, "lonely", "lonely: held by the local branch");
    run_git(&core, &["push", "-q", "upstream", "lonely:feat/lonely"]);

    run_inventory_pty_actions_with_hook(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (
                vec!["[Remote]", "upstream/feat/lonely"],
                b"/lonely\rd".to_vec(),
            ),
            // The local branch that held the commits goes while the popup is open.
            (
                vec!["Delete branch · core", "remote", "absent: Accept losing"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "! Delete: upstream/feat/lonely changed since the popup opened · nothing deleted",
                    "✗ delete upstream/feat/lonely on upstream  changed since the popup opened",
                ],
                b"\r".to_vec(),
            ),
            (vec!["[Remote]", "upstream/feat/lonely"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |index| {
            if index == 2 {
                run_git(&core, &["branch", "-q", "-D", "lonely"]);
            }
        },
    );
    assert_eq!(
        git_stdout(&bare, &["log", "-1", "--format=%s", "feat/lonely"]),
        "lonely: held by the local branch"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_delete_needs_no_tick_for_a_branch_another_branch_holds() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    commit_on_branch(&core, "spike", "spike: kept by keeper");
    run_git(&core, &["branch", "keeper", "spike"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (
                vec![
                    "Delete branch · core",
                    "absent: NOT MERGED",
                    "absent: Accept losing",
                    "Enter delete · Esc cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
    assert_eq!(
        git_stdout(&core, &["rev-parse", "keeper^{commit}"]).len(),
        40
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_c_on_remote_answers_why_and_changes_nothing() {
    let temp = temp_dir();
    let (home, config, core, _) = upstream_fixture(temp.path());
    let before = git_stdout(&core, &["for-each-ref", "--format=%(refname)"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b]".to_vec()),
            (vec!["[Remote]", "upstream/feat/remote"], b"c".to_vec()),
            (
                vec![
                    "Create branch unavailable: branches are created on Local",
                    "[Remote]",
                    "absent: Create branch /",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        git_stdout(&core, &["for-each-ref", "--format=%(refname)"]),
        before
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_tabs_footer_drops_the_hints_that_do_not_fit_and_help_lists_them() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, _) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"b".to_vec(),
            ),
            // The whole Local footer needs 101 cells; the popup holds 94 at 132 columns.
            (
                vec![
                    "[Local]",
                    "│  Space check out · Enter session · c create · d delete · w worktree · y yank · / filter  ",
                    "absent: Ctrl+r f",
                ],
                b"?".to_vec(),
            ),
            (
                vec!["Worktrees mode", "fetch every remote"],
                b"\x1b".to_vec(),
            ),
            (vec!["[Local]", "absent: Worktrees mode"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Worktrees /", "selected: core"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_enter_on_a_worktree_row_opens_its_own_session_and_marks_that_row() {
    let temp = temp_dir();
    let (home, config, _) = nested_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "pair: Enter session",
                    "absent: ●",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "pair: w worktrees",
                    "pair: Enter open",
                    "pair: i inspect",
                    "pair: t toggle",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["absent: Keyboard /"], b"twq".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Toggle display"],
                b"j\r".to_vec(),
            ),
        ],
        40,
        160,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Opened session core · Cold"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);

    // The next run marks only the worktree's row, counts it as open and switches to it.
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"f".to_vec()),
            // The popup counts sessions once the session list has answered.
            (vec!["pair: none 1"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: none 1"], b"\x13".to_vec()),
            // Ctrl+s finds the worktree's session while worktree rows are off.
            (
                vec!["NORMAL · 1 of 1 rows · 1 worktree", "● └ cold"],
                b"\x13".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: filter:", "absent: └ cold"],
                b"twq".to_vec(),
            ),
            (
                vec![
                    "NORMAL · 1 row · 2 worktrees",
                    "● ├ cold",
                    "absent: ● core",
                    "absent: ● └ hot",
                ],
                b"f".to_vec(),
            ),
            (vec!["pair: open 1", "pair: none 2"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row · 2 worktrees"], b"\x13".to_vec()),
            // core has no session of its own: it stays above its worktree.
            (
                vec![
                    "NORMAL · 1 of 1 rows · 1 worktree",
                    "● └ cold",
                    "absent: core.worktrees/hot",
                ],
                b"j\r".to_vec(),
            ),
        ],
        32,
        160,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Switched to session core · Cold"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
}

/// `lager tui` with the fake `rex` first on `PATH` and its state under `<temp>/rex/state`. No
/// call can reach a real Rex: the environment is cleared, `HOME` is the sandbox, and
/// `REX_SERVER` names a socket that does not exist.
#[cfg(unix)]
fn session_tui(
    temp: &std::path::Path,
    home: &std::path::Path,
    config: &std::path::Path,
) -> (Command, std::path::PathBuf) {
    let (mut command, state) = session_lager(temp, home, config);
    command.arg("tui");
    (command, state)
}

/// `lager` in the sandbox `session_tui` describes, for any command.
#[cfg(unix)]
fn session_lager(
    temp: &std::path::Path,
    home: &std::path::Path,
    config: &std::path::Path,
) -> (Command, std::path::PathBuf) {
    let (bin, state) = support::install_fake_rex(&temp.join("rex"));
    let mut command = support::lager_with_path(home, config, Some(&bin));
    command
        .env("REX_ARGS_LOG", state.join("args.log"))
        .env("REX_STATE", &state)
        .env(
            "REX_SERVER",
            format!("unix://{}", temp.join("none.sock").display()),
        )
        .env("REX_RUNTIME_DIR", temp.join("rex-runtime"));
    (command, state)
}

/// The fake's calls that contain `part`.
#[cfg(unix)]
fn rex_calls(state: &std::path::Path, part: &str) -> usize {
    fs::read_to_string(state.join("args.log"))
        .unwrap_or_default()
        .lines()
        .filter(|call| call.contains(part))
        .count()
}

/// What the terminal received after the inventory left the alternate screen.
#[cfg(unix)]
fn after_restore(transcript: &str) -> &str {
    transcript
        .rsplit_once("\x1b[?1049l")
        .map(|(_, after)| after)
        .unwrap_or_default()
}

#[cfg(unix)]
#[test]
fn inventory_enter_opens_the_session_closes_and_names_it() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "pair: Enter session",
                    "absent: ●",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "This row",
                    "pair: Enter open",
                    "pair: Ctrl+s only",
                    "absent: Sessions",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Keyboard /"],
                b"\x10".to_vec(),
            ),
            (vec!["PALETTE", "pair: session Enter"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: PALETTE"], b"\r".to_vec()),
        ],
        44,
        132,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Opened session core"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 1);

    // The next run marks the row and switches to the same session.
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[(
            vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● core"],
            b"\r".to_vec(),
        )],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Switched to session core"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 2);
}

#[cfg(unix)]
#[test]
fn inventory_enter_stays_open_with_the_reason_or_the_failure() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        &format!("\n[[repositories]]\nurl = \"github.com/org/ghost\"\n{SESSION_SECTION}"),
    );
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("create-fails"), "").unwrap();

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: Enter session"],
                b"/ghost\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "selected: ghost"], b"\r".to_vec()),
            (
                vec!["Open session unavailable: no checkout at the destination"],
                b"\x10open session".to_vec(),
            ),
            (
                vec!["PALETTE", "pair: session no", "checkout at the destination"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: PALETTE"],
                b"\x7f/core\r".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "selected: core"], b"\r".to_vec()),
            (
                vec![
                    "! Open session failed: stdin:4: session.create",
                    "NORMAL · 1 row · 1 problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert!(
        !after_restore(&transcript).contains("session core"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 0);
}

#[cfg(unix)]
#[test]
fn inventory_says_once_that_sessions_are_unavailable_and_enter_repeats_it() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("offline"), "").unwrap();

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "Sessions unavailable: no Rex server is running",
                    "absent: ! Sessions",
                    "absent: No active operation",
                    "absent: Enter session",
                    "absent: ●",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Open session unavailable: no Rex server is running"],
                vec![0x12],
            ),
            // Sent once the list after the refresh has been answered.
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"j".to_vec()),
            (
                vec![
                    "NORMAL · 1 row",
                    "No active operation",
                    "absent: Sessions unavailable",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Open session unavailable: no Rex server is running",
                    "absent: Sessions unavailable",
                    "absent: problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if action == 2 {
                wait_for_answers(&state, "session.list", 2);
            }
        },
    );
    assert_eq!(rex_calls(&state, "do - --json"), 0);
}

/// Waits until the offline fake answered `count` calls containing `part`, and lager had time
/// to read them.
#[cfg(unix)]
fn wait_for_answers(state: &std::path::Path, part: &str, count: usize) {
    let answered = || {
        fs::read_to_string(state.join("answered"))
            .unwrap_or_default()
            .lines()
            .filter(|call| call.contains(part))
            .count()
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while answered() < count {
        assert!(Instant::now() < deadline, "no {count} calls of {part}");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
}

#[cfg(unix)]
#[test]
fn inventory_records_a_failed_session_list_as_a_problem() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("bad-list"), "").unwrap();

    run_inventory_pty_with_exit(
        &mut command,
        &[(
            vec![
                "NORMAL · 1 row · 1 problem",
                "absent: Scanning",
                "absent: Sessions unavailable",
                "absent: Enter session",
            ],
            b"q".to_vec(),
        )],
        32,
        132,
        1,
        |_| {},
    );
}

#[cfg(unix)]
#[test]
fn inventory_answers_keys_while_a_session_opens() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    tracked_repo(&home.join("repos/org/dots"), "git@github.com:org/dots.git");
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("hold-create"), "").unwrap();

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "absent: Scanning", "pair: Enter session"],
                b"/core\r\x7f".to_vec(),
            ),
            (vec!["NORMAL · 2 rows", "selected: core"], b"\r".to_vec()),
            (vec!["Opening session core…"], b"j".to_vec()),
            (
                vec!["selected: dots", "Opening session core…"],
                b"\r".to_vec(),
            ),
            (
                vec!["Open session unavailable: a session is opening"],
                Vec::new(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if action == 4 {
                fs::write(state.join("release"), "").unwrap();
            }
        },
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Opened session core"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_a_configured_s_searches_and_leaves_the_session_on_enter() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(
        temp.path(),
        &format!(
            "{SESSION_SECTION}\n[inventory.keys.normal]\nsearch = [\"s\"]\nsession_menu = [\"Ctrl+o\"]\n"
        ),
    );
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: s search"],
                b"s".to_vec(),
            ),
            (vec!["SEARCH · 1 row"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Enter accept"],
                b"\x10open session".to_vec(),
            ),
            (
                vec!["PALETTE", "pair: session Enter", "absent: session s"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: PALETTE"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert_eq!(rex_calls(&state, "do - --json"), 0);
}

/// The line of `screen` that holds `part`.
#[cfg(unix)]
fn line_of<'a>(screen: &'a str, part: &str) -> &'a str {
    screen
        .lines()
        .find(|line| line.contains(part))
        .unwrap_or_else(|| panic!("no {part:?} in {screen}"))
}

/// The focused line of `frame`, a reversed run, without its padding.
#[cfg(unix)]
fn focused_line(frame: &str, rows: usize, cols: usize) -> Vec<String> {
    reversed_runs(frame, rows, cols)
        .into_iter()
        .map(|run| run.trim().to_owned())
        .collect()
}

/// Clipboard stubs beside the fake `rex` that write what they are given to `copied`.
#[cfg(unix)]
fn session_clipboard(temp: &std::path::Path, copied: &std::path::Path) {
    let bin = temp.join("rex/bin");
    desktop_stubs(
        &bin,
        &["pbcopy", "wl-copy", "xclip", "xsel", "clip"],
        &format!("exec cat > {}", shell_word(copied)),
    );
    fs::write(copied, "").unwrap();
}

#[cfg(unix)]
#[test]
fn inventory_s_menu_creates_yanks_renames_and_closes_the_rows_session() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    let copied = temp.path().join("copied");
    session_clipboard(temp.path(), &copied);
    let records = temp.path().join("lager-test-cache/sessions.json");
    let mut frames = Vec::new();
    let mut yanked = Vec::new();

    run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 1 row",
                    "absent: Scanning",
                    "pair: Enter session",
                    "absent: ●",
                ],
                b"s".to_vec(),
            ),
            (
                vec![
                    "SESSION · 1 row",
                    "Session · core",
                    "closed",
                    "c Create session",
                    "↵ Show session",
                    "m Rename",
                    "y Yank label",
                    "d Close session",
                    "j/k select · Esc close",
                ],
                b"m".to_vec(),
            ),
            (
                vec!["Rename unavailable: no session open", "SESSION · 1 row"],
                b"\r".to_vec(),
            ),
            (
                vec!["Created session core", "NORMAL · 1 row", "pair: ● core"],
                b"s".to_vec(),
            ),
            (
                vec!["SESSION · 1 row", "Session · core", "open", "y Yank label"],
                b"c".to_vec(),
            ),
            (
                vec!["Create session unavailable: already open", "SESSION"],
                b"y".to_vec(),
            ),
            (
                vec!["Copied session label of core", "NORMAL · 1 row"],
                b"sm".to_vec(),
            ),
            (vec!["Rename session", "INPUT"], b"\x15\r".to_vec()),
            (
                vec!["Rejected: a label needs a character"],
                b"Core main\r".to_vec(),
            ),
            (
                vec!["Renamed session core to Core main", "NORMAL · 1 row"],
                b"s".to_vec(),
            ),
            (vec!["SESSION", "Core main"], b"d".to_vec()),
            (
                vec!["Closed session Core main", "NORMAL · 1 row", "absent: ●"],
                b"s".to_vec(),
            ),
            (vec!["SESSION", "closed"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: SESSION"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, _, frame| {
            if matches!(action, 1 | 4 | 10) {
                frames.push((screen_text(frame, 32, 132), focused_line(frame, 32, 132)));
            }
            if action == 6 {
                yanked.push(fs::read(&copied).unwrap());
            }
            if action == 10 {
                let saved = fs::read_to_string(&records).unwrap();
                assert!(saved.contains("\"label\": \"Core main\""), "{saved}");
            }
        },
    );
    let [(closed, closed_focus), (open, open_focus), (renamed, _)] = frames.as_slice() else {
        panic!("expected three frames: {frames:?}");
    };
    assert!(
        line_of(closed, "c Create session").ends_with('│'),
        "{closed}"
    );
    assert!(!line_of(closed, "c Create session").contains("already open"));
    for line in [
        "↵ Show session",
        "m Rename",
        "y Yank label",
        "d Close session",
    ] {
        assert!(
            line_of(closed, line).contains("no session open"),
            "{closed}"
        );
    }
    assert!(
        closed_focus.iter().any(|run| run == "c Create session"),
        "{closed_focus:?}"
    );
    assert!(
        line_of(open, "c Create session").contains("already open"),
        "{open}"
    );
    assert!(line_of(open, "y Yank label").contains("core"), "{open}");
    for line in ["↵ Show session", "m Rename", "d Close session"] {
        assert!(!line_of(open, line).contains("no session open"), "{open}");
    }
    assert!(
        open_focus.iter().any(|run| run == "↵ Show session"),
        "{open_focus:?}"
    );
    assert!(
        line_of(renamed, "y Yank label").contains("Core main"),
        "{renamed}"
    );
    assert_eq!(yanked, [b"core".to_vec()]);
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(
        rex_calls(&state, "session rename -- session:1 Core main"),
        1
    );
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 0);
    let saved = fs::read_to_string(&records).unwrap();
    assert!(!saved.contains("session:1"), "{saved}");
}

#[cfg(unix)]
#[test]
fn inventory_s_menu_enter_shows_an_open_session_and_escapes_its_label() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    create_sessions(temp.path(), &home, &config, &[&core]);
    let records = temp.path().join("lager-test-cache/sessions.json");
    let saved = fs::read_to_string(&records).unwrap();
    fs::write(
        &records,
        saved.replace("\"label\": \"core\"", "\"label\": \"core\\u001b[2Jx\""),
    )
    .unwrap();
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● core"],
                b"?".to_vec(),
            ),
            (vec!["This row", "pair: s session"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row", "absent: Keyboard /"],
                b"\x10session".to_vec(),
            ),
            (
                vec![
                    "PALETTE",
                    "Session …",
                    "pair: s ↵",
                    "pair: s m",
                    "pair: s y",
                    "pair: s d",
                    "pair: already open",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: PALETTE"], b"s".to_vec()),
            (
                vec!["Session · core", "open", "core\\x1b[2Jx"],
                b"\r".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Switched to session core\\x1b[2Jx"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_s_menu_on_a_worktree_row_acts_on_that_worktrees_session() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"twq".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "absent: Toggle display"],
                b"js".to_vec(),
            ),
            (vec!["SESSION", "Session · cold", "closed"], b"c".to_vec()),
            (
                vec!["Created session core · Cold", "● ├ cold", "absent: ● core"],
                b"s".to_vec(),
            ),
            (vec!["SESSION", "open", "core · Cold"], b"d".to_vec()),
            (
                vec!["Closed session core · Cold", "absent: ●"],
                b"ks".to_vec(),
            ),
            (
                vec!["SESSION", "Session · core", "closed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: SESSION"], b"q".to_vec()),
        ],
        32,
        160,
        0,
        |action| {
            if action == 4 {
                let saved =
                    fs::read_to_string(temp.path().join("lager-test-cache/sessions.json")).unwrap();
                let cold =
                    fs::canonicalize(core.parent().unwrap().join("core.worktrees/cold")).unwrap();
                assert!(
                    saved.contains(&format!("{:?}", cold.display().to_string())),
                    "{saved}"
                );
            }
        },
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_s_menu_reports_failed_session_calls_and_keeps_the_record() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    create_sessions(temp.path(), &home, &config, &[&core]);
    let records = temp.path().join("lager-test-cache/sessions.json");
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    let kept = |records: &std::path::Path| {
        let saved = fs::read_to_string(records).unwrap();
        assert!(saved.contains("\"label\": \"core\""), "{saved}");
        assert!(saved.contains("session:1"), "{saved}");
    };

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● core"],
                b"sm".to_vec(),
            ),
            (vec!["Rename session core"], b"\x15Broken\r".to_vec()),
            (
                vec![
                    "! Rename failed: stream response \"control-1\" failed: internal error",
                    "1 problem",
                ],
                b"sm".to_vec(),
            ),
            (vec!["Rename session core"], b"\x15Gone\r".to_vec()),
            (
                vec!["Rename unavailable: no Rex server is running", "absent: ●"],
                vec![0x12],
            ),
            (vec!["NORMAL · 1 row", "pair: ● core"], b"sd".to_vec()),
            (
                vec![
                    "! Close session failed: stream response \"control-1\" failed: internal error",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| match action {
            0 => fs::write(state.join("rename-fails"), "").unwrap(),
            2 => {
                kept(&records);
                fs::remove_file(state.join("rename-fails")).unwrap();
                fs::write(state.join("offline"), "").unwrap();
            }
            4 => {
                kept(&records);
                fs::remove_file(state.join("offline")).unwrap();
            }
            5 => fs::write(state.join("destroy-fails"), "").unwrap(),
            6 => kept(&records),
            _ => {}
        },
    );
    assert_eq!(rex_calls(&state, "session rename -- session:1 Broken"), 1);
    // Offline, the session list fails first, so the rename never reaches Rex.
    assert_eq!(rex_calls(&state, "Gone"), 0);
    assert_eq!(rex_calls(&state, "session.destroy"), 1);

    // A create that Rex refuses records nothing.
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("create-fails"), "").unwrap();
    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: Enter session"],
                b"sc".to_vec(),
            ),
            (
                vec![
                    "! Create session failed: stdin:4: session.create",
                    "1 problem",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    let saved =
        fs::read_to_string(temp.path().join("lager-test-cache/sessions.json")).unwrap_or_default();
    assert!(!saved.contains("session:"), "{saved}");
}

#[cfg(unix)]
#[test]
fn inventory_palette_runs_a_session_line() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    create_sessions(temp.path(), &home, &config, &[&core]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● core"],
                b"\x10rename session".to_vec(),
            ),
            (vec!["PALETTE", "pair: s m"], b"\r".to_vec()),
            (
                vec!["Rename session core", "INPUT", "absent: PALETTE"],
                b"\x15Via palette\r".to_vec(),
            ),
            (
                vec!["Renamed session core to Via palette", "NORMAL · 1 row"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert_eq!(
        rex_calls(&state, "session rename -- session:1 Via palette"),
        1
    );
    let saved = fs::read_to_string(temp.path().join("lager-test-cache/sessions.json")).unwrap();
    assert!(saved.contains("\"label\": \"Via palette\""), "{saved}");
}

#[cfg(unix)]
#[test]
fn inventory_s_menu_renames_a_worktrees_session_and_esc_changes_nothing() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), SESSION_SECTION);
    let cold = core.parent().unwrap().join("core.worktrees/cold");
    create_sessions(temp.path(), &home, &config, &[&cold]);
    let records = temp.path().join("lager-test-cache/sessions.json");
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"twq".to_vec()),
            (
                vec!["NORMAL · 1 row · 2 worktrees", "● ├ cold"],
                b"jsm".to_vec(),
            ),
            (vec!["Rename session core · Cold", "INPUT"], b"x".to_vec()),
            (vec!["core · Coldx"], b"\x1b".to_vec()),
            (
                vec!["Rename cancelled · nothing changed", "NORMAL"],
                b"sm".to_vec(),
            ),
            (
                vec!["Rename session core · Cold", "INPUT"],
                b"\x15Cold fix\r".to_vec(),
            ),
            (
                vec!["Renamed session core · Cold to Cold fix", "NORMAL"],
                b"q".to_vec(),
            ),
        ],
        32,
        160,
        0,
        |action| {
            if action == 4 {
                assert_eq!(rex_calls(&state, "session rename"), 0);
                let saved = fs::read_to_string(&records).unwrap();
                assert!(saved.contains("\"label\": \"core · Cold\""), "{saved}");
            }
        },
    );
    assert_eq!(rex_calls(&state, "session rename"), 1);
    assert_eq!(rex_calls(&state, "session rename -- session:1 Cold fix"), 1);
    let saved = fs::read_to_string(&records).unwrap();
    let key = fs::canonicalize(&cold).unwrap();
    assert!(
        saved.contains(&format!("{:?}", key.display().to_string())),
        "{saved}"
    );
    assert!(saved.contains("\"label\": \"Cold fix\""), "{saved}");
}

#[cfg(unix)]
#[test]
fn inventory_s_says_why_without_a_session_section() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), "");
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"s".to_vec()),
            (
                vec![
                    "Session unavailable: no [session] section in the configuration",
                    "NORMAL · 1 row",
                ],
                b"\x10".to_vec(),
            ),
            (
                vec!["PALETTE", "absent: Create session", "absent: Session …"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: PALETTE"], b"?".to_vec()),
            (
                vec!["Keyboard / effective bindings", "absent: session …"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Keyboard /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(!state.join("args.log").exists());
}

#[cfg(unix)]
#[test]
fn inventory_without_a_session_section_shows_and_asks_nothing_about_sessions() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), "");
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    let mut frames = Vec::new();

    run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"\r".to_vec()),
            (
                vec![
                    "NORMAL · 1 row",
                    "Open session unavailable: no [session] section in the configuration",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Keyboard / effective bindings",
                    "absent: Session of the current repository",
                    "absent: Sessions",
                    "absent: mode: session",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "absent: Keyboard /"],
                b"\x10".to_vec(),
            ),
            (vec!["PALETTE", "absent: Open session"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: PALETTE"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, _, frame| {
            if matches!(action, 0 | 1) {
                frames.push(screen_text(frame, 32, 132));
            }
        },
    );
    let [before, after] = frames.as_slice() else {
        panic!("expected two frames: {frames:?}");
    };
    // Enter only says why on the status line.
    let changed = before
        .lines()
        .zip(after.lines())
        .filter(|(before, after)| before != after)
        .map(|(_, after)| after)
        .collect::<Vec<_>>();
    assert_eq!(
        changed,
        ["  Open session unavailable: no [session] section in the configuration"],
        "{after}"
    );
    assert!(!before.contains("session"), "{before}");
    assert!(!state.join("args.log").exists());
}

#[cfg(unix)]
#[test]
fn inventory_quit_waits_for_an_open_in_flight_and_records_it() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("hold-create"), "").unwrap();

    let transcript = run_inventory_pty_with_exit_observing(
        &mut command,
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "pair: Enter session"],
                b"\r".to_vec(),
            ),
            (vec!["Opening session core…"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action, terminal, _| {
            if action == 1 {
                // Rex answers once the inventory gave the terminal back.
                let (terminal, release) = (terminal.try_clone().unwrap(), state.join("release"));
                std::thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(20);
                    while Instant::now() < deadline
                        && !rustix_openpty::rustix::termios::tcgetattr(&terminal)
                            .unwrap()
                            .local_modes
                            .contains(rustix_openpty::rustix::termios::LocalModes::ICANON)
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    fs::write(release, "").unwrap();
                });
            }
        },
    );
    let after = after_restore(&transcript);
    assert!(
        after.contains("lager: waiting for session core to open…"),
        "{transcript:?}"
    );
    assert!(
        after.trim_end().ends_with("Opened session core"),
        "{transcript:?}"
    );
    let records = fs::read_to_string(temp.path().join("lager-test-cache/sessions.json")).unwrap();
    assert!(records.contains("org/core"), "{records}");
}

/// Opens the session of each worktree in `paths` through `lager session create`, as the
/// inventory finds them later.
#[cfg(unix)]
fn create_sessions(
    temp: &std::path::Path,
    home: &std::path::Path,
    config: &std::path::Path,
    paths: &[&std::path::Path],
) {
    for path in paths {
        let (mut command, _) = session_lager(temp, home, config);
        let output = command
            .args(["session", "create"])
            .arg(path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_opens_the_session_of_a_worktree_it_creates() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w".to_vec(),
            ),
            (
                vec![
                    "Worktrees / core",
                    "Enter session · c create · d delete · y yank · / filter · Ctrl+r fetch · Esc close",
                ],
                b"c".to_vec(),
            ),
            (vec!["Add worktree / core"], b"skip\r".to_vec()),
            (
                vec![
                    "Add worktree / plan",
                    "pair: session core",
                    "core · Skip",
                    "[x] Open session",
                    "j/k select · s session · Enter choose · Esc back",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Confirmation mode",
                    "pair: s plan:",
                    "plan: open the session after",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree / plan", "absent: Keyboard /"],
                b"s".to_vec(),
            ),
            (vec!["[ ] Open session", "absent: [x]"], b"\r".to_vec()),
            (
                vec![
                    "Created worktree ~/repos/org/core.worktrees/skip on new branch skip",
                    "WORKTREES · 1 row",
                ],
                b"c".to_vec(),
            ),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            (
                vec!["Add worktree / plan", "core · Fix", "[x] Open session"],
                b"\r".to_vec(),
            ),
            (
                vec!["Opening session core · Fix…", "WORKTREES · 1 row"],
                Vec::new(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if action == 7 {
                assert_eq!(rex_calls(&state, "do - --json"), 0);
                assert_eq!(rex_calls(&state, "client.perform"), 0);
                fs::write(state.join("hold-create"), "").unwrap();
            }
            if action == 10 {
                fs::write(state.join("release"), "").unwrap();
            }
        },
    );
    fs::remove_file(state.join("hold-create")).unwrap();
    let after = after_restore(&transcript);
    let created = after
        .find("Created worktree ~/repos/org/core.worktrees/fix on new branch fix")
        .unwrap_or_else(|| panic!("{transcript:?}"));
    assert!(
        after.trim_end().ends_with("Opened session core · Fix")
            && created < after.find("Opened session").unwrap(),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 1);

    // The next run marks the new worktree, and Enter there switches to its session.
    let (mut command, _) = session_tui(temp.path(), &home, &config);
    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w".to_vec(),
            ),
            (
                vec![
                    "pair: ● ~/repos/org/core.worktrees/fix",
                    "absent: ● ~/repos/org/core.worktrees/skip",
                ],
                b"?".to_vec(),
            ),
            (
                vec![
                    "Worktrees mode",
                    "pair: Enter open",
                    "open the session of the worktree or of the branch's worktree",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Keyboard /"],
                b"j\r".to_vec(),
            ),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Switched to session core · Fix"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 2);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_enter_on_a_branch_opens_the_session_of_its_worktree() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    linked_worktree(&core, "draft", &["-b", "draft"]);
    run_git(&core, &["branch", "lone"]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"b".to_vec(),
            ),
            (
                vec!["[Local]", "3 local branches", "Enter session"],
                b"/lone\r".to_vec(),
            ),
            // A branch without a worktree says so and opens nothing.
            (vec!["/ lone", "branch  commit"], b"\r".to_vec()),
            (
                vec![
                    "Open session unavailable: lone has no worktree · w creates one",
                    "[Local]",
                ],
                b"/\x1b".to_vec(),
            ),
            (vec!["absent: / lone", "[Local]"], b"/draft\r".to_vec()),
            (vec!["/ draft", "absent: lone  "], b"\r".to_vec()),
            (vec!["Opening session core · Draft…"], Vec::new()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Opened session core · Draft"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_closes_a_session_only_when_ticked_and_after_the_removal() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let draft = linked_worktree(&core, "draft", &["-b", "draft"]);
    let spare = linked_worktree(&core, "spare", &["-b", "spare"]);
    create_sessions(temp.path(), &home, &config, &[&draft, &spare]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w".to_vec(),
            ),
            (
                vec![
                    "pair: ● ~/repos/org/core.worktrees/draft",
                    "pair: ● ~/repos/org/core.worktrees/spare",
                ],
                b"jd".to_vec(),
            ),
            (
                vec![
                    "Delete · draft",
                    "[x] Worktree",
                    "[ ] Close session",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/draft · branch draft kept",
                    "RESULTS",
                    "1 / 1",
                    "absent: Closed session",
                    "absent: close session",
                ],
                b"\r".to_vec(),
            ),
            (vec!["WORKTREES · 1 row"], b"d".to_vec()),
            (
                vec!["Delete · spare", "[ ] Close session"],
                b"j \r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/spare · branch spare kept · Closed session core · Spare",
                    "RESULTS",
                    "2 / 2",
                    "✓ remove ~/repos/org/core.worktrees/spare",
                    "✓ close session core · Spare",
                    "pair: Spare closed",
                ],
                b"\r".to_vec(),
            ),
            (vec!["WORKTREES · 1 row"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 3 {
                assert!(!draft.exists());
                assert_eq!(rex_calls(&state, "session.destroy"), 0);
            }
        },
    );
    assert!(!spare.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
    assert_eq!(rex_calls(&state, "client.perform"), 0);
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_worktree_row_removes_it_and_closes_its_session_only_when_ticked() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), SESSION_SECTION);
    let worktrees = core.with_file_name("core.worktrees");
    let (cold, hot) = (worktrees.join("cold"), worktrees.join("hot"));
    create_sessions(temp.path(), &home, &config, &[&cold, &hot]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"twq".to_vec(),
            ),
            (vec!["├ cold", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: cold"], b"d".to_vec()),
            (
                vec![
                    "DELETE",
                    "Delete · cold",
                    "worktree of core",
                    "[x] Worktree",
                    "core.worktrees/cold",
                    "[ ] Close session",
                    "core · Cold",
                    "absent: Accept losing",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/cold · branch fixcold kept",
                    "RESULTS",
                    "absent: Closed session",
                    "absent: close session",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["NORMAL ·", "absent: RESULTS", "absent: Delete ·"],
                b"/hot\r".to_vec(),
            ),
            (vec!["└ hot", "absent: ├ cold"], b"d".to_vec()),
            (
                vec![
                    "Delete · hot",
                    "[x] Worktree",
                    "[ ] Close session",
                    "LOSSES",
                    "~/repos/org/core.worktrees/hot",
                    "absent: Accept losing",
                ],
                b"j ".to_vec(),
            ),
            (
                vec!["[x] Close session", "1 untracked file"],
                b"\r".to_vec(),
            ),
            (
                vec!["Delete · hot", "loses local work", "pair: y Delete"],
                b"y".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/hot · branch hot kept · Closed session core · Hot",
                    "RESULTS",
                    "✓ close session core · Hot",
                    "pair: Hot closed",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: RESULTS"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 4 {
                assert!(!cold.exists());
                assert_eq!(rex_calls(&state, "session.destroy"), 0);
            }
        },
    );
    assert!(!hot.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_repository_row_closes_its_session_with_the_checkout_when_ticked() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let spare = home.join("repos/org/spare");
    tracked_repo(&spare, "git@github.com:org/spare.git");
    create_sessions(temp.path(), &home, &config, &[&core, &spare]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec![
                    "NORMAL · 2 rows",
                    "absent: Scanning",
                    "pair: ● core",
                    "pair: ● spare",
                ],
                b"j".to_vec(),
            ),
            (vec!["selected: spare"], b"d".to_vec()),
            (
                vec!["Delete · spare", "[x] Checkout", "[ ] Close session"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "pair: SUCCEEDED spare",
                    "Batch done · 1 succeeded",
                    "absent: Closed session",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "selected: core", "absent: Batch /"],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete · core",
                    "[x] Checkout",
                    "~/repos/org/core",
                    "[ ] Close session",
                    "absent: Accept losing",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b" j \r".to_vec(),
            ),
            (
                vec![
                    "! Delete: Close session goes with the checkout",
                    "[ ] Checkout",
                    "[x] Close session",
                ],
                b"k \r".to_vec(),
            ),
            (
                vec![
                    "Batch / Remove only",
                    "pair: SUCCEEDED core",
                    "Batch done · 1 succeeded · Closed session core",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 3 {
                assert!(!spare.exists());
                assert_eq!(rex_calls(&state, "session.destroy"), 0);
            }
            if action == 6 {
                assert!(core.exists());
                assert_eq!(rex_calls(&state, "session.destroy"), 0);
            }
        },
    );
    assert!(!core.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
    let (mut list, _) = session_lager(temp.path(), &home, &config);
    let listed = list.args(["session", "list"]).output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.starts_with("spare  "), "{listed}");
    assert!(!listed.contains("core"), "{listed}");
}

#[cfg(unix)]
#[test]
fn inventory_d_on_a_repository_row_reports_a_failed_close_and_keeps_the_removal() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    create_sessions(temp.path(), &home, &config, &[&core]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("destroy-fails"), "").unwrap();

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: ● core"]].concat(),
                b"d".to_vec(),
            ),
            (vec!["Delete · core", "[ ] Close session"], b"j \r".to_vec()),
            (
                vec![
                    "! Batch done · 1 succeeded · Close session failed:",
                    "pair: SUCCEEDED core",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert!(!core.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
}

/// org/jqk declared and checked out, GitHub allowing `delete`, and the fake `rex` beside the
/// fake `gh` with a session open for the checkout. Returns the fixture, the checkout, the
/// fake's state and the inventory command.
#[cfg(unix)]
fn github_session_fixture() -> (GhFixture, std::path::PathBuf, std::path::PathBuf, Command) {
    let fixture = GhFixture::new(&format!(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/jqk\"\n{SESSION_SECTION}",
    ));
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("jqk");
    let base = fixture.temp.path().to_path_buf();
    let (rex, rex_state) = support::install_fake_rex(&base.join("rex"));
    support::link_stub(&rex.join("rex"), &fixture.bin.join("rex")).unwrap();
    let with_rex = |mut command: Command| {
        command
            .env("REX_ARGS_LOG", rex_state.join("args.log"))
            .env("REX_STATE", &rex_state)
            .env(
                "REX_SERVER",
                format!("unix://{}", base.join("none.sock").display()),
            )
            .env("REX_RUNTIME_DIR", base.join("rex-runtime"));
        command
    };
    let created = with_rex(support::lager_with_path(
        &fixture.home,
        &fixture.config,
        Some(&fixture.bin),
    ))
    .args(["session", "create"])
    .arg(&checkout)
    .output()
    .unwrap();
    assert!(created.status.success(), "{created:?}");
    let command = with_rex(fixture.command());
    (fixture, checkout, rex_state, command)
}

/// Opens Delete everywhere… on jqk and ticks Close session; the name is typed next.
#[cfg(unix)]
fn github_close_steps() -> Vec<(Vec<&'static str>, Vec<u8>)> {
    vec![
        (
            vec!["NORMAL · 1 row", "absent: Scanning", "pair: ● jqk"],
            b"\x10everywhere\r".to_vec(),
        ),
        (
            vec![
                "Delete · jqk",
                "[x] GitHub",
                "[ ] Close session",
                "Type org/jqk to confirm",
            ],
            b"\x1b[B\x1b[B\x1b[B ".to_vec(),
        ),
    ]
}

#[cfg(unix)]
#[test]
fn inventory_github_delete_closes_the_checkouts_session_when_ticked() {
    let (_fixture, checkout, rex_state, mut command) = github_session_fixture();
    let mut steps = github_close_steps();
    steps.extend([
        (vec!["[x] Close session"], b"org/jqk\r".to_vec()),
        (
            vec![
                "org/jqk: deleted remote, removed, unregistered · Closed session jqk",
                "absent: Delete · jqk",
                "Delete · org/jqk",
                "3 / 3",
            ],
            b"\r".to_vec(),
        ),
        (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
    ]);

    run_inventory_pty_with_exit(&mut command, &steps, 32, 132, 0, |_| {});
    assert!(!checkout.exists());
    assert_eq!(rex_calls(&rex_state, "session.destroy"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_ctrl_c_during_a_github_delete_still_closes_the_ticked_session() {
    let (fixture, checkout, rex_state, mut command) = github_session_fixture();
    let hold = fixture.state.join("hold");
    fs::write(&hold, "").unwrap();
    let mut steps = github_close_steps();
    steps.extend([
        (vec!["[x] Close session"], b"org/jqk\r".to_vec()),
        (vec!["Deleting org/jqk on github.com…"], b"\x03".to_vec()),
        // The held delete keeps the exit waiting until the test releases it.
        (
            vec!["printed: lager: waiting for the delete of org/jqk to finish…"],
            Vec::new(),
        ),
    ]);

    let transcript = run_inventory_pty_with_exit(&mut command, &steps, 32, 132, 130, |action| {
        if action == 4 {
            fs::remove_file(&hold).unwrap();
        }
    });
    assert!(
        transcript.contains(
            "lager: github.com/org/jqk: deleted remote, removed, unregistered · Closed session jqk · completed changes remain"
        ),
        "{transcript}"
    );
    assert!(!checkout.exists());
    assert_eq!(rex_calls(&rex_state, "session.destroy"), 1);
}

/// A direct key refuses where the palette refuses the same action, with the same reason.
#[cfg(unix)]
#[test]
fn inventory_remove_unregister_key_on_a_worktree_row_refuses_like_the_palette() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(
        temp.path(),
        "[inventory.keys.normal]\nremove_unregister = [\"U\"]\n",
    );
    let draft = linked_worktree(&core, "draft", &["-b", "draft"]);

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"twq".to_vec()),
            (vec!["└ draft", "absent: Toggle display"], b"j".to_vec()),
            (vec!["selected: draft"], b"U".to_vec()),
            (
                vec![
                    "Remove + unregister unavailable: a worktree is removed in the Worktrees popup",
                    "absent: Delete ·",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(draft.join(".git").exists());
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_sees_a_session_created_after_the_inventory_started() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let draft = linked_worktree(&core, "draft", &["-b", "draft"]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            // `Enter session` shows once the first lookup has been answered.
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w".to_vec(),
            ),
            (
                vec!["pair: ● ~/repos/org/core.worktrees/draft"],
                b"jd".to_vec(),
            ),
            (
                vec!["Delete · draft", "[ ] Close session"],
                b"j \r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/draft · branch draft kept · Closed session core · Draft",
                    "RESULTS",
                    "✓ close session core · Draft",
                    "pair: Draft closed",
                ],
                b"\r".to_vec(),
            ),
            (vec!["WORKTREES · 1 row"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 0 {
                create_sessions(temp.path(), &home, &config, &[&draft]);
            }
        },
    );
    assert!(!draft.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_keeps_the_session_of_a_blocked_worktree_open() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let locked = linked_worktree(&core, "locked", &["-b", "locked"]);
    linked_worktree(&core, "plain", &["-b", "plain"]);
    create_sessions(temp.path(), &home, &config, &[&locked]);
    run_git(&core, &["worktree", "lock", locked.to_str().unwrap()]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w".to_vec(),
            ),
            (
                vec!["pair: ● ~/repos/org/core.worktrees/locked"],
                b"jd".to_vec(),
            ),
            (
                vec![
                    "Remove worktree / blocked",
                    "pair: session core",
                    "core · Locked · open",
                    "pair: blocked worktree",
                    "absent: Close session",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Worktrees / core", "absent: Remove worktree /"],
                b"jd".to_vec(),
            ),
            // A worktree without a session offers no session tick.
            (
                vec![
                    "Delete · plain",
                    "[x] Worktree",
                    "absent: Close session",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "Worktrees / core"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(locked.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 0);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_keeps_the_session_when_the_removal_is_refused_after_the_summary() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let hotfix = linked_worktree(&core, "hotfix", &["-b", "hotfix"]);
    create_sessions(temp.path(), &home, &config, &[&hotfix]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"wjd".to_vec(),
            ),
            (
                vec!["Delete · hotfix", "[ ] Close session"],
                b"j \r".to_vec(),
            ),
            (
                vec![
                    "the worktree changed after it was inspected; nothing removed · the session stays open",
                    "RESULTS",
                    "✗ remove ~/repos/org/core.worktrees/hotfix",
                    "· close session",
                    "not attempted",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "pair: ● ~/repos/org/core.worktrees/hotfix",
                    "pair: hotfix locked",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 1 {
                run_git(&core, &["worktree", "lock", hotfix.to_str().unwrap()]);
            }
        },
    );
    assert!(hotfix.is_dir());
    assert_eq!(rex_calls(&state, "session.destroy"), 0);
}

#[cfg(unix)]
const OPEN_PROBLEMS: &[u8] = b"p";

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_keeps_the_removal_when_the_close_fails() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let draft = linked_worktree(&core, "draft", &["-b", "draft"]);
    create_sessions(temp.path(), &home, &config, &[&draft]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("destroy-fails"), "").unwrap();

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"wjd".to_vec(),
            ),
            (
                vec!["Delete · draft", "[ ] Close session"],
                b"j \r".to_vec(),
            ),
            (
                vec![
                    "! Removed worktree ~/repos/org/core.worktrees/draft · branch draft kept · Close session failed:",
                    "RESULTS",
                    "✓ remove ~/repos/org/core.worktrees/draft  removed",
                    "✗ close session core · Draft",
                ],
                b"\r".to_vec(),
            ),
            (vec!["WORKTREES · 1 row · 1 problem"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 1 row · 1 problem", "absent: Worktrees /"],
                OPEN_PROBLEMS.to_vec(),
            ),
            (
                vec![
                    "Problems / 1",
                    "pair: session Close",
                    "Close session failed:",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Problems /"], b"q".to_vec()),
        ],
        32,
        132,
        1,
        |_| {},
    );
    assert!(!draft.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 1);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_removes_the_worktree_while_rex_is_unavailable_at_the_close() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), SESSION_SECTION);
    let draft = linked_worktree(&core, "draft", &["-b", "draft"]);
    create_sessions(temp.path(), &home, &config, &[&draft]);
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"wjd".to_vec(),
            ),
            (
                vec!["Delete · draft", "[ ] Close session"],
                b"j \r".to_vec(),
            ),
            (
                vec![
                    "Removed worktree ~/repos/org/core.worktrees/draft · branch draft kept · Close session unavailable: no Rex server is running",
                    "RESULTS",
                    "2 / 2",
                    "✓ close session core · Draft",
                    "pair: Draft Close",
                    "unavailable: no Rex server is running",
                    "absent: problem",
                ],
                b"\r".to_vec(),
            ),
            (vec!["WORKTREES · 1 row"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |action| {
            if action == 1 {
                fs::write(state.join("offline"), "").unwrap();
            }
        },
    );
    assert!(!draft.exists());
    assert_eq!(rex_calls(&state, "session.destroy"), 0);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_s_moves_focus_in_the_confirmation_once_the_session_key_gives_it_up() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(
        temp.path(),
        &format!(
            "{SESSION_SECTION}\n[inventory.keys.confirmation]\ndown = [\"s\"]\nsession = []\n"
        ),
    );
    let planned = core.parent().unwrap().join("core.worktrees/fix");
    let (mut command, state) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"wc".to_vec(),
            ),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            (
                vec![
                    "Add worktree / plan",
                    "[x] Open session",
                    "absent: s session",
                ],
                // `s` moves to Back; the tick stays.
                b"s".to_vec(),
            ),
            (vec!["[x] Open session"], b"\r".to_vec()),
            (
                vec!["Add worktree / core", "absent: / plan"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Add worktree cancelled · nothing changed"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
        0,
        |_| {},
    );
    assert!(!planned.exists());
    assert_eq!(rex_calls(&state, "do - --json"), 0);
}

#[cfg(unix)]
#[test]
fn inventory_worktree_popup_add_starts_no_second_open() {
    let temp = temp_dir();
    let (home, config, _) = worktree_fixture(temp.path(), SESSION_SECTION);
    let (mut command, state) = session_tui(temp.path(), &home, &config);
    fs::write(state.join("hold-create"), "").unwrap();

    let transcript = run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                [&POPUP_READY[..], &["pair: Enter session"]].concat(),
                b"w\r".to_vec(),
            ),
            (vec!["Opening session core…"], b"c".to_vec()),
            (vec!["Add worktree / core"], b"fix\r".to_vec()),
            (
                vec!["Add worktree / plan", "[x] Open session"],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "Created worktree ~/repos/org/core.worktrees/fix on new branch fix · Open session unavailable: a session is opening",
                ],
                Vec::new(),
            ),
        ],
        32,
        132,
        0,
        |action| {
            if action == 4 {
                fs::write(state.join("release"), "").unwrap();
            }
        },
    );
    assert!(
        after_restore(&transcript)
            .trim_end()
            .ends_with("Opened session core"),
        "{transcript:?}"
    );
    assert_eq!(rex_calls(&state, "do - --json"), 1);
}

/// A `git` that holds `status` until `release` exists.
#[cfg(unix)]
fn held_status_git(tools: &std::path::Path, release: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    let git = tools.join("git");
    fs::write(
        &git,
        format!(
            "#!/bin/sh\nif [ \"$3\" = status ]; then while [ ! -e {} ]; do /bin/sleep 0.02; done; fi\nexec {} \"$@\"\n",
            shell_word(release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&git).unwrap();
}

/// Runs the inventory until its scan has finished, so it keeps what it found for the next run.
#[cfg(unix)]
fn finished_launch(home: &std::path::Path, config: &std::path::Path, rows: &str) {
    run_inventory_pty_actions(
        support::lager(home, config).arg("tui"),
        &[(vec![rows, "Local + registrations"], b"q".to_vec())],
        32,
        132,
    );
}

#[cfg(unix)]
#[test]
fn inventory_second_launch_shows_the_checkouts_the_first_saw_while_the_scan_confirms() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    init_repo(
        &root.join("org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo_without_origin(&root.join("scratch/zephyr"));
    held_status_git(&tools, &release);
    finished_launch(&home, &config, "NORMAL · 2 rows");
    let cache = temp.path().join("lager-test-cache/inventory.json");
    assert!(fs::read_to_string(&cache).unwrap().contains("zephyr"));

    fs::remove_dir_all(root.join("scratch/zephyr")).unwrap();
    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local: cached · status: 2 pending",
                    "zephyr",
                ],
                b"/alpha".to_vec(),
            ),
            (vec!["SEARCH ·", "1 row"], b"\x1b".to_vec()),
            (vec!["NORMAL ·", "/ alpha"], b"i".to_vec()),
            (
                vec!["INSPECT", "pair: Origin git@github.com:org/alpha.git"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL ·", "absent: Inspect /"], b"\x7f".to_vec()),
            (
                vec!["NORMAL · 2 rows", "Local: cached", "zephyr"],
                Vec::new(),
            ),
            (
                vec!["NORMAL · 1 row", "Local + registrations", "absent: zephyr"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 5 {
                fs::write(&release, "").unwrap();
            }
        },
    );
    let cached = fs::read_to_string(&cache).unwrap();
    assert!(
        cached.contains("org/alpha") && !cached.contains("zephyr"),
        "{cached}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_the_cursor_keeps_its_row_while_the_scan_confirms_the_cache_and_worktrees_arrive() {
    let temp = temp_dir();
    let (home, config, core) = nested_fixture(temp.path(), "");
    tracked_repo(
        &core.parent().unwrap().join("zulu"),
        "git@github.com:org/zulu.git",
    );
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    held_status_git(&tools, &release);
    finished_launch(&home, &config, "NORMAL · 2 rows");

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec!["NORMAL · 2 rows", "Local: cached", "selected: core"],
                b"jtwq".to_vec(),
            ),
            (
                vec!["selected: zulu", "Worktrees loading…", "absent: └ hot"],
                Vec::new(),
            ),
            (
                vec![
                    "NORMAL · 2 rows · 2 worktrees",
                    "└ hot",
                    "Local + registrations",
                    "selected: zulu",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 1 {
                fs::write(&release, "").unwrap();
            }
        },
    );
}

#[cfg(unix)]
#[test]
fn ls_and_status_never_write_the_inventory_cache() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n",
    )
    .unwrap();
    init_repo(
        &home.join("repos/org/alpha"),
        "git@github.com:org/alpha.git",
        true,
    );
    init_repo_without_origin(&home.join("repos/scratch"));
    for command in ["ls", "status"] {
        let run = output(support::lager(&home, &config).arg(command));
        assert!(
            run.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    assert!(!temp.path().join("lager-test-cache/inventory.json").exists());
}

#[cfg(unix)]
#[test]
fn inventory_a_removal_leaves_the_removed_checkout_out_of_the_cache_before_the_rescan() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let root = home.join("repos");
    let config = temp.path().join("config.toml");
    let tools = temp.path().join("tools");
    let release = temp.path().join("release");
    let cache = temp.path().join("lager-test-cache/inventory.json");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    for name in ["alpha", "beta"] {
        tracked_repo(
            &root.join("org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }
    // The rescan after the removal cannot finish while `beta` is held.
    held_beta_status_git(&tools, &release);
    fs::write(&release, "").unwrap();

    run_inventory_pty_actions_with_hook(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local + registrations",
                    "selected: alpha",
                ],
                b"d".to_vec(),
            ),
            (vec!["Delete · alpha", "[x] Checkout"], b"\r".to_vec()),
            (
                vec!["Batch done · 1 succeeded", "Local: scanning"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["NORMAL · 1 row", "Local + registrations"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        |action| {
            if action == 0 {
                let saved = fs::read_to_string(&cache).unwrap();
                assert!(saved.contains("org/alpha"), "{saved}");
                fs::remove_file(&release).unwrap();
            }
            if action == 2 {
                let saved = fs::read_to_string(&cache).unwrap();
                assert!(
                    !saved.contains("org/alpha") && saved.contains("org/beta"),
                    "{saved}"
                );
                fs::write(&release, "").unwrap();
            }
        },
    );
    assert!(!root.join("org/alpha").exists());
}

/// A `git` that holds `status` of a checkout whose path ends in `beta` until `release` exists.
#[cfg(unix)]
fn held_beta_status_git(tools: &std::path::Path, release: &std::path::Path) {
    fs::create_dir_all(tools).unwrap();
    fs::write(
        tools.join("git"),
        format!(
            "#!/bin/sh\nif [ \"$3\" = status ]; then case \"$2\" in *beta) while [ ! -e {} ]; do /bin/sleep 0.02; done ;; esac; fi\nexec {} \"$@\"\n",
            shell_word(release),
            shell_word(&support::real_tool("git")),
        ),
    )
    .unwrap();
    support::make_stub(&tools.join("git")).unwrap();
}

/// Declared `alpha` and `beta` under the session sandbox; a first run that finishes its scan
/// keeps both in the cache. The sandbox's PATH holds a `git` that holds `beta` once `release`
/// is gone. Returns home, config, release and the sandbox's Rex state.
#[cfg(unix)]
fn cached_alpha_and_beta(
    temp: &std::path::Path,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let home = temp.join("home");
    let config = temp.join("config.toml");
    let release = temp.join("release");
    fs::write(
        &config,
        format!(
            "root = \"repos\"\n\n[[repositories]]\nurl = \"github.com/org/alpha\"\n\n[[repositories]]\nurl = \"github.com/org/beta\"\n{SESSION_SECTION}"
        ),
    )
    .unwrap();
    for name in ["alpha", "beta"] {
        tracked_repo(
            &home.join("repos/org").join(name),
            &format!("git@github.com:org/{name}.git"),
        );
    }
    let (mut command, state) = session_tui(temp, &home, &config);
    held_beta_status_git(&temp.join("rex/bin"), &release);
    fs::write(&release, "").unwrap();
    run_inventory_pty_actions(
        &mut command,
        &[(
            vec!["NORMAL · 2 rows", "Local + registrations"],
            b"q".to_vec(),
        )],
        32,
        132,
    );
    fs::remove_file(&release).unwrap();
    let cache = temp.join("lager-test-cache/inventory.json");
    assert!(fs::read_to_string(cache).unwrap().contains("org/alpha"));
    (home, config, release, state)
}

#[cfg(unix)]
#[test]
fn inventory_actions_on_a_cached_checkout_deleted_between_runs_observe_it_first() {
    let temp = temp_dir();
    let (home, config, release, state) = cached_alpha_and_beta(temp.path());
    let alpha = home.join("repos/org/alpha");
    fs::remove_dir_all(&alpha).unwrap();
    let declared = fs::read_to_string(&config).unwrap();
    let (mut command, _) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_with_exit(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "Local: cached", "selected: alpha"],
                b"d".to_vec(),
            ),
            (
                vec!["Delete unavailable: changes are not observed yet"],
                b"\r".to_vec(),
            ),
            (
                vec!["Open session unavailable: not a Git checkout"],
                b"w".to_vec(),
            ),
            (
                vec!["Worktrees unavailable: not a Git checkout"],
                b"R".to_vec(),
            ),
            (
                vec![
                    "Batch / Unregister",
                    "pair: BLOCKED alpha",
                    "stale: checkout is gone or unreadable",
                    "Local: cached",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], Vec::new()),
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local + registrations",
                    "selected: alpha",
                    "missing",
                ],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
        1,
        |action| {
            if action == 5 {
                fs::write(&release, "").unwrap();
            }
        },
    );
    assert!(!alpha.exists());
    assert_eq!(fs::read_to_string(&config).unwrap(), declared);
    assert_eq!(rex_calls(&state, "do - --json"), 0);
    let cached = fs::read_to_string(temp.path().join("lager-test-cache/inventory.json")).unwrap();
    assert!(
        !cached.contains("org/alpha") && cached.contains("org/beta"),
        "{cached}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_removal_of_a_cached_checkout_dirtied_between_runs_lists_the_observed_loss() {
    let temp = temp_dir();
    let (home, config, release, _) = cached_alpha_and_beta(temp.path());
    let alpha = home.join("repos/org/alpha");
    fs::write(alpha.join("notes"), "untracked\n").unwrap();
    let (mut command, _) = session_tui(temp.path(), &home, &config);

    run_inventory_pty_actions_with_hook(
        &mut command,
        &[
            (
                vec!["NORMAL · 2 rows", "Local: cached", "selected: alpha"],
                Vec::new(),
            ),
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local + registrations",
                    "selected: alpha",
                ],
                b"d".to_vec(),
            ),
            (
                vec![
                    "Delete · alpha",
                    "LOSSES",
                    "~/repos/org/alpha",
                    "  - untracked files",
                ],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
        |action| {
            if action == 0 {
                fs::write(&release, "").unwrap();
            }
        },
    );
    assert!(alpha.join("notes").exists());
}

#[cfg(unix)]
#[test]
fn inventory_kept_catalogs_show_at_once_on_a_remote_launch_and_never_fetch_with_remote_off() {
    let fixture = RemoteFixture::new();
    let cache = fixture
        .config
        .parent()
        .unwrap()
        .join("lager-test-cache/inventory.json");
    run_inventory_pty_actions(
        &mut fixture.command(&["tui", "--remote"]),
        &[(
            [&REMOTE_READY[..], &["Local: ready"][..]].concat(),
            b"q".to_vec(),
        )],
        32,
        132,
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (2, 2)
    );

    // Remote off: the kept catalogs add no rows and nothing is fetched.
    run_inventory_pty_actions(
        &mut fixture.command(&["tui"]),
        &[
            (
                vec![
                    "NORMAL · 2 rows",
                    "Local + registrations · remote off",
                    "absent: cached, fetched",
                ],
                b"t".to_vec(),
            ),
            (vec!["r [ ] Remotes"], b"\x1b".to_vec()),
            (
                vec!["NORMAL · 2 rows", "absent: Toggle display"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (2, 2)
    );

    // A fetch of an earlier day reads as its date. Noon UTC keeps the day in most time zones.
    let mut saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cache).unwrap()).unwrap();
    saved["catalogs"]["bitbucket.org"]["fetched"]["secs_since_epoch"] = 1_767_355_200.into();
    fs::write(&cache, saved.to_string()).unwrap();
    fixture.hold_gh();
    fixture.bitbucket.hold();
    run_inventory_pty_actions_with_hook(
        &mut fixture.command(&["tui", "--remote"]),
        &[
            (
                vec![
                    "NORMAL · 6 rows",
                    "bitbucket.org: refreshing, 1 cached, fetched 2026-01-0",
                ],
                Vec::new(),
            ),
            (
                vec![
                    "NORMAL · 6 rows",
                    "bitbucket.org: ready, 1 candidate",
                    "github.com: ready",
                ],
                b"q".to_vec(),
            ),
        ],
        24,
        80,
        |action| {
            if action == 0 {
                fixture.release_gh();
                fixture.bitbucket.open_from(0);
            }
        },
    );
    assert_eq!(
        (fixture.gh_requests(), fixture.bitbucket.requests()),
        (4, 4)
    );
}

/// A `draft` checkout with a modified tracked file and an untracked one, and a lazygit that
/// runs `script` there after logging the directory it was started in.
#[cfg(unix)]
fn lazygit_question_fixture(
    temp: &std::path::Path,
    script: &str,
) -> (
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let home = temp.join("home");
    let config = temp.join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let draft = home.join("repos/org/draft");
    tracked_repo(&draft, "git@github.com:org/draft.git");
    fs::write(draft.join("README"), "modified\n").unwrap();
    fs::write(draft.join("notes"), "untracked\n").unwrap();
    let tools = temp.join("tools");
    let log = temp.join("lazygit.log");
    desktop_stubs(
        &tools,
        &["lazygit"],
        &format!("pwd -P >> {}\n{script}", shell_word(&log)),
    );
    (home, config, draft, tools, log)
}

#[cfg(unix)]
#[test]
fn inventory_d_question_opens_lazygit_and_returns_to_the_ticks_when_nothing_is_lost() {
    let temp = temp_dir();
    let (home, config, draft, tools, log) =
        lazygit_question_fixture(temp.path(), "git checkout -q -- README\ngit clean -fq");

    let started_in = format!("{}\n", fs::canonicalize(&draft).unwrap().display());
    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec!["Delete · draft", "[x] Checkout", "LOSSES"],
                b"\r".to_vec(),
            ),
            // The selection starts on lazygit; y stays below it.
            (
                vec![
                    "loses local work",
                    "pair: g Open",
                    "pair: y Delete",
                    "absent: lazygit not found",
                ],
                b"g".to_vec(),
            ),
            (
                vec![
                    "Checked again after lazygit · no local losses left",
                    "Delete · draft",
                    "[x] Checkout",
                    "absent: loses local work",
                    "absent: LOSSES",
                    "Space tick · Enter delete · Esc cancel",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Batch / Remove only", "pair: SUCCEEDED draft"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL", "absent: Batch /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), started_in);
    assert!(!draft.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_question_asks_again_with_the_new_list_when_lazygit_leaves_losses() {
    let temp = temp_dir();
    let (home, config, draft, tools, _) = lazygit_question_fixture(
        temp.path(),
        "git checkout -q -- README\ngit clean -fq\nprintf 'new\\n' > extra",
    );

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (
                vec![
                    "Delete · draft",
                    "  - unstaged changes",
                    "  - untracked files",
                ],
                b"\r".to_vec(),
            ),
            (vec!["loses local work", "pair: g Open"], b"g".to_vec()),
            // Nothing the first question showed carries over: the new list is a new question.
            (
                vec![
                    "Checked again after lazygit",
                    "loses local work",
                    "  - untracked files",
                    "absent: unstaged changes",
                    "pair: g Open",
                    "pair: y Delete",
                ],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Checkout", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(draft.join("extra").exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_question_does_not_claim_the_work_is_gone_when_lazygit_leaves_a_blocked_checkout() {
    let temp = temp_dir();
    let (home, config, draft, tools, _) = lazygit_question_fixture(
        temp.path(),
        "git checkout -q -- README\ngit clean -fq\ngit worktree add -q --detach ../draft.linked",
    );

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (vec!["Delete · draft", "[x] Checkout"], b"\r".to_vec()),
            (vec!["loses local work", "pair: g Open"], b"g".to_vec()),
            (
                vec![
                    "Checked again after lazygit",
                    "[x] Checkout",
                    "BLOCKED",
                    "absent: no local losses left",
                    "absent: loses local work",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Delete unavailable:", "absent: Batch /"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(draft.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_question_dims_the_lazygit_line_without_lazygit_and_deletes_nothing() {
    let temp = temp_dir();
    let home = temp.path().join("home");
    let config = temp.path().join("config.toml");
    fs::write(&config, "root = \"repos\"\n").unwrap();
    let draft = home.join("repos/org/draft");
    tracked_repo(&draft, "git@github.com:org/draft.git");
    fs::write(draft.join("notes"), "untracked\n").unwrap();

    run_inventory_pty_actions(
        support::lager(&home, &config).arg("tui"),
        &[
            (vec!["NORMAL · 1 row", "absent: Scanning"], b"d".to_vec()),
            (vec!["Delete · draft", "[x] Checkout"], b"\r".to_vec()),
            (
                vec![
                    "loses local work",
                    "pair: g Open",
                    "lazygit not found on PATH",
                    "pair: y Delete",
                ],
                b"\r".to_vec(),
            ),
            // Enter and g on the dimmed line change nothing.
            (
                vec!["lazygit not found on PATH", "absent: Batch /"],
                b"g".to_vec(),
            ),
            (
                vec!["loses local work", "absent: Batch /"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["[x] Checkout", "absent: loses local work"],
                b"\x1b".to_vec(),
            ),
            (
                vec!["Delete cancelled · nothing changed", "absent: Delete ·"],
                b"q".to_vec(),
            ),
        ],
        32,
        132,
    );
    assert!(draft.join("notes").exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_github_question_returns_to_the_name_field_after_lazygit_cleans_the_checkout() {
    let fixture = GhFixture::new(
        "[providers.\"github.com\"]\npreset = \"github\"\nremote_actions = [\"delete\"]\n\n\
         [[repositories]]\nurl = \"github.com/org/demo\"\n",
    );
    fs::write(fixture.state.join("scopes"), "repo, delete_repo").unwrap();
    let checkout = fixture.checkout("demo");
    fs::write(checkout.join("notes"), "untracked\n").unwrap();
    desktop_stubs(&fixture.bin, &["lazygit"], "git clean -fq");

    run_inventory_pty_actions(
        &mut fixture.command(),
        &[
            (
                vec!["NORMAL · 1 row", "absent: Scanning", "selected: demo"],
                b"d".to_vec(),
            ),
            (vec!["[ ] GitHub", "LOSSES"], b"jj ".to_vec()),
            (
                vec!["[x] GitHub", "Type org/demo to confirm"],
                b"org/demo\r".to_vec(),
            ),
            (
                vec![
                    "loses local work",
                    "org/demo on GitHub, permanently",
                    "  - untracked files",
                    "pair: g Open",
                ],
                b"g".to_vec(),
            ),
            // The typed name stays; GitHub is the only loss left, and the name confirms it.
            (
                vec![
                    "Checked again after lazygit · no local losses left",
                    "[x] GitHub",
                    "Type org/demo to confirm",
                    "org/demo on GitHub, permanently",
                    "absent: untracked files",
                    "absent: loses local work",
                ],
                b"\r".to_vec(),
            ),
            (
                vec![
                    "org/demo: deleted remote, removed, unregistered",
                    "RESULTS ·",
                ],
                b"\r".to_vec(),
            ),
            (vec!["NORMAL", "absent: Delete ·"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(
        fixture
            .calls()
            .contains(&"github.com repo delete org/demo --yes".to_owned())
    );
    assert!(!checkout.exists());
}

#[cfg(unix)]
#[test]
fn inventory_d_worktree_question_closes_the_popup_when_lazygit_removes_the_worktree() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    let draft = dirty_worktree(&core);
    let tools = temp.path().join("tools");
    desktop_stubs(
        &tools,
        &["lazygit"],
        &format!(
            "wt=$(pwd -P)\ncd /\ngit -C {} worktree remove --force \"$wt\"",
            shell_word(&core)
        ),
    );

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"w".to_vec()),
            (
                vec!["pair: ~/repos/org/core.worktrees/draft draft"],
                b"jd".to_vec(),
            ),
            (LOSS_CONFIRMATION.to_vec(), b"\r".to_vec()),
            (vec!["loses local work", "pair: g Open"], b"g".to_vec()),
            (
                vec!["Delete unavailable: path is absent", "absent: Delete ·"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert!(!draft.exists());
}

#[cfg(unix)]
#[test]
fn inventory_branch_question_returns_to_the_branch_popup_when_lazygit_merges_the_branch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    commit_on_branch(&core, "spike", "spike: first sketch");
    let tools = temp.path().join("tools");
    desktop_stubs(&tools, &["lazygit"], "git merge -q --ff-only spike");

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (vec!["Delete branch · core", "NOT MERGED"], b"\r".to_vec()),
            (
                vec!["loses local work", "spike: first sketch", "pair: g Open"],
                b"g".to_vec(),
            ),
            (
                vec![
                    "Checked again after lazygit · no local losses left",
                    "Delete branch · core",
                    "absent: NOT MERGED",
                    "absent: loses local work",
                ],
                b"\r".to_vec(),
            ),
            (
                vec!["Deleted branch spike", "✓ delete spike  deleted"],
                b"\r".to_vec(),
            ),
            (vec!["[Local]", "absent: Delete branch"], b"\x1b".to_vec()),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
    assert_eq!(git_stdout(&core, &["branch", "--list", "spike"]), "");
    assert_eq!(
        git_stdout(&core, &["log", "-1", "--format=%s", "main"]),
        "spike: first sketch"
    );
}

#[cfg(unix)]
#[test]
fn inventory_branch_question_closes_the_popup_when_lazygit_deletes_the_branch() {
    let temp = temp_dir();
    let (home, config, core) = worktree_fixture(temp.path(), "");
    run_git(&core, &["branch", "spike"]);
    commit_on_branch(&core, "spike", "spike: first sketch");
    let tools = temp.path().join("tools");
    desktop_stubs(&tools, &["lazygit"], "git branch -q -D spike");

    run_inventory_pty_actions(
        support::lager_with_path(&home, &config, Some(&tools)).arg("tui"),
        &[
            (POPUP_READY.to_vec(), b"b".to_vec()),
            (vec!["[Local]", "spike"], b"/spike\rd".to_vec()),
            (vec!["Delete branch · core", "NOT MERGED"], b"\r".to_vec()),
            (vec!["loses local work", "pair: g Open"], b"g".to_vec()),
            (
                vec!["Delete unavailable: spike is gone", "absent: Delete branch"],
                b"\x1b".to_vec(),
            ),
            (vec!["NORMAL · 1 row", "absent: Worktrees /"], b"q".to_vec()),
        ],
        32,
        132,
    );
}
