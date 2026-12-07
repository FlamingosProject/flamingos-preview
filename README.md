# Flamingos Raspberry Pi OS Tutorials

Flamingos is a hands-on bare-metal operating system tutorial for
64-bit Arm Raspberry Pis. Its lineage begins with [Zoltan
Baldaszti's bare-metal Raspberry Pi 3 tutorial in
C](https://github.com/bztsrc/raspi3-tutorial), which [Andre
Richter](https://github.com/andre-richter) took as a baseline,
adapted into Rust and extended on the content and capabilities.
Flamingos grew from Andre's Rust Raspberry Pi OS tutorials
through joint work by Philipp Oppermann and Bart Massey, with an
emphasis on stable Rust, practical hardware bring-up, and
development tools that remain useful as the kernel becomes more
capable.

Rather than presenting only a finished kernel, Flamingos keeps
every intermediate state as a first-class artifact. The sequence
begins with the smallest bootable image and develops console and
driver support, virtual memory, exceptions, interrupts, symbolic
backtraces, heap allocation, and multicore startup while keeping
the low-level mechanics visible. Each numbered directory is a Git
submodule pinned to its chapter branch. Chapters 01–21 form a
curated chain with exactly one commit per chapter. Chapters beyond
21 may have multiple commits as new work develops; they can be
squashed later. Chapters 22–27 extend the chain with storage,
executable loading, privileged init execution, EL1 LED syscalls,
cooperative process suspension, and structured syscall errors.

Clone the complete display tree with:

```console
git clone --recurse-submodules https://github.com/FlamingosProject/flamingos-preview.git
```

To initialize an existing checkout:

```console
git submodule update --init --recursive
```

Each chapter is independently buildable for Raspberry Pi Zero 2 W
(`BSP=rpiz2`), Raspberry Pi 3 (`BSP=rpi3`), and Raspberry Pi 4
(`BSP=rpi4`). The Zero 2 W is the project's primary physical
target and uses the compatible RPi 3 kernel configuration. Enter
a chapter directory and run, for example, `BSP=rpiz2 make`; the
chapter README describes its concepts and available workflows.

The public history was curated in August 2026 so that the
tutorial progression is straightforward to inspect.
[REVIEWING.md](REVIEWING.md) explains how to examine the chapter
sequence and the current validation boundary.
[CLEANUP-PLAN.md](CLEANUP-PLAN.md) explains the preservation and
reconstruction policy. The old development history remains
available under `archive/2026-08-19/*` refs.

[STATUS.md](STATUS.md) is the project-wide handoff: the active
chapter, recent validation, and the next task. It is maintained
in the display tree as milestones change. Chapter READMEs
describe the behavior of their individual snapshots.

From Chapter 15, a small bootstrap loads the kernel ELF and the
kernel constructs its own translation tables. Chapter 16 adds
higher-half mappings; Chapter 17 resolves names from retained ELF
symbols. Normal builds emit `kernel.elf` for serial upload and
`kernel8.img` for standalone boot. The serial protocol is unchanged;
use the ELF-aware receiver introduced with Chapter 15.

Chapter 22's SD-card support remains an optional hardware
side-quest. Starting with Chapter 23, normal builds package init
in a sparse, read-only embedded exFAT image, so development does
not require copying executables onto a card. SD-card loading
remains available explicitly.

Chapter 25 adds a shared scalar syscall ABI: init remains at
EL1h and requests LED changes with `svc #1`, while the kernel
owns the GPIO target. Its legacy loaded-init callback fixture is
disabled; separate QEMU integration tests exercise SVC dispatch
and LED operations through kernel-owned register-shaped memory.

Chapter 26 adds `delay(nanoseconds: u64) -> u64`, returning
excess elapsed nanoseconds. Init blocks while the kernel idles
on a separate IRQ-enabled stack; timer expiry resumes its saved
context. EL0 isolation and preemptive scheduling remain future
work.

Chapter 27 introduces the safe `libmingo` syscall interface
and register-based `ErrorInfo` returns for fallible syscalls.
The new console syscall accepts a UTF-8 address and byte
length; init logs every on and off LED transition.

## License

This project is distributed under either the Apache License,
Version 2.0, or the MIT License, at your option.
