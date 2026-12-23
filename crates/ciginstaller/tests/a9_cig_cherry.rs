// SPDX-FileCopyrightText: 2026 Jay Taylor (https://github.com/otmof-ops/cig-installer)
// SPDX-License-Identifier: FSL-1.1-ALv2
//! `cig-cherry` comes with cig (#79): it installs with a carton, moves with its cig in one
//! transaction, is left out where it is not made, and its shim serves cig as cig starts it.

mod common;

use std::process::Output;

use cigi_testkit::{host_target, Fixture};
#[cfg(unix)]
use common::out;
use common::{cigi, fixture, ok, text};

/// 0.1.0: cig 1.20.0 with the cig-cherry built for it; 0.1.1: cig 1.21.0 with its own.
#[cfg(unix)]
fn pairs(fx: &mut Fixture) {
    fx.product("cig-cherry", "0.5.0").cherry_for("1.20.0");
    fx.product("cig-cherry", "0.6.0").cherry_for("1.21.0");
    fx.carton(
        "0.1.0",
        &[
            ("cig", "1.20.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.5.0"),
        ],
    );
    fx.carton(
        "0.1.1",
        &[
            ("cig", "1.21.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.6.0"),
        ],
    );
    fx.publish("stable");
}

fn state(fx: &Fixture) -> serde_json::Value {
    let text = std::fs::read_to_string(fx.cigscript().join("installer/state.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Does a carton's record say it lost a tool? The field is written only when it is true.
fn partial(record: &serde_json::Value) -> bool {
    record
        .get("partial")
        .and_then(|p| p.as_bool())
        .unwrap_or(false)
}

/// `(cig, the cig its cig-cherry is built for)`, as the two shims answer in the project.
#[cfg(unix)]
fn pair(fx: &Fixture) -> (String, String) {
    let cig = out(&fx.run_shim("cig", &fx.project, &["--version"]));
    let cherry = out(&fx.run_shim("cig-cherry", &fx.project, &["--versions"]));
    let built_for = cherry
        .lines()
        .find_map(|l| l.strip_prefix("cigscript "))
        .unwrap_or_else(|| panic!("no cigscript line in {cherry:?}"))
        .to_string();
    (cig, built_for)
}

fn shim(fx: &Fixture, name: &str) -> std::path::PathBuf {
    fx.cigscript()
        .join("bin")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn refused_1815(o: &Output) {
    assert_eq!(o.status.code(), Some(2), "{}", text(o));
    assert!(text(o).contains("E1815"), "{}", text(o));
}

/// A carton with cig-cherry installs whole where it is made: the shim is placed, `check` is
/// content, and the pack for people who build nothing brings it too.
#[cfg(unix)]
#[test]
fn a9_a_carton_brings_cig_cherry() {
    let mut fx = fixture();
    pairs(&mut fx);
    let o = cigi(&fx, &["install", "carton", "--carton", "0.1.0"]);
    ok(&o);
    assert!(text(&o).contains("cig-cherry 0.5.0"), "{}", text(&o));
    assert!(!text(&o).contains("left out"), "{}", text(&o));
    assert!(shim(&fx, "cig-cherry").is_file());
    assert_eq!(pair(&fx), ("cig 1.20.0".to_string(), "1.20.0".to_string()));
    assert_eq!(
        state(&fx)["cartons"]["0.1.0"]["tools"]["cig-cherry"],
        "0.5.0"
    );
    assert!(!partial(&state(&fx)["cartons"]["0.1.0"]));
    let o = cigi(&fx, &["check"]);
    ok(&o);
    assert!(!text(&o).contains("cig-cherry"), "{}", text(&o));
    let o = cigi(&fx, &["which", "cig-cherry"]);
    ok(&o);
    assert!(text(&o).contains("0.5.0"), "{}", text(&o));

    // pack dev, on a machine with nothing on it
    let mut fx = fixture();
    pairs(&mut fx);
    let o = cigi(&fx, &["install", "pack", "dev", "--carton", "0.1.0"]);
    ok(&o);
    assert!(shim(&fx, "cig-cherry").is_file(), "{}", text(&o));
}

/// A product that is not made for this machine (its `targets` do not name it) is left out of
/// a carton and of a pack, with one line that says so: no shim, a record that is whole, a
/// `check` with nothing to say, and an update that leaves it out too. Asked for by its own
/// name it is the refusal E1815. `cig-cherry` on a Mac and `cigar` on 32-bit ARM are this case.
#[test]
fn a9_a_product_not_made_for_this_machine_is_left_out() {
    for (tool, old, new) in [
        ("cig-cherry", "0.5.0", "0.6.0"),
        ("cigar", "0.1.0", "0.2.0"),
    ] {
        let mut fx = fixture();
        fx.targets(tool, &["plan9-mips"], "plan9-mips");
        fx.carton(
            "0.1.0",
            &[("cig", "1.20.0"), ("cigo", "1.17.0"), (tool, old)],
        );
        fx.carton(
            "0.1.1",
            &[("cig", "1.21.0"), ("cigo", "1.17.0"), (tool, new)],
        );
        fx.publish("stable");
        let line = format!(
            "{tool} is not made for {}, so it is left out",
            host_target()
        );

        let o = cigi(&fx, &["install", "carton", "--carton", "0.1.0"]);
        ok(&o);
        assert_eq!(text(&o).matches(&line).count(), 1, "{}", text(&o));
        assert!(!shim(&fx, tool).exists(), "{tool}: a shim was placed");
        assert!(!fx.cigscript().join("toolchains").join(tool).exists());
        let rec = &state(&fx)["cartons"]["0.1.0"];
        assert!(rec["tools"].get(tool).is_none(), "{rec}");
        assert!(!partial(rec), "{rec}");
        assert_eq!(rec["tools"]["cig"], "1.20.0");

        // the state on disk: nothing is missing as far as any later command can tell
        let o = cigi(&fx, &["check"]);
        ok(&o);
        assert!(!text(&o).contains(tool), "{}", text(&o));
        let o = cigi(&fx, &["check", "--carton", "0.1.0"]);
        ok(&o);
        assert!(!text(&o).contains("E1815"), "{}", text(&o));
        let o = cigi(&fx, &["status"]);
        ok(&o);
        assert!(!text(&o).contains("lost a tool"), "{}", text(&o));
        let o = cigi(&fx, &["carton", "show", "0.1.0"]);
        ok(&o);
        assert!(
            text(&o).contains("left out on this machine"),
            "{}",
            text(&o)
        );
        // installing it again says the same and changes nothing
        let o = cigi(&fx, &["install", "carton", "--carton", "0.1.0"]);
        ok(&o);
        assert!(text(&o).contains("already installed"), "{}", text(&o));
        assert_eq!(text(&o).matches(&line).count(), 1, "{}", text(&o));

        // by its own name it is refused, and nothing changes
        refused_1815(&cigi(&fx, &["install", "stick", tool]));
        refused_1815(&cigi(&fx, &["install", "pack", "--pick", tool]));
        assert!(!shim(&fx, tool).exists());

        // the update takes the rest of the next carton and says the same line once
        let o = cigi(&fx, &["update", "--no-trial"]);
        ok(&o);
        assert_eq!(text(&o).matches(&line).count(), 1, "{}", text(&o));
        assert_eq!(state(&fx)["machine_carton"], "0.1.1");
        assert!(state(&fx)["cartons"]["0.1.1"]["tools"].get(tool).is_none());
        assert!(!shim(&fx, tool).exists());
        ok(&cigi(&fx, &["check"]));
        // and back: the previous carton never had it here either
        ok(&cigi(&fx, &["rollback"]));
        assert_eq!(state(&fx)["machine_carton"], "0.1.0");
        ok(&cigi(&fx, &["check"]));
    }
}

/// A pack leaves the product out as a carton does.
#[test]
fn a9_a_pack_leaves_out_what_is_not_made_here() {
    let mut fx = fixture();
    fx.targets("cig-cherry", &["plan9-mips"], "plan9-mips");
    fx.carton(
        "0.1.0",
        &[
            ("cig", "1.20.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.5.0"),
        ],
    );
    fx.publish("stable");
    let o = cigi(&fx, &["install", "pack", "dev", "--carton", "0.1.0"]);
    ok(&o);
    let line = format!(
        "cig-cherry is not made for {}, so it is left out",
        host_target()
    );
    assert_eq!(text(&o).matches(&line).count(), 1, "{}", text(&o));
    assert!(shim(&fx, "cig").is_file());
    assert!(!shim(&fx, "cig-cherry").exists());
}

/// A target the product does declare, with no build in the manifest, is a release that lost a
/// file: E1815 for the whole carton, on install, on update and in a bundle, and nothing is
/// written.
#[test]
fn a9_a_declared_target_without_a_build_is_refused() {
    let mut fx = fixture();
    let host = host_target();
    fx.carton("0.1.0", &[("cig", "1.20.0"), ("cigo", "1.17.0")]);
    fx.publish("stable");
    ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
    fx.targets("cig-cherry", &[&host, "plan9-mips"], "plan9-mips");
    fx.carton(
        "0.1.1",
        &[
            ("cig", "1.21.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.6.0"),
        ],
    );
    fx.publish("stable");

    let o = cigi(&fx, &["install", "carton", "--carton", "0.1.1"]);
    refused_1815(&o);
    assert!(
        text(&o).contains(&format!("no build of cig-cherry 0.6.0 for {host}")),
        "{}",
        text(&o)
    );
    refused_1815(&cigi(&fx, &["update", "--no-trial"]));
    assert_eq!(state(&fx)["machine_carton"], "0.1.0");
    assert!(state(&fx)["cartons"].get("0.1.1").is_none());
    assert!(!fx.cigscript().join("toolchains/cig/1.21.0").exists());
    let tar = fx.tmp.path().join("b.tar");
    let o = cigi(
        &fx,
        &[
            "bundle",
            "--carton",
            "0.1.1",
            "--out",
            &tar.to_string_lossy(),
        ],
    );
    refused_1815(&o);
    assert!(!tar.exists());
}

/// A bundle for a machine the product is not made for leaves it out and says so; the bundle is
/// written with the rest.
#[test]
fn a9_a_bundle_leaves_out_what_its_target_does_not_get() {
    let mut fx = fixture();
    fx.targets("cig-cherry", &["plan9-mips"], "plan9-mips");
    fx.carton(
        "0.1.0",
        &[
            ("cig", "1.20.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.5.0"),
        ],
    );
    fx.publish("stable");
    let tar = fx.tmp.path().join("b.tar");
    let o = cigi(
        &fx,
        &[
            "bundle",
            "--carton",
            "0.1.0",
            "--out",
            &tar.to_string_lossy(),
        ],
    );
    ok(&o);
    assert!(
        text(&o).contains(&format!(
            "cig-cherry is not made for {}, so it is left out",
            host_target()
        )),
        "{}",
        text(&o)
    );
    assert!(tar.is_file());
}

/// An update of cig that brings another cig-cherry moves both in one transaction, and a
/// rollback takes both back.
#[cfg(unix)]
#[test]
fn a9_update_and_rollback_move_cig_and_cig_cherry_together() {
    let mut fx = fixture();
    pairs(&mut fx);
    ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
    assert_eq!(pair(&fx), ("cig 1.20.0".to_string(), "1.20.0".to_string()));
    let before = state(&fx)["history"].as_array().unwrap().len();

    let o = cigi(&fx, &["update", "--no-trial"]);
    ok(&o);
    assert!(
        text(&o).contains("cig-cherry 0.5.0 -> 0.6.0"),
        "{}",
        text(&o)
    );
    assert_eq!(pair(&fx), ("cig 1.21.0".to_string(), "1.21.0".to_string()));
    let st = state(&fx);
    let history = st["history"].as_array().unwrap();
    assert_eq!(history.len(), before + 1, "one transaction: {history:?}");
    assert_eq!(history.last().unwrap()["what"], "update");
    assert_eq!(st["cartons"]["0.1.1"]["tools"]["cig"], "1.21.0");
    assert_eq!(st["cartons"]["0.1.1"]["tools"]["cig-cherry"], "0.6.0");

    ok(&cigi(&fx, &["rollback"]));
    assert_eq!(pair(&fx), ("cig 1.20.0".to_string(), "1.20.0".to_string()));
    assert_eq!(state(&fx)["machine_carton"], "0.1.0");
    assert!(!fx.cigscript().join("toolchains/cig-cherry/0.6.0").exists());
    assert!(!fx.cigscript().join("toolchains/cig/1.21.0").exists());
}

/// `update` killed at every fault point: after the next command recovers, cig and cig-cherry
/// are both the old carton's or both the new one's, never one of each.
#[cfg(unix)]
#[test]
fn a9_update_killed_at_any_point_leaves_one_whole_pair() {
    let phases = [
        "mkdir", "store", "link", "move", "write", "block", "flip", "flipped", "commit",
    ];
    let (mut crashes, mut pre, mut post) = (0, 0, 0);
    for phase in phases {
        for n in 1..60 {
            let mut fx = fixture();
            pairs(&mut fx);
            ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
            let o = fx
                .cigi()
                .env("CIGI_ALLOW_SINGLE_SOURCE", "true")
                .env("CIGI_FAULT", format!("{phase}:{n}"))
                .args(["--yes", "update", "--no-trial"])
                .output()
                .unwrap();
            if o.status.code().is_some() {
                break;
            }
            crashes += 1;
            ok(&cigi(&fx, &["update", "--dry-run"]));
            let machine = state(&fx)["machine_carton"].as_str().unwrap().to_string();
            let (cig, built_for) = pair(&fx);
            match machine.as_str() {
                "0.1.0" => {
                    pre += 1;
                    assert_eq!(
                        (cig.as_str(), built_for.as_str()),
                        ("cig 1.20.0", "1.20.0"),
                        "{phase}:{n}"
                    );
                }
                "0.1.1" => {
                    post += 1;
                    assert_eq!(
                        (cig.as_str(), built_for.as_str()),
                        ("cig 1.21.0", "1.21.0"),
                        "{phase}:{n}"
                    );
                }
                other => panic!("{phase}:{n}: machine carton {other}"),
            }
        }
    }
    assert!(crashes >= 10, "only {crashes} fault points reached");
    assert!(pre > 0 && post > 0, "pre {pre}, post {post}");
}

/// What cig does to start its compiler: `<home>/bin/cig-cherry` by its path, an empty
/// environment, the script's folder as the working directory, a module of megabytes on standard
/// input, binary on standard output.
#[cfg(unix)]
fn as_cig_starts_it(
    fx: &Fixture,
    cwd: &std::path::Path,
    args: &[&str],
    input: &[u8],
) -> (Output, u32) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(shim(fx, "cig-cherry"))
        .env_clear()
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the shim");
    let pid = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let bytes = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    });
    let o = child.wait_with_output().expect("wait for the shim");
    writer.join().unwrap();
    (o, pid)
}

/// The shim as cig uses it: it finds its home from its own place, adds no byte to either
/// stream, starts nothing but the build (the build runs as the very process cig started),
/// passes the exit status and a signal's end on, and resolves the carton `cig` resolves in the
/// same folder.
#[cfg(unix)]
#[test]
fn a9_the_shim_serves_cig_with_an_empty_environment() {
    use std::os::unix::process::ExitStatusExt;
    let mut fx = fixture();
    // each fake says which process it is, on standard error
    fx.product("cig-cherry", "0.5.0")
        .shell("if [ \"$1\" = \"bodies\" ]; then echo \"pid $$\" >&2; fi")
        .cherry_for("1.20.0");
    fx.product("cig-cherry", "0.6.0")
        .shell("if [ \"$1\" = \"bodies\" ]; then echo \"pid $$\" >&2; fi")
        .cherry_for("1.21.0");
    fx.carton(
        "0.1.0",
        &[
            ("cig", "1.20.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.5.0"),
        ],
    );
    fx.carton(
        "0.1.1",
        &[
            ("cig", "1.21.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.6.0"),
        ],
    );
    fx.publish("stable");
    ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
    ok(&cigi(&fx, &["update", "--no-trial"]));

    // a module of 3 MB holding every byte value, so a stream opened as text would show
    let module: Vec<u8> = (0..3 * 1024 * 1024u32)
        .map(|i| (i * 31 + i / 251) as u8)
        .collect();
    let (o, pid) = as_cig_starts_it(&fx, &fx.project, &["bodies"], &module);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        o.stdout == module,
        "standard output is not the build's bytes ({} of {})",
        o.stdout.len(),
        module.len()
    );
    // nothing of the shim's own on standard error, and the build is the process that was started
    assert_eq!(
        String::from_utf8_lossy(&o.stderr).trim(),
        format!("pid {pid}")
    );

    // the exit status and a signal's end are the build's own
    let (o, _) = as_cig_starts_it(&fx, &fx.project, &["bodies", "--exit", "3"], b"m");
    assert_eq!(o.status.code(), Some(3));
    assert_eq!(o.stdout, b"m");
    let (o, _) = as_cig_starts_it(&fx, &fx.project, &["bodies", "--signal", "TERM"], b"m");
    assert_eq!(o.status.signal(), Some(15), "{:?}", o.status);

    // the carton is the one `cig` resolves in the same folder, with the same empty environment:
    // the machine's carton in a plain folder, the pinned one in a folder that pins
    let pinned = fx.tmp.path().join("pinned");
    std::fs::create_dir_all(&pinned).unwrap();
    std::fs::write(pinned.join(".cig-carton"), "0.1.0\n").unwrap();
    for (dir, cig, built_for) in [
        (fx.project.clone(), "cig 1.21.0", "cigscript 1.21.0"),
        (pinned, "cig 1.20.0", "cigscript 1.20.0"),
    ] {
        let o = std::process::Command::new(shim(&fx, "cig"))
            .env_clear()
            .current_dir(&dir)
            .arg("--version")
            .output()
            .unwrap();
        assert_eq!(out(&o), cig, "{}", text(&o));
        let (o, _) = as_cig_starts_it(&fx, &dir, &["--versions"], b"");
        assert!(
            out(&o).lines().any(|l| l == built_for),
            "{}: {}",
            dir.display(),
            text(&o)
        );
        assert!(o.stderr.is_empty(), "{}", text(&o));
    }
}

/// `doctor --tools` asks cig-cherry which cig it was built for and names a pair that does not
/// match, with both versions and what mends it; a pair that matches gets its heading and
/// nothing more.
#[cfg(unix)]
#[test]
fn a9_doctor_names_a_cig_cherry_that_does_not_match_its_cig() {
    let mut fx = fixture();
    pairs(&mut fx);
    ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
    let o = cigi(&fx, &["doctor", "--tools"]);
    let t = text(&o);
    assert!(t.contains("cig-cherry 0.5.0: its own checks"), "{t}");
    assert!(!t.contains("built for"), "{t}");
    assert!(
        !t.contains("this cig-cherry build has no self-check"),
        "{t}"
    );

    // a build that says it is for another cig than the one beside it
    let mut fx = fixture();
    fx.product("cig-cherry", "0.6.0").shell(
        "if [ \"$1\" = \"--versions\" ]; then echo 'cig-cherry 0.6.0'; echo 'cigscript 1.21.0'; exit 0; fi",
    );
    fx.carton(
        "0.1.0",
        &[
            ("cig", "1.20.0"),
            ("cigo", "1.17.0"),
            ("cig-cherry", "0.6.0"),
        ],
    );
    fx.publish("stable");
    ok(&cigi(&fx, &["install", "carton", "--carton", "0.1.0"]));
    let o = cigi(&fx, &["doctor", "--tools"]);
    let t = text(&o);
    assert!(
        t.contains("cig-cherry 0.6.0 is built for cig 1.21.0, and the cig here is 1.20.0"),
        "{t}"
    );
    assert!(t.contains("ciginstaller update"), "{t}");
    assert_ne!(o.status.code(), Some(0), "{t}");
}
