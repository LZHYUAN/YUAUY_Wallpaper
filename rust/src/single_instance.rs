//! Single-instance handle lifetime for an opt-in Windows developer caller.

fn claim<H, E>(opened: Result<(H, bool), E>) -> Result<Option<H>, E> {
    opened.map(|(handle, already_exists)| (!already_exists).then_some(handle))
}

#[cfg(all(windows, feature = "developer-settings"))]
pub mod native {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
            System::Threading::{CreateMutexExW, SYNCHRONIZATION_SYNCHRONIZE},
        },
        core::{Result, w},
    };

    /// Keep the handle until all owned developer surfaces have been released.
    #[must_use]
    pub struct DeveloperInstance(HANDLE);

    impl DeveloperInstance {
        /// `Ok(None)` means another developer instance in this Windows session
        /// already has the named handle. Handle creation errors propagate.
        pub fn try_acquire() -> Result<Option<Self>> {
            // SAFETY: the fixed name is NUL terminated. The handle is
            // non-inheritable and no mutex ownership or wait is requested.
            let (handle, already_exists) = unsafe {
                let handle = CreateMutexExW(
                    None,
                    w!(r"Local\YUAUY_Wallpaper_DeveloperSettings"),
                    0,
                    SYNCHRONIZATION_SYNCHRONIZE.0,
                )?;
                (handle, GetLastError() == ERROR_ALREADY_EXISTS)
            };
            super::claim(Ok((Self(handle), already_exists)))
        }
    }

    impl Drop for DeveloperInstance {
        fn drop(&mut self) {
            // SAFETY: the guard owns this handle and closes it exactly once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::claim;

    struct MockHandle<'a>(&'a Cell<usize>);

    impl Drop for MockHandle<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn first_handle_is_held_duplicate_handle_is_released_and_failure_is_reported() {
        let releases = Cell::new(0);
        let first = claim::<_, ()>(Ok((MockHandle(&releases), false))).unwrap();
        assert!(first.is_some());
        assert_eq!(releases.get(), 0);

        let duplicate = claim::<_, ()>(Ok((MockHandle(&releases), true))).unwrap();
        assert!(duplicate.is_none());
        assert_eq!(releases.get(), 1);
        assert!(matches!(
            claim::<MockHandle<'_>, _>(Err("access denied")),
            Err("access denied")
        ));

        drop(first);
        assert_eq!(releases.get(), 2);
    }
}
