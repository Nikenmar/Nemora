//! The parity stand's stopped clock (`nemora_core::time::freeze_now`). Its own test binary: the
//! clock stays stopped for the whole process, which would leak into every other test.

use nemora_core::time::{freeze_now, now_ms};

#[test]
fn a_frozen_clock_stays_where_it_was_set() {
    let before = now_ms();
    assert!(before > 1_700_000_000_000, "the system clock runs before a freeze");
    assert!(freeze_now(1_797_163_200_000));
    assert_eq!(now_ms(), 1_797_163_200_000);
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert_eq!(now_ms(), 1_797_163_200_000);
    assert!(!freeze_now(1), "only the first freeze counts");
    assert_eq!(now_ms(), 1_797_163_200_000);
}
