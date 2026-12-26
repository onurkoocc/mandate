use mandate_engine::Ticked;

use super::{stuck_told, tick_told};
use crate::say::{Fail, quoted};

#[test]
fn a_path_is_quoted_for_the_shell_of_this_system() {
    for plain in [
        "bills.mdt",
        "a/b-c_1.xlsx",
        "çok/ı.csv",
        "http://127.0.0.1:1/v1",
    ] {
        assert_eq!(quoted(plain), plain);
    }
    let pairs = if cfg!(windows) {
        [
            ("my month/f.csv", "\"my month/f.csv\""),
            ("it's $x", "'it''s $x'"),
            ("", "\"\""),
            ("a;b", "\"a;b\""),
        ]
    } else {
        [
            ("my month/f.csv", "'my month/f.csv'"),
            ("it's $x", r"'it'\''s $x'"),
            ("", "''"),
            ("a;b", "'a;b'"),
        ]
    };
    for (word, wanted) in pairs {
        assert_eq!(quoted(word), wanted);
    }
}

#[test]
fn a_tick_says_that_all_was_done_only_when_it_came_to_its_end() {
    let fail = Fail::new("disk_full", "The disk is full.");
    let mut ticked = Ticked {
        is_halted: false,
        erased: ["run-1".to_owned()].into(),
    };
    for is_halted in [false, true] {
        ticked.is_halted = is_halted;
        let told = tick_told(&ticked, true, Some(&fail), None);
        assert!(!told.contains("Done what"), "{told}");
        assert_eq!(told.contains("halted"), is_halted, "{told}");
        assert!(told.contains("stored values of 1 run,"), "{told}");
        assert!(told.ends_with("did not come to its end. The disk is full. [disk_full]\n"));
    }
    let told = tick_told(&Ticked::default(), true, None, Some(2));
    assert_eq!(told, "Done what else was due. 2 runs wait for a person.\n");
}

#[test]
fn a_run_that_broke_off_is_not_said_to_be_untouched() {
    let fail = Fail::new("disk_full", "The disk is full.");
    let untouched = stuck_told("run-1", false, &fail);
    assert_eq!(
        untouched,
        "Run run-1 was not taken up. The disk is full. [disk_full]\n"
    );
    let broken = stuck_told("run-1", true, &fail);
    assert!(broken.starts_with("Run run-1 was taken up and broke off on the way."));
    assert!(broken.ends_with("The disk is full. [disk_full]\n"));
}
