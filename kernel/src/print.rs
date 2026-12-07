// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Copyright (c) 2018-2023 Andre Richter <andre.o.richter@gmail.com>

//! Printing.

use crate::console;
use core::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

static KERNEL_LOG_PREFIX: AtomicBool = AtomicBool::new(false);

//--------------------------------------------------------------------------------------------------
// Public Code
//--------------------------------------------------------------------------------------------------

#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    #[allow(unused_imports)]
    use console::interface::Write;

    console::console().write_fmt(args).unwrap();
}

/// Identify kernel log messages after the boot diagnostics are complete.
pub fn enable_kernel_log_prefix() {
    KERNEL_LOG_PREFIX.store(true, Ordering::Relaxed);
}

/// Write a timestamped kernel log record, preserving the boot-time format.
#[doc(hidden)]
pub fn _log(level: char, args: fmt::Arguments<'_>) {
    let timestamp = crate::time::time_manager().uptime();
    let prefix = if KERNEL_LOG_PREFIX.load(Ordering::Relaxed) {
        "kernel: "
    } else {
        ""
    };
    _print(format_args!(
        "[{} {:>3}.{:06}] {}{}\n",
        level,
        timestamp.as_secs(),
        timestamp.subsec_micros(),
        prefix,
        args,
    ));
}

/// Prints without a newline.
#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {{
        $crate::print::_print(format_args!($($arg)*));
    }};
}

/// Prints with a newline.
#[macro_export]
macro_rules! println {
    () => ($crate::print!("\n"));
    ($($arg:tt)*) => {{
        $crate::print::_print(format_args!($($arg)*));
        $crate::println!();
    }};
}

/// Prints an info, with a newline.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {{
        $crate::print::_log(' ', format_args!($($arg)*));
    }};
}

/// Prints a warning, with a newline.
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => {{
        $crate::print::_log('W', format_args!($($arg)*));
    }};
}

/// Debug print, with a newline.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {{
        if cfg!(feature = "debug_prints") {
            $crate::print::_log('D', format_args!($($arg)*));
        }
    }};
}
