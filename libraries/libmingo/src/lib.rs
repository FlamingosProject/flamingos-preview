//! Safe Rust interface to the Mingo kernel's syscall ABI.
//!
//! AArch64 callers encode the syscall number in the 16-bit SVC immediate.
//! Fallible operations return a status in x0, a result or error discriminant
//! in x1, and additional data starting in x2. Infallible delay returns
//! its result directly in x0. Init still runs at EL1h.

#![no_std]

/// Set the board's activity LED (x0 = 0 or 1).
pub const SYS_SET_LED: u16 = 1;
/// Suspend the process (x0 = nanoseconds).
pub const SYS_DELAY: u16 = 2;
/// Write UTF-8 text to the console (x0 = address, x1 = byte length).
pub const SYS_CONSOLE_WRITE: u16 = 3;

/// Success status for fallible syscalls.
pub const SUCCESS: u64 = 0;
/// Failure status for fallible syscalls.
pub const FAILURE: u64 = 1;

/// Errors returned by fallible Mingo syscalls.
///
/// Discriminants are part of the ABI; the Rust layout is not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u64)]
pub enum ErrorInfo {
    /// A syscall argument is invalid.
    InvalidArgument = 1,
    /// The requested device is unavailable.
    NoDevice = 2,
    /// The syscall number is unknown.
    NotImplemented = 3,
    /// A process address is invalid or inaccessible.
    InvalidAddress(u64) = 4,
    /// The supplied bytes are not valid UTF-8.
    InvalidUtf8 = 5,
    /// The kernel could not allocate a temporary buffer.
    OutOfMemory = 6,
}

impl ErrorInfo {
    /// Encode the error discriminant and its optional payload in x1 and x2.
    pub const fn registers(self) -> [u64; 2] {
        match self {
            Self::InvalidArgument => [1, 0],
            Self::NoDevice => [2, 0],
            Self::NotImplemented => [3, 0],
            Self::InvalidAddress(address) => [4, address],
            Self::InvalidUtf8 => [5, 0],
            Self::OutOfMemory => [6, 0],
        }
    }

    /// Decode an error without interpreting arbitrary bits as a Rust enum.
    pub const fn from_registers(code: u64, data: u64) -> Option<Self> {
        Some(match code {
            1 => Self::InvalidArgument,
            2 => Self::NoDevice,
            3 => Self::NotImplemented,
            4 => Self::InvalidAddress(data),
            5 => Self::InvalidUtf8,
            6 => Self::OutOfMemory,
            _ => return None,
        })
    }
}

#[cfg(any(target_arch = "aarch64", test))]
fn decode_unit([status, code, data]: [u64; 3]) -> Result<(), ErrorInfo> {
    match status {
        SUCCESS => Ok(()),
        FAILURE => Err(ErrorInfo::from_registers(code, data).expect("Unknown syscall error")),
        _ => panic!("Invalid syscall return status"),
    }
}

/// Invoke SVC, capturing the first three registers of its return ABI.
#[cfg(target_arch = "aarch64")]
#[inline]
fn call_raw<const NUMBER: u16>(arg0: u64, arg1: u64) -> [u64; 3] {
    let (x0, x1, x2): (u64, u64, u64);
    // Safety: the installed handler validates syscall arguments, restores
    // registers other than its declared result registers, and restores status
    // and stack. The kernel checks ranges before reading process memory.
    // Need: SVC and explicit register marshalling require assembly. Keep the
    // default memory effects because the handler may read caller memory.
    unsafe {
        core::arch::asm!(
            "svc #{number}",
            number = const NUMBER,
            inout("x0") arg0 => x0,
            inout("x1") arg1 => x1,
            lateout("x2") x2,
        );
    }
    [x0, x1, x2]
}

/// Exercise raw register inputs and outputs in kernel integration tests.
#[cfg(all(target_arch = "aarch64", feature = "test-abi"))]
pub fn test_call<const NUMBER: u16>(arg0: u64, arg1: u64) -> [u64; 3] {
    call_raw::<NUMBER>(arg0, arg1)
}

/// Request the board activity LED's logical on/off state.
#[cfg(target_arch = "aarch64")]
pub fn set_led(on: bool) -> Result<(), ErrorInfo> {
    decode_unit(call_raw::<SYS_SET_LED>(u64::from(on), 0))
}

/// Write UTF-8 text through the kernel's terminal console.
///
/// Pass only the message text: the kernel prefixes each nonempty message with
/// an uptime timestamp and the kernel-assigned process name and ID, for
/// example `[    8.123456] init(1): `.
/// Bare LF is translated by the terminal line discipline. Empty strings are
/// no-ops; the kernel does not append a newline.
#[cfg(target_arch = "aarch64")]
pub fn console_write(text: &str) -> Result<(), ErrorInfo> {
    decode_unit(call_raw::<SYS_CONSOLE_WRITE>(
        text.as_ptr() as u64,
        text.len() as u64,
    ))
}

/// Suspend this process for at least `nanoseconds` and return the excess time.
///
/// The result estimates elapsed whole nanoseconds beyond the request, measured
/// from kernel syscall entry until just before process restoration. Timer and
/// scheduling latency are included; final exception-return overhead is not.
/// Zero returns zero immediately. Large requests use multiple timer intervals.
#[cfg(target_arch = "aarch64")]
pub fn delay(nanoseconds: u64) -> u64 {
    call_raw::<SYS_DELAY>(nanoseconds, 0)[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_register_round_trip() {
        for (error, registers) in [
            (ErrorInfo::InvalidArgument, [1, 0]),
            (ErrorInfo::NoDevice, [2, 0]),
            (ErrorInfo::NotImplemented, [3, 0]),
            (ErrorInfo::InvalidAddress(u64::MAX), [4, u64::MAX]),
            (ErrorInfo::InvalidUtf8, [5, 0]),
            (ErrorInfo::OutOfMemory, [6, 0]),
        ] {
            assert_eq!(error.registers(), registers);
            assert_eq!(
                decode_unit([FAILURE, registers[0], registers[1]]),
                Err(error)
            );
        }
        assert_eq!(decode_unit([SUCCESS, 0, 0]), Ok(()));
        assert_eq!(ErrorInfo::from_registers(99, 0), None);
    }
}
