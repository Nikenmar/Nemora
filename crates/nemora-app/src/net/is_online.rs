//! Online-state check (`apps/desktop/src/platform/core/net/isOnline.ts`).
//!
//! Answers as `navigator.onLine` does in WebView2 on Windows: checks whether at least one
//! non-loopback, non-tunnel network interface is operational (`IfOperStatusUp`) with a unicast
//! address, without sending any network probe.

/// Trait abstracting network-connectivity detection so tests do not depend on the host machine.
pub trait OnlineCheck {
    /// Returns `true` when the system appears to have an active network interface.
    fn is_online(&self) -> bool;
}

/// Deterministic `OnlineCheck` returning a fixed value, for tests and oracles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedOnlineCheck(pub bool);

impl OnlineCheck for FixedOnlineCheck {
    fn is_online(&self) -> bool {
        self.0
    }
}

/// Queries the host OS for an active network interface (Win32 `GetAdaptersAddresses` on Windows).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemOnlineCheck;

impl OnlineCheck for SystemOnlineCheck {
    fn is_online(&self) -> bool {
        is_connected_to_internet()
    }
}

/// Checks whether the host has an active network interface, matching WebView2's `navigator.onLine`.
pub fn is_connected_to_internet() -> bool {
    platform::is_online()
}

/// Calls back whenever an address of this computer comes or goes, which is when
/// [`is_connected_to_internet`] may answer differently; until it is dropped.
///
/// The call comes on a thread of the system's. It must not drop the watch: that waits for it.
pub struct OnlineWatch {
    _watch: platform::Watch,
}

impl OnlineWatch {
    /// None when the system will not tell.
    pub fn start(changed: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        Some(Self { _watch: platform::Watch::start(Box::new(changed))? })
    }
}

type Changed = Box<dyn Fn() + Send + Sync>;

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    use super::Changed;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS};
    use windows::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW, NotifyUnicastIpAddressChange,
    };
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_FRIENDLY_NAME, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_UNSPEC;

    pub(super) struct Watch {
        handle: HANDLE,
        /// What the system calls with; it stays where it is until the calls are over.
        _changed: Box<Changed>,
    }

    // SAFETY: the handle is only given back to the system, which any thread may do.
    unsafe impl Send for Watch {}

    impl Watch {
        pub(super) fn start(changed: Changed) -> Option<Self> {
            let changed = Box::new(changed);
            let context: *const Changed = &*changed;
            let mut handle = HANDLE::default();
            // SAFETY: `context` points into the box the watch keeps; `drop` ends the calls first.
            let status = unsafe {
                NotifyUnicastIpAddressChange(AF_UNSPEC, Some(call), Some(context.cast()), false, &mut handle)
            };
            (status == ERROR_SUCCESS).then_some(Self { handle, _changed: changed })
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: the handle is of `start`. It returns when no call is going on any more.
            let _ = unsafe { CancelMibChangeNotify2(self.handle) };
        }
    }

    unsafe extern "system" fn call(
        context: *const c_void,
        _: *const MIB_UNICASTIPADDRESS_ROW,
        _: MIB_NOTIFICATION_TYPE,
    ) {
        // SAFETY: the context of `start`, alive until its `drop` has returned.
        let changed = unsafe { &*context.cast::<Changed>() };
        changed();
    }

    /// Checks whether any non-loopback, non-tunnel adapter is up and holds a unicast address.
    ///
    /// Mirrors Chromium's `NetworkChangeNotifierWin` local-adapter check behind `navigator.onLine`:
    /// purely local IP Helper inspection, no sockets opened and no remote servers probed.
    pub(super) fn is_online() -> bool {
        let flags =
            GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_FRIENDLY_NAME;
        let family = u32::from(AF_UNSPEC.0);

        let mut bytes_needed = 16_384u32;
        for _ in 0..3 {
            // Allocate u64 words so the buffer satisfies IP_ADAPTER_ADDRESSES_LH's 8-byte alignment.
            let word_count = (bytes_needed as usize).div_ceil(size_of::<u64>()).max(1);
            let mut buffer = vec![0u64; word_count];
            let mut size = (buffer.len() * size_of::<u64>()) as u32;
            let ptr = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();

            // SAFETY: `ptr` points to a writable, 8-byte-aligned buffer of `size` bytes owned by
            // `buffer`; `size` is updated in place by Win32.
            let status = unsafe { GetAdaptersAddresses(family, flags, None, Some(ptr), &mut size) };
            if status == ERROR_BUFFER_OVERFLOW.0 {
                bytes_needed = size;
                continue;
            }
            if status == ERROR_NO_DATA.0 {
                return false;
            }
            if status != ERROR_SUCCESS.0 {
                // Unexpected OS failure: report online so the HTTP request path decides, matching
                // the TS fallback policy.
                return true;
            }

            let mut current = ptr as *const IP_ADAPTER_ADDRESSES_LH;
            while !current.is_null() {
                // SAFETY: `GetAdaptersAddresses` succeeded and populated a valid linked list of
                // `IP_ADAPTER_ADDRESSES_LH` records inside `buffer`.
                let adapter = unsafe { &*current };
                if adapter.OperStatus == IfOperStatusUp
                    && adapter.IfType != IF_TYPE_SOFTWARE_LOOPBACK
                    && adapter.IfType != IF_TYPE_TUNNEL
                    && !adapter.FirstUnicastAddress.is_null()
                {
                    return true;
                }
                current = adapter.Next;
            }
            return false;
        }
        true
    }
}

#[cfg(not(windows))]
mod platform {
    pub(super) struct Watch;

    impl Watch {
        pub(super) fn start(_: super::Changed) -> Option<Self> {
            None
        }
    }

    /// Non-Windows targets fall back to `true`, letting each HTTP call's own error path decide.
    pub(super) fn is_online() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_online_check_reports_configured_state() {
        assert!(FixedOnlineCheck(true).is_online());
        assert!(!FixedOnlineCheck(false).is_online());
    }

    #[test]
    fn system_online_check_executes_without_panicking() {
        // The machine may be online or offline; we only verify the Win32 call completes cleanly.
        let _ = SystemOnlineCheck.is_online();
    }

    #[test]
    fn a_watch_starts_and_ends() {
        let watch = OnlineWatch::start(|| ());
        assert_eq!(watch.is_some(), cfg!(windows));
    }
}
