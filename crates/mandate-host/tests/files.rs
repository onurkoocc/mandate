//! The gate of files on a real disk.
#![cfg(not(target_family = "wasm"))]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;

use common::Folder;
use mandate_host::files::{Found, Limits, OutputFolder, Store, Unwritten};
use mandate_lang::canonical::raw_digest;

fn store(folder: &Folder) -> Store {
    Store::open(&folder.path().join("store")).unwrap()
}

#[test]
fn a_run_reads_the_copy_and_not_the_file() {
    let folder = Folder::new();
    let path = folder.path().join("liste ı.csv");
    fs::write(&path, "a;b\n").unwrap();
    let store = store(&folder);
    let frozen = store.take_file(&path, &Limits::default()).unwrap();
    assert_eq!(frozen.name, "liste ı.csv");
    assert_eq!(frozen.digest, raw_digest(b"a;b\n"));
    assert_eq!(frozen.bytes, 4);
    fs::write(&path, "other").unwrap();
    assert_eq!(store.read(&frozen).unwrap(), b"a;b\n");
    fs::remove_file(&path).unwrap();
    assert_eq!(store.read(&frozen).unwrap(), b"a;b\n");
}

#[test]
fn a_changed_or_lost_copy_is_refused_and_made_again() {
    let folder = Folder::new();
    let path = folder.path().join("a.csv");
    fs::write(&path, "abc").unwrap();
    let store = store(&folder);
    let frozen = store.take_file(&path, &Limits::default()).unwrap();
    let copy = store.path(&frozen);
    fs::remove_file(&copy).unwrap();
    assert_eq!(store.read(&frozen).unwrap_err().reason, "stored_changed");
    fs::write(&copy, "abd").unwrap();
    assert_eq!(store.read(&frozen).unwrap_err().reason, "stored_changed");
    store.take_file(&path, &Limits::default()).unwrap();
    assert_eq!(store.read(&frozen).unwrap(), b"abc");
    let left = fs::read_dir(folder.path().join("store")).unwrap().count();
    assert_eq!(left, 1);
}

#[test]
fn what_is_no_plain_file_is_refused_by_name() {
    let folder = Folder::new();
    let store = store(&folder);
    let limits = Limits::default();
    let take = |name: &str| {
        let refused = store.take_file(&folder.path().join(name), &limits);
        let refused = refused.unwrap_err();
        assert!(refused.name.contains(name), "{refused}");
        refused.reason
    };
    assert_eq!(take("nothing.csv"), "missing_input");
    fs::create_dir(folder.path().join("sub")).unwrap();
    assert_eq!(take("sub"), "wrong_input");
    fs::write(folder.path().join("big.csv"), [0u8; 11]).unwrap();
    let small = Limits {
        file_bytes: 10,
        ..limits
    };
    let refused = store.take_file(&folder.path().join("big.csv"), &small);
    assert_eq!(refused.unwrap_err().reason, "input_size");
    #[cfg(windows)]
    {
        assert_eq!(take("NUL"), "device");
        assert_eq!(take("com1.csv"), "device");
        assert_eq!(take("big.csv:hidden"), "device");
        let open = fs::OpenOptions::new()
            .append(true)
            .open(folder.path().join("big.csv"));
        let _open = open.unwrap();
        assert_eq!(take("big.csv"), "input_in_use");
    }
}

#[cfg(windows)]
#[test]
fn a_junction_is_refused() {
    let folder = Folder::new();
    let inputs = folder.path().join("inputs");
    let real = folder.path().join("real");
    fs::create_dir(&inputs).unwrap();
    fs::create_dir(&real).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(inputs.join("way"))
        .arg(&real)
        .output()
        .unwrap();
    assert!(made.status.success());
    let store = store(&folder);
    let limits = Limits::default();
    let refused = |refused: mandate_host::Refused| (refused.reason, refused.name);
    let link = ("link", "way".to_owned());
    assert_eq!(
        refused(store.take_folder(&inputs, &limits).unwrap_err()),
        link
    );
    let way = inputs.join("way");
    assert_eq!(refused(store.take_folder(&way, &limits).unwrap_err()), link);
    assert_eq!(refused(OutputFolder::open(&way).unwrap_err()), link);
}

#[cfg(unix)]
#[test]
fn a_link_a_pipe_and_a_device_are_refused() {
    use std::os::unix::fs::symlink;
    use std::path::Path;

    let folder = Folder::new();
    let inputs = folder.path().join("inputs");
    fs::create_dir(&inputs).unwrap();
    fs::write(folder.path().join("a.csv"), "a").unwrap();
    symlink(folder.path().join("a.csv"), inputs.join("way.csv")).unwrap();
    let store = store(&folder);
    let limits = Limits::default();
    let reason = |path: &Path| store.take_file(path, &limits).unwrap_err().reason;
    assert_eq!(reason(&inputs.join("way.csv")), "link");
    let refused = store.take_folder(&inputs, &limits).unwrap_err();
    assert_eq!((refused.reason, refused.name.as_str()), ("link", "way.csv"));
    fs::remove_file(inputs.join("way.csv")).unwrap();

    symlink(&inputs, folder.path().join("way")).unwrap();
    let way = folder.path().join("way");
    assert_eq!(store.take_folder(&way, &limits).unwrap_err().reason, "link");
    assert_eq!(OutputFolder::open(&way).unwrap_err().reason, "link");

    let made = std::process::Command::new("mkfifo")
        .arg(inputs.join("pipe.csv"))
        .status();
    assert!(made.unwrap().success());
    assert_eq!(reason(&inputs.join("pipe.csv")), "device");
    assert_eq!(
        store.take_folder(&inputs, &limits).unwrap_err().reason,
        "device"
    );
    assert_eq!(reason(Path::new("/dev/zero")), "device");
}

#[test]
fn a_file_that_changes_while_it_is_copied_is_refused() {
    let folder = Folder::new();
    let path = folder.path().join("a.csv");
    fs::write(&path, vec![b'a'; 32 << 20]).unwrap();
    let store = store(&folder);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let refused = std::thread::scope(|threads| {
        threads.spawn(|| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(mut file) = fs::OpenOptions::new().write(true).open(&path) {
                    let _ = file.write_all(b"b");
                    let _ = file.write_all(b"c");
                }
            }
        });
        let refused = store.take_file(&path, &Limits::default());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        refused
    });
    let reason = refused.map_or_else(|refused| refused.reason, |_| "kept out");
    let expected: &[&str] = if cfg!(windows) {
        &["kept out", "input_in_use"]
    } else {
        &["input_changed"]
    };
    assert!(expected.contains(&reason), "{reason}");
}

#[test]
fn a_folder_is_taken_whole_in_one_order() {
    let folder = Folder::new();
    let inputs = folder.path().join("inputs");
    fs::create_dir_all(inputs.join("sub")).unwrap();
    for name in ["b.txt", "a.txt", "Z.txt", "ç.txt", ".hidden"] {
        fs::write(inputs.join(name), name).unwrap();
    }
    let store = store(&folder);
    let taken = store.take_folder(&inputs, &Limits::default()).unwrap();
    let names: Vec<_> = taken.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, [".hidden", "Z.txt", "a.txt", "b.txt", "ç.txt"]);
    assert_eq!(taken.folders, ["sub"]);
    fs::write(inputs.join("later.txt"), "x").unwrap();
    assert_eq!(store.read(&taken.files[4]).unwrap(), "ç.txt".as_bytes());

    let few = Limits {
        entries: 6,
        ..Limits::default()
    };
    let refused = store.take_folder(&inputs, &few).unwrap_err();
    assert_eq!(refused.reason, "input_count");
    let small = Limits {
        folder_bytes: 20,
        ..Limits::default()
    };
    let refused = store.take_folder(&inputs, &small).unwrap_err();
    assert_eq!(refused.reason, "input_size");
    let file = store.take_folder(&inputs.join("a.txt"), &few).unwrap_err();
    assert_eq!(file.reason, "wrong_input");
}

#[test]
fn an_output_is_a_new_file_and_nothing_else_is_left() {
    let folder = Folder::new();
    let output = OutputFolder::open(folder.path()).unwrap();
    let none = BTreeSet::new();
    let plan = output.plan("a.csv", b"new", &none).unwrap();
    assert_eq!(output.look(&plan), Found::Nothing);
    let written = output.write(&plan, b"new").unwrap();
    assert_eq!(written.name, "a.csv");
    assert_eq!(fs::read(&written.path).unwrap(), b"new");
    assert_eq!(output.look(&plan), Found::Same);

    let second = output.plan("a.csv", b"newer", &none).unwrap();
    assert_eq!(second.name, "a-v2.csv");
    output.write(&second, b"newer").unwrap();
    let taken = BTreeSet::from(["B.xlsx".to_owned()]);
    let third = output.plan("b.xlsx", b"x", &taken).unwrap();
    assert_eq!(third.name, "b-v2.xlsx");

    let mut names: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["a-v2.csv", "a.csv"]);
}

#[test]
fn an_existing_file_is_never_written_over() {
    let folder = Folder::new();
    let output = OutputFolder::open(folder.path()).unwrap();
    let plan = output.plan("a.csv", b"ours", &BTreeSet::new()).unwrap();
    fs::write(folder.path().join("a.csv"), "theirs").unwrap();
    let Err(Unwritten::Not(refused)) = output.write(&plan, b"ours") else {
        unreachable!("the name was taken")
    };
    assert_eq!(
        (refused.reason, refused.name.as_str()),
        ("output_exists", "a.csv")
    );
    assert_eq!(fs::read(folder.path().join("a.csv")).unwrap(), b"theirs");
    assert_eq!(output.look(&plan), Found::Other);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn only_one_of_many_writers_gets_a_name() {
    let folder = Folder::new();
    let output = OutputFolder::open(folder.path()).unwrap();
    let all: Vec<String> = (0..16).map(|n| format!("writer {n}")).collect();
    let plan = |text: &String| {
        output
            .plan("a.csv", text.as_bytes(), &BTreeSet::new())
            .unwrap()
    };
    let plans: Vec<_> = all.iter().map(plan).collect();
    let won: usize = std::thread::scope(|threads| {
        let started: Vec<_> = plans
            .iter()
            .zip(&all)
            .map(|(plan, text)| threads.spawn(|| output.write(plan, text.as_bytes()).is_ok()))
            .collect();
        started
            .into_iter()
            .map(|one| usize::from(one.join().unwrap()))
            .sum()
    });
    assert_eq!(won, 1);
    let same = plans.iter().filter(|p| output.look(p) == Found::Same);
    assert_eq!(same.count(), 1);
}

#[test]
fn a_write_that_was_cut_off_is_told_from_one_that_happened() {
    let folder = Folder::new();
    let output = OutputFolder::open(folder.path()).unwrap();
    let plan = output.plan("a.csv", b"whole", &BTreeSet::new()).unwrap();
    fs::write(folder.path().join("a.csv"), "who").unwrap();
    assert_eq!(output.look(&plan), Found::Other);
    fs::remove_file(folder.path().join("a.csv")).unwrap();
    assert_eq!(output.look(&plan), Found::Nothing);
    output.write(&plan, b"whole").unwrap();
    assert!(
        matches!(output.write(&plan, b"other"), Err(Unwritten::Not(r)) if r.reason == "output_changed")
    );
    fs::remove_dir_all(folder.path()).unwrap();
    assert_eq!(output.look(&plan), Found::Other);
    assert!(
        matches!(output.write(&plan, b"whole"), Err(Unwritten::Not(r)) if r.reason == "output_folder")
    );
}

#[test]
fn only_old_leftovers_without_an_owner_are_removed() {
    let folder = Folder::new();
    let place = folder.path().join("store");
    fs::create_dir(&place).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    let make = |name: &str| {
        let file = fs::File::create_new(place.join(name)).unwrap();
        file.set_modified(old).unwrap();
        file
    };
    let held = make(".part-1-1");
    held.lock().unwrap();
    drop(make(".part-1-2"));
    drop(make("other"));
    fs::write(place.join(".part-1-3"), "young").unwrap();
    store(&folder);
    let mut names: Vec<_> = fs::read_dir(&place)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, [".part-1-1", ".part-1-3", "other"]);
}

#[cfg(unix)]
#[test]
fn a_folder_above_that_became_a_link_is_not_followed() {
    let folder = Folder::new();
    let at = |name: &str| folder.path().join(name);
    fs::create_dir_all(at("p/out")).unwrap();
    fs::create_dir_all(at("evil/out")).unwrap();
    let output = OutputFolder::open(&at("p/out")).unwrap();
    let plan = output.plan("a.csv", b"ours", &BTreeSet::new()).unwrap();
    fs::rename(at("p"), at("q")).unwrap();
    std::os::unix::fs::symlink(at("evil"), at("p")).unwrap();
    assert!(matches!(output.write(&plan, b"ours"), Err(Unwritten::Not(r)) if r.reason == "link"));
    assert_eq!(output.look(&plan), Found::Other);
    let refused = output.plan("b.csv", b"ours", &BTreeSet::new()).unwrap_err();
    assert_eq!(refused.reason, "link");
    assert_eq!(fs::read_dir(at("evil/out")).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn a_link_under_the_planned_name_is_left_alone() {
    let folder = Folder::new();
    let output = OutputFolder::open(folder.path()).unwrap();
    let plan = output.plan("a.csv", b"ours", &BTreeSet::new()).unwrap();
    std::os::unix::fs::symlink("nowhere", folder.path().join("a.csv")).unwrap();
    assert!(
        matches!(output.write(&plan, b"ours"), Err(Unwritten::Not(r)) if r.reason == "output_exists")
    );
    let next = output.plan("a.csv", b"ours", &BTreeSet::new()).unwrap();
    assert_eq!(next.name, "a-v2.csv");
}
