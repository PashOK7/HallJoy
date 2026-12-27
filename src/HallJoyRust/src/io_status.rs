//! Translate native device contention without teaching protocols the OS
//! error namespace. A Unix errno 32 is a broken pipe, not a sharing violation.
use std::io;

pub fn conflict(error: &io::Error) -> bool {
    #[cfg(windows)]
    { matches!(error.raw_os_error(), Some(32 | 33)) }
    #[cfg(not(windows))]
    { error.kind() == io::ErrorKind::ResourceBusy }
}

pub fn busy(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::PermissionDenied
        | io::ErrorKind::WouldBlock | io::ErrorKind::ResourceBusy) || conflict(error)
}

#[test]
fn shared_and_native_error_classes_do_not_overlap_by_number() {
    assert!(busy(&io::ErrorKind::PermissionDenied.into()));
    assert!(busy(&io::ErrorKind::ResourceBusy.into()));
    assert!(!busy(&io::ErrorKind::InvalidData.into()));
    for raw in [32, 33] {
        assert_eq!(conflict(&io::Error::from_raw_os_error(raw)), cfg!(windows));
    }
}
