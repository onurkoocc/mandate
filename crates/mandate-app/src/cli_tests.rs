use super::stuck_told;
use crate::say::Fail;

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
