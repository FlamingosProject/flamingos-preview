# Flamingos project status

Updated 2026-12-07. This is the project-wide handoff, maintained
in the top-level display tree on `main`. Update it when the
active chapter, validation evidence, or next task changes. Do not
copy it into each chapter branch: chapter READMEs document their
snapshots.

## Active chapter: 27-syscall-errors

Chapter 27 is squashed into the single commit `9feeb396` on
`27-syscall-errors` in `work/`, directly based on Chapter 26
at `d31cdc54`. Its tree is identical to the previous local
tip `79659664`. The display submodule on `main` pins the new
commit. The recorded remote Chapter 27 tip is `c6647af3`;
publish the rewritten branch with a force-with-lease before
publishing the fast-forward update to `main`. The original
local tips are preserved under the local refs
`archive/2026-12-07-pre-chapter27-squash/*`.

The chapter includes kernel-owned process
identity: the sole process is named `init` with ID 1. Each
nonempty console syscall prefixes its validated message with
uptime (matching kernel log format) and `init(1): `; init
supplies only `LED on\n` or `LED off\n`.
Identity is retained across blocking and resumption. Empty
or invalid messages still produce no output. After scheduler
installation, timestamped kernel logs acquire `kernel: `;
if init cannot launch, the prefix is enabled before idle.
Earlier boot diagnostics and raw backtrace output are
unchanged. The full Pi 3
QEMU suite, both BSP Clippy and builds, libmingo host test,
init Clippy, formatting and diff checks passed. QEMU emitted
the expected timestamps and on/off prefixes before and after
suspension, and kernel prefixes including an idle timer
callback. The debug-enabled fixture also passed.
No new unsafe code was introduced. The simplified kernel
prefix passed focused normal and debug QEMU tests; both
release images were rebuilt with the one-second delay.

The user approved the new unsafe syscall/memory-read boundary.
The shared `libmingo` crate replaces `flamingos-syscall`.
Fallible calls return 0/1 in x0, success values or an
`ErrorInfo` discriminant in x1, and payload in x2 onward.
Delay retains its infallible x0 return. SVC #3 accepts a
UTF-8 data address and byte length. It checks the complete
range and active process mappings, copies bytes without
borrowing a live stack, checks UTF-8, then writes through
the terminal console. Init now logs each successful LED
transition before delaying one second (two-second period).

Validation passed: full Pi 3 QEMU boot and six integration
tests, host tests, both BSP Clippy and release builds,
init Clippy for both BSPs, test-kernel Clippy, formatting,
and diff checks. The process fixture emitted stack text and
cross-page UTF-8, and verified invalid-address payloads and
no output on invalid input. The embedded init ELF for each
BSP contains SVC #1, #2, and #3 and prepares two aligned
pages. Physical acceptance of normal init remains pending.

The updated Pi 3/Zero 2 W upload is `work/kernel.elf`;
Pi 4 is `work/target/chapter27-rpi4/kernel.elf`. Standalone
firmware images are alongside those files. Both embed the
new init and were rebuilt from the committed revision.
Validation logs are in `work/target/chapter27-kernel-prefix-*`
and the earlier `chapter27-*` logs.
The previous handoff below records Chapter 26 history.

## Repository layout and local state at Chapter 26

- The root is the `main` display worktree. Numbered directories
  are detached submodules pinned to chapter branches.
- Develop in `work/`, now on `26-suspension` at `d31cdc54`,
  based on Chapter 25's `3c144a02`. The display tree includes
  the matching detached Chapter 26 submodule. Tracked chapter
  files are clean; Chapter 26 and its display update are local
  and unpushed.
  `ELF-RESEARCH.md` remains an untracked research note and
  was left untouched.
- Chapters 01–14 and their pins are unchanged. Chapters 15–24
  were rewritten together for ELF boot and runtime symbols.
  Chapters 15–21 still have one commit per chapter; Chapters
  22–24 retain their separate development commits.
- The user confirmed the new ELF UART boot path on hardware.
  Physical OpenOCD/GDB acceptance remains unverified.
- Chapter 25 matches its recorded origin ref. Local `main`
  includes the new Chapter 26 display entry and handoff.
  Chapter 26 is configured to track `origin/26-suspension`
  when published; that remote branch does not yet exist.
- Previous tips, including `main`, are preserved under
  `archive/2026-11-23-pre-elf-backport/*`. The tested source
  snapshot is retained as `24-elf-source` under that prefix.
  Verified recovery bundles and mappings are in
  `.git/elf-backport/`; see `HISTORY-MAP.md`.
- Stash `06bc7024` remains an already-applied recovery copy;
  do not apply it again.

## Model handoff: Chapter 26 history

The latest user request is to write this handoff before changing
models. Chapter 26 implementation and the requested removal of
old timer-demo logging are complete and committed. There is no
new implementation task awaiting execution. Hardware acceptance
of suspension is the next verification opportunity; wait for
the user's direction before starting another chapter or feature.

The local commits are:

- `d31cdc54d88fa1c9fb7618447af77202c25544fe` on
  `26-suspension`: delay syscall, scheduler, timer fixes, init
  changes, tests, documentation, and timer-demo removal.
- `0d09b22d` on `main`: Chapter 26 submodule pin, project
  README, and status handoff. Its parent is `147a3511`.

At handoff, `main` is ahead of its recorded origin by one
commit. `origin/26-suspension` is absent from local remote
tracking refs; the local chapter already has its future
upstream configured. Nothing was pushed or fetched during this
handoff. The user normally pushes. The additional handoff text
in this file is intentionally uncommitted: writing a handoff
does not authorize another commit. Leave the existing untracked
`work/ELF-RESEARCH.md` alone.

### Accepted delay contract and arithmetic

Keep the SVC immediate ABI, not an x8 syscall number. Number 1
remains LED control; number 2 is:

```rust
pub fn delay(nanoseconds: u64) -> u64;
```

The result is excess elapsed whole nanoseconds beyond the
request. The user first considered total elapsed time, then
changed to excess to avoid adding a huge request to the result.
Zero returns zero immediately. Positive requests must not
return early. Do not introduce signed error returns, arbitrary
duration rejection, or an overflowing absolute ns deadline.

The agreed conversion, after discussing several alternatives,
is exact upward rounding with a bounded multiplication:

```rust
let ns = remaining_ns.min(u64::MAX / frequency);
let ticks = (ns * frequency)
    .div_ceil(1_000_000_000)
    .min(max_timer_ticks);
```

Subtract measured elapsed time after each interval and rearm
if needed. Do not return to the earlier proposal that divides
by a rounded-down integer tick duration; it adds systematic
oversleep. `u128` is unnecessary for this runtime conversion.
The elapsed-time conversion carries fractional remainders to
avoid accumulating rounding error; host tests use `u128` only
as an independent arithmetic oracle. Excess is sampled shortly
before restoration, so final return overhead is not measured.

### Context and ownership boundaries

Read these files when changing suspension:

- `work/kernel/src/scheduler.rs`: one process, owning running,
  blocked, and ready slots; boot-core access checks, IRQ
  masking, reentry guard, 64 KiB idle stack, elapsed accounting.
- `work/kernel/src/_arch/aarch64/exception.rs` and
  `exception.s`: 272-byte, 16-byte-aligned saved frame and
  exception handlers returning the selected frame pointer.
  Assembly changes SP only after the Rust handler returns.
- `work/kernel/src/process.rs`: copy initial CPU context before
  moving the active owner into the scheduler. Install leaves
  IRQs masked through launch. The guard remains core-bound.
- `work/kernel/src/time.rs`, `_arch/aarch64/time.rs`, and
  `time/arithmetic.rs`: earliest ordinary/process deadline,
  ceiling-rounded compare, early/stale IRQ rearming, bounded
  intervals, and measured time conversion.
- `work/kernel/src/syscall.rs` and
  `work/libraries/syscall/src/lib.rs`: unsigned delay result
  alongside the existing signed LED statuses.
- `work/kernel/tests/06_process_suspension.rs`: real low-stack
  SVC execution and restoration, not the old callback ABI.

Retain raw ownership of idle's allocation; do not create a
Box/slice borrow covering an executing stack. Park only raw
frame tokens, and let Rust borrows and locks end before the
assembly stack switch. Timer notification only marks expiry;
selection happens after IRQ dispatch, controller completion,
and driver locks have finished. Other cores remain parked.
This chapter admits one process and does not implement EL0,
preemption, multiple active address spaces, exit, or reclamation.

The user explicitly approved the Chapter 26 unsafe scope:
core-local scheduler ownership, frame/idle-stack switching,
and the context-restoration fixture. Preserve Safety and Need
documentation. That approval is not a blanket approval for
unrelated future unsafe code. Global rules are in
`/home/bart/AGENTS.md`; show brief progress reports, never push
without permission, and never commit without an explicit request.

### Latest explanation: counter reads versus timer IRQs

The user asked why Chapter 25's timer-based init delay did not
also allow the old callbacks to log. Its delay was a spin loop
reading `CNTPCT_EL0`, using `CNTFRQ_EL0` to calculate a quarter
second. Counter reads work with IRQs masked.

Boot initially unmasked IRQs, registered the demo callbacks,
then launched init with saved status `0x3c5` (IRQs masked).
Init never unmasked them. The comparator could assert a pending
IRQ, but its handler and logging callbacks could not execute.
LED SVCs still worked because synchronous exceptions are not
blocked by the IRQ mask; SVC return restored that mask.
Callbacks could run during a sufficiently long pre-launch
window or if init failed to launch, but normally the first
one-second deadline was reached only after launch.

Chapter 26 still runs init IRQ-masked. Blocking instead restores
kernel idle with status `0x345`, enabling IRQs there. That is
why the inherited callbacks became visible again. The user
requested cleanup; their Chapter 19 registrations were removed
from Chapter 26's `kernel_main`, including unused imports.
Earlier chapter snapshots retain their teaching demos.

### Validation and artifacts

All implementation checks passed before the chapter commit:

```sh
cd work
make test BSP=rpi3
make clippy BSP=rpi3
make clippy BSP=rpi4
cargo test -p kernel-image -p program-image \
    -p boot-image -p flamingos-syscall -p xtask --all-features
rustc --edition=2024 --test kernel/src/time/arithmetic.rs \
    -o target/chapter26-time-arithmetic
target/chapter26-time-arithmetic
```

Init Clippy passed from `work/init/` with both BSP features:

```sh
cargo clippy --locked --release --features bsp_rpi3 -- -D warnings
cargo clippy --locked --release --features bsp_rpi4 -- -D warnings
```

Additional test-kernel Clippy passed using:

```sh
RUSTFLAGS='-D missing_docs' cargo clippy --locked -p mingo \
    --target aarch64-unknown-none-softfloat \
    --features bsp_rpi3,test_build --tests -- \
    -D warnings -A clippy::large_enum_variant
```

The allowance is for the pre-existing RAM-backed LED test enum.
Putting `-D missing_docs` after `--` also checks the existing
undocumented build script and fails; use target RUSTFLAGS as
shown. Do not start unrelated lint cleanup to address either.

After demo removal, `make test_boot BSP=rpi3` and the normal
build passed again. Both BSP images were rebuilt from the
committed revision; the default artifacts are Pi 3:

```sh
cargo xtask build rpi4 --out-dir target/chapter26-rpi4
cargo xtask build rpi3
```

Upload `work/kernel.elf` through the existing ELF-aware receiver.
`work/kernel8.img` is the standalone firmware image, not the
serial receiver. Pi 4 counterparts are under
`work/target/chapter26-rpi4/`. Embedded sparse exFAT remains the
default and contains the updated init; no separate SD-card
init copy is needed. SCIP and its protocol are unchanged.

Logs and context/timer research notes are under
`work/target/chapter26-*`. These ignored local files are useful
evidence, not tracked deliverables. The complete QEMU suite
includes boot plus six integration kernels. The new fixture
checks all preserved GPRs, NZCV, DAIF, TTBR0, stack contents,
tiny/zero requests, excess bounds, forced multiple intervals,
idle-stack callbacks, callbacks scheduling callbacks, and
early IRQ rearming. It does not run the filesystem's normal
init ELF; the explicitly disabled legacy fixture remains
disabled. Do not claim physical acceptance of Chapter 26 yet.

General Make removal, `cargo xtask test`, and rolling those
changes through earlier chapters remain deferred in
`BACKPORTS.md`. The earlier ELF-loading backport is complete;
do not restart it or rewrite chapter history without a request.

## Chapter 26 process suspension

Implemented `delay(nanoseconds: u64) -> u64` as `svc #2`.
The result is excess whole nanoseconds beyond the requested
duration. Zero returns zero immediately; positive delays check
actual elapsed time before resuming and cannot return early.
Init now blocks for 250 ms between LED transitions.
The obsolete Chapter 19 boot-time timer logging callbacks
(`Once 2`, `Once 5`, and `Periodic 1 sec`) were removed from
Chapter 26; timer callback support remains available.

The boot-core scheduler retains the active mapping owner in
running, blocked, and ready slots. Blocking parks the saved SVC
frame on the process stack and selects a separate 64 KiB high
idle stack with IRQs enabled. Timer expiry marks the process;
selection and restoration happen after IRQ dispatch and
interrupt-controller completion. Process registers, flags,
stack, masks, and TTBR0 are retained. Init stays at EL1h and
IRQ-masked while running; scheduling remains cooperative.
The user approved the scoped unsafe implementation boundaries,
which have Safety/Need documentation.

Timer chunks use bounded `u64` multiplication and `div_ceil`,
without rounding the tick duration. Elapsed time is subtracted
across chunks with fractional carry. Ordinary callbacks and
process timeouts share the timer, and early/stale IRQs rearm
pending deadlines. No new syscall errors or duration limits
were introduced.

Passed the full Pi 3 QEMU boot and six integration kernels,
including the new real process suspension fixture. It checks
register/flag/stack restoration, zero and tiny requests, excess
reporting, forced multiple intervals, idle-stack callbacks,
callbacks enqueueing callbacks, and early-IRQ rearming. The
disabled legacy init callback fixture remains disabled.

Host tests, three standalone timer arithmetic tests, both BSP
builds and Clippy, and init Clippy passed. Additional test-kernel
Clippy passed with the existing LED test enum's large-variant
lint allowed. Evidence is in `work/target/chapter26-*.log`;
review notes are alongside those logs. Fresh default Pi 3
`work/kernel.elf` and `work/kernel8.img` include the new init.
Pi 4 artifacts are in `work/target/chapter26-rpi4/`.
Hardware verification of suspension remains pending.
After removing the timer demos, the Pi 3 QEMU boot check and
normal build passed again. The final Pi 3 and Pi 4 images were
rebuilt from the committed chapter revision.

## Chapter 25 syscall merge

Merged `origin/syscall` (`6ec8d85f`) into new branch `25-syscall`,
starting from the updated Chapter 24 (`f0c4e9cf`). The merge is
`3c144a02`; its second parent preserves the original syscall
branch. Read `work/SYSCALL.md` for the source handoff and merged
validation. The syscall branch itself was not rewritten.

The source branch forked from pre-backport `244bafdc`. Its two
new commits were merged as a delta from that known base so the
old common ancestry did not restore retired ELF patchers.
Conflicts were limited to Make, xtask, and the kernel build
script. ELF packaging, runtime tables, retained ELF symbols,
and the serial protocol remain intact.

Init stays at EL1h, with scalar syscall numbers in SVC's u16
immediate and argument/result in x0. `svc #1` requests ACT LED
state through a kernel-owned target; invalid values, unknown
numbers, and missing hardware return negative statuses. No
GPIO addresses or callbacks are supplied at process launch.
EL0, scheduling, and privilege isolation remain deferred.

The user explicitly disabled the legacy loaded-init callback
fixture in the source task. It stays disabled here, including
its automatic image preparation. QEMU boot checks process
memory/activation and exits without running init. The separate
exception integration test executes real SVC entry/return and
checks GPIO-shaped RAM, both banks/polarities, errors, and DAIF.

The merged code passed host tests, the full Pi 3 QEMU suite,
Pi 3/Pi 4 builds and Clippy, standalone syscall Clippy, and init
Clippy for both boards. Init ELF inspection reports entry
`0x210260`, two pages, and `svc #1` instructions. Physical
syscall blinking remains unverified. Existing Chapter 24 ELF
receivers are compatible; optional SD-card init must be updated
for the new argument-free syscall ABI. Fresh default Pi 3
artifacts are in `work/`; validation logs are
`work/target/chapter25-*.log`.

## ELF boot cleanup and backport

November 23: completed the ELF section of `BACKPORTS.md` and
backported it to where the removed tools first appeared. Chapter
15 introduces ELF kernel loading and runtime page-table
construction with identity mappings. Chapter 16 keeps its
higher-half transition. Chapter 17 introduces runtime symbol
lookup. Heap, topology, secondary-core hooks, SD/exFAT, init
loading, and process execution remain in their original chapters.
General Make removal and a new `xtask test` command are deferred.

Stage 1 validates and loads static AArch64 kernel ELF segments,
retains the source at physical 64–96 MiB, and passes DTB/base/size
in x0–x2. Stage 2 constructs its own tables from linker bounds,
then maps the retained ELF read-only/XN. Diagnostics demangle
names during formatting without allocating. The first 64 KiB
preserves firmware parking code; the boot stack is 64–512 KiB.
No generated symbol blob or host translation-table patcher remains
in any affected chapter. Old generated tool executables were
removed as part of cleanup.

Normal builds produce `kernel.elf` for UART and `kernel8.img`
with an embedded-ELF bootstrap for standalone boot/QEMU.
`chainloader8.img` is the ELF-aware serial receiver to install
on the card. The transfer protocol and SCIP need no changes.
`make jtagboot` wraps the old flat parking helper as an ELF;
GDB artifacts use a loadable bootstrap plus linked stage-2 symbols.

All ten affected chapter tips passed host tests, both BSP builds,
both kernel Clippy checks, and their QEMU boot/integration suites.
Chapter 17's symbol check is heap-free. The source implementation
also passed UART ELF transfer, malformed/oversize rejection, and
hardware testing by the user. Independent review verified chapter
boundaries, linker layouts, dependency versions, and the parent
chain. Evidence is in `.git/elf-backport/chapter*-*.log` and the
structural/review notes there. An earlier temporary validation
script issue at Chapter 24 was corrected; its separate final
validation log records all checks passing.

## Earlier milestone and hardware chronology

The remaining sections preserve earlier dated observations.
The current implementation and validation state are above.

Chapters 01–21 establish the bare-metal kernel foundations:
console and drivers, virtual memory, exceptions and interrupts,
stable kernel tests, symbolic backtraces, heap allocation, timer
callbacks, firmware CPU discovery, and secondary-core startup
groundwork. They do not provide a process scheduler.

Chapter 22 provides the runtime SD-card and exFAT stack:

```text
exfat_embedded::FileSystem
          |
   SdCardBlockDevice
          |
 EMMC / EMMC2 single-sector PIO
          |
        SD card
```

Chapter 23 prepares owned program images from root-level
`init.elf`, using an embedded sparse exFAT image by default.
Its optional SD-card path uses `--sd-card` in xtask or
`EMBEDDED_FS=0` in Make. The safe, `no_std` `program-image` library accepts
static little-endian AArch64 ELF64 `ET_EXEC` files. It validates
loadable ranges, alignment, permissions, entry instructions, and
allocation limits, then copies segment data and zero-fills BSS.
It rejects dynamic linking, PIE, TLS, and executable stacks.

The filesystem is borrowed while loading. The returned image owns
its buffers, so the mount can be dropped or reused. Boot retains
the image and logs its entry and segments; errors warn and boot
continues. The standalone Rust `init` contains a looping entry.

**Programs are loaded, not executed.** There are no process page
tables, process stack, initial CPU context, or runnable process.
See [Chapter 23](23-load-elf/README.md).

## Chapter 24 snapshot and validation

Chapter 24 implements owned page backing, a guarded process
stack, private TTBR0 mappings, activation/teardown, cache
synchronization, and the EL1h transfer into trusted init. Kernel
and MMIO mappings remain accessible. Init uses the shared raw
LED helper and physical-counter delays. Scheduling is deferred.
The README explicitly records unresolved physical LED behavior.

Fresh November 5 precommit checks passed: 15 loader/backing host
tests, three boot-image tests, three xtask tests, two rustdoc
examples, formatting, both BSP kernel Clippy checks, strict host
Clippy, and the full QEMU boot/five-integration-kernel suite.
QEMU executes the separately built init and validates its stack,
EL1h state, timer delay, and both GPIO-shaped writes. Independent
static review found no actionable issue. Zero 2 W and Pi 4
normal builds and the Zero 2 W boot-trace chainloader build pass
(the chainloader retains existing warnings). Physical LED operation
is still unverified. Build evidence is under
`work/target/chapter24-commit-*.log`.

The historical investigation below records observations and
intermediate local state before this snapshot was committed.

## LED diagnostic in progress

November 9: prepared a Chapter 24 kernel for Pi 3 Model A+ with
`cargo xtask build rpi3`. The existing Pi 3 CPU/MMIO setup applies;
added firmware recognition for its GPIO29 active-high ACT LED.
Embedded init is included in `work/kernel8.img`.
Early `boot_trace` is off because it assumes Zero 2 W polarity.
The build, Clippy, and formatting checks pass.
The user then reported `Init launch skipped: Board has no supported
direct ACT GPIO`. Expanded detection to include the firmware's
3B+ compatible string, also GPIO29 active-high, and rebuilt the
normal payload. This addresses the shared device-tree identity;
the actual firmware compatible strings have not been captured.
The Pi 3 chainloader was also built with early tracing off and
remains at `work/chainloader8.img`.
The user confirmed the rebuilt payload works on the Pi 3 Model
A+: init launches and ACT blinks. This establishes physical
process execution and LED operation on that board. Zero 2 W LED
behavior remains unresolved. Both board-support and display-tree
updates are committed at the user's request; nothing was pushed.

Paused November 5 at the user's request. The original January 27
kernel also did not visibly light ACT. The microscope photo in
`/tmp/led.jpg` shows the intended component; there is no conclusive
visual diagnosis. Tomorrow the user plans a better microscope
inspection, diode testing, possibly direct LED powering, and
preparing another Pi. Chapter 24 sources have been restored;
no further code diagnosis or hardware testing is underway.
The commit drill rebuilt Chapter 24 kernel and boot-trace
chainloader images, replacing the historical test artifacts.

Important correction: the agent previously misidentified the LED
as the component between the USB sockets. An explicitly annotated
Zero 2 W photograph places ACT beside the camera connector,
immediately above the mounting hole next to the power USB port
(GPIO header at top, USB sockets at bottom). Earlier no-light
reports may have observed the wrong component. Ask the user to
check this actual LED with the already-built original payload
before drawing hardware-failure conclusions. Photo:
https://i.ebayimg.com/images/g/oxAAAOSw1DhnZA6H/s-l1600.jpg

History review also found the Jan 27 xtask drops `boot_trace`
during its second Cargo invocation, and checks launch success
rather than child exit status. The last original-kernel build
bypassed that wrapper and its enabled blink calls were verified.
The original boot sequence also blinks before filtering other
cores, which can cause races if they enter together. No GPIO
pin/address correction explaining the current symptom appeared
in the nearby February/March commits.

The user also saw no light with historical chainloader `e49ca847`.
Built the original regular kernel from `e47c1480` (January 27),
which introduced LED tracing, as the next chainload payload.
`work/kernel8.img` contains the original startup pattern 9 twice,
followed by stages 1-4 and Rust stage 8. Disassembly confirms
trace enable constants and calls; translation tables were patched
with that commit's host tool. No historical source was modified.

That commit's old xtask drops `boot_trace` during its copy step,
so the final artifact was built explicitly with:
`cargo build --locked -p mingo --release`
`--target aarch64-unknown-none-softfloat`
`--features bsp_rpi3,boot_trace`, followed by copying the raw ELF,
patching it with `tools/bin/translation_table_tool rpi3`, and
`rust-objcopy --strip-all -O binary` to `kernel8.img`.
SHA-256: `d4e3f3ae47eda3d0255e4d37baadf075a214996cab7c91d73e50a8f4c6aed887`.
The Chapter 24 stash `06bc7024` remains intact. Hardware testing
of this original kernel payload also found no visible LED light.

The historical LED-enabled chainloader also failed to light ACT.
Reviewed the user's top-level `config.txt`: no active LED/GPIO29
overrides, overlays, includes, or custom kernel filename. JTAG
is enabled on GPIO22-27, which does not select GPIO29. Explicit
GPIO directives are commented out. No culprit was identified;
`config.txt` was left unchanged.

November 5 historical test: Chapter 24 changes were stashed with
`--include-untracked` at the user's request. LED tracing originally
appeared in `e47c1480` in a regular Chapter 20 kernel. The first
historical Chapter 06 chainloader snapshot with that tracing is
`e49ca847`; this was built unchanged using:
`cargo build --locked --release --features bsp_rpi3,boot_trace`.
Then `rust-objcopy` produced `work/chainloader8.img` (12112 bytes).
Disassembly confirms enabled stage 1, 2, and 3 blink calls. Copy
it to the SD boot partition using the configured kernel filename.
The user will test it and retrieve `config.txt` to check pin
configuration. No source changes or commits were made in the
historical checkout. Generated artifacts may appear untracked
because the older ignore rules differ.

November 5: the user suspects the older SD bootstrap is affecting
LED behavior. Built the current Chapter 24 Zero 2 W chainloader
with `cargo xtask build rpiz2 --features chainloader,boot_trace`.
The output is `work/chainloader8.img` (2024 bytes). Disassembly
confirms enabled boot-stage blink calls. Copy it to the SD boot
partition under the filename selected by `config.txt` (normally
`kernel8.img`). Hardware testing is pending; the agent did not
write the card. Existing chainloader warnings remain.

The user reports correct GPIO function and level readbacks, but
no physical LED light. The user does not recall whether it ever
lit; the physical LED path remains unresolved.

At the user's request, boot debugging, the kernel diagnostic,
and init now share the raw GPIO implementation extracted from
`led_debug.rs`, in `kernel/src/_arch/aarch64/cpu/led.rs`. This
unconditional helper selects output mode, then writes SET/CLR.
Early debug passes a physical base; post-MMU callers pass the
mapped GPIO alias. Duplicate GPIO-driver diagnostics and init
MMIO writes were removed. The kernel still holds on, off, on
for one second each before loading init, logging `Kernel debug
ACT`. New unsafe boundaries have Safety/Need documentation;
the user explicitly requested reuse of the raw debug helper.

The shared implementation passes QEMU init execution and Pi 4
Clippy; Zero 2 W normal embedded and boot-trace chainloader
builds pass (the latter retains existing warnings). Physical
results also show no light with the shared debug helper.
The next hardware check enables `boot_trace` to exercise the
physical GPIO path before the MMU transition:
`cargo xtask build rpiz2 --features boot_trace`.
The existing BSP-conditional early helper now uses Pi 4 Model B
GPIO42 active-high; Zero 2 W remains GPIO29 active-low. Early
Pi 3-family tracing assumes Zero 2 W direct wiring. Changes
remain uncommitted.

## Earlier Chapter 24 task breakdown

The user confirmed real-hardware ELF loading on November 2.
Chapter 24 is `24-run-init`: implement the following incrementally,
with privileged access to kernel and hardware mappings. Its final
demonstration will blink the LED directly from `init`.

1. Prepare page backing, virtual mappings, and permission policy.
   Current work uses fallibly allocated, zero-padded 64 KiB pages,
   rejects segments sharing a page, and constructs inactive tables
   for the lower 1 GiB. TTBR1 kernel/MMIO aliases remain intact.
   No new unsafe code is introduced. Activation is deferred.
2. Allocate a process stack and construct the initial CPU context.
   Current work adds four zeroed RW/XN pages at the top of the
   lower 1 GiB, an unmapped guard immediately below, and a reserved
   range excluding ELF segments. `Process` owns its memory and an
   AArch64 context: entry PC, aligned stack-top SP, zero x0–x30,
   and saved status `0x3c5` (EL1h, DAIF masked). This remains
   inactive metadata; no registers or translation state change.
3. Enable the lower-address translation needed by `init`.
   Current work adds `Process::activate` and a core-bound owning
   guard. TTBR0 uses 64 KiB pages, T0SZ=34, and matching cacheable
   walk attributes. TTBR1 kernel/MMIO mappings are preserved.
   Drop disables aliases and restores the prior translation
   state before backing is released. Hardware AT/PAR inspection
   supports nontrapping translation/permission checks.
4. Launch `init` and blink the LED to demonstrate execution.
   Implemented: high-alias DC CVAU, low-alias IC IVAU, barriers,
   register restore, and nonreturning ERET to the process stack.
   The active guard is retained permanently. Init receives GPIO
   alias/pin/polarity in x0–x2 and directly blinks with 250 ms
   phases using the physical counter. Recognized hardware is
   Zero 2 W (GPIO29 active-low) and Pi 4 B (GPIO42 active-high).
   Pi 3 B uses firmware virtual GPIO, so unknown/unsupported
   wiring skips the blink launch rather than guessing a pin.

The user explicitly approved the scoped Step 3 and Step 4 unsafe
boundaries, including cache/context transfer and init GPIO MMIO.
Every new unsafe declaration/block has Safety and Need explanations.
All four implementation steps are complete; physical LED acceptance
remains pending. Preemption and scheduling remain later work.

The user subsequently reported that the hardware LED did not blink.
Before adding the requested kernel-LED-on diagnostic, we are
removing manual SD-card executable updates from the development
loop. `EMBEDDED_FS=1` now builds normal init, packages it into a
sparse exFAT image, and embeds it in the normal kernel upload.
No DEFLATE codec is used: the user requested omission of empty
space only. Sorted nonzero sector records are read in place;
omitted sectors return zeros, with no expanded disk allocation.
Current payload: 149,140 bytes for a 512 KiB logical image.
Logical capacity can grow to 64 MiB without allocating all of it
in the kernel. The embedded path is now the default in both xtask and Make.
The SD-card path is explicit, with no fallback between sources.

The kernel-LED-on diagnostic has not yet been added. Physical LED
behavior remains unresolved; QEMU only verifies the execution
and register-shaped-memory path.

EL0 execution would additionally need user mapping attributes
and lower-EL exception/IRQ handling. Current process descriptors
permit only EL1 access, and lower-EL traps still reach the default
panic handler.

Preemption, scheduling, userspace separation, and system calls
remain later milestones in [EXTENSION.md](EXTENSION.md).

## Validation

November 2 default/backport maintenance:

- The user authorized committing only the Chapter 23 backport and
  its display pin, leaving Chapter 24 process work uncommitted.
- Chapter 23 commit `e5a37b6e` adds the sparse filesystem and
  default embedded build path. Its init is still the original
  loop; no process mappings, context transfer, or LED code was
  backported. Chapter 22 is retained as an optional side-quest.
- Chapter 24 was advanced to that new base without changing its
  working files. A complete source snapshot, diff, and old refs
  are preserved in `.git/embedded-backport-2026-11-02/`.
- Both chapters pass default embedded builds, explicit SD-card
  selection, host tests, and QEMU boot/integration suites.
  Chapter 23 additionally passed both BSP Clippy/build checks
  and kernel docs. Its QEMU boot mounts the embedded image and
  reports the ELF entry/segments without launching it.
- xtask defaults tests cover embedded selection, the consumed
  `--sd-card` override, feature merging, and the chainloader
  exception. Plain Make defaults to embedded images; chainloader
  builds retain their independent bootstrap automatically.
- xtask now invalidates Make's build-configuration markers after
  writing a kernel variant. This fixes stale raw-ELF reuse when
  switching from an xtask chainloader build to a normal Make
  build; that sequence was tested in both chapters.

Sparse development-filesystem checks passed:

- Three host image tests: deterministic exFAT generation/read,
  read-only bounds, malformed record rejection, and omitted
  capacity reading as zeros. No new codec dependencies remain.
- Fifteen loader/backing tests, two rustdoc examples, xtask test,
  and Clippy for sparse image and both kernel BSPs.
- QEMU boot and all integration tests with EMBEDDED_FS=1: sparse
  image mount, ELF load, actual init execution, timer delay, and
  GPIO-shaped writes succeed.
- Embedded kernel builds for Zero 2 W and Pi 4, plus kernel docs.
- A reversible init-code change refreshes the image through the
  default Make target; restoring the code reproduces the original
  image bytes. Source switching produces a kernel with only the
  selected embedded or SD-card source string.

The user's primary hardware path is xtask. Use
`cargo xtask build rpiz2`: it builds init,
generates the image, and embeds it before building `kernel8.img`.
No separate preparation or SD-card copy is needed. The optional
Make wrapper is `make chainboot BSP=rpiz2`. Select SD explicitly
with `cargo xtask build rpiz2 --sd-card` or `EMBEDDED_FS=0`.
Direct Cargo builds require a preceding
`cargo xtask boot-image rpiz2`. QEMU init images and normal images
are isolated under `target/bootfs-qemu` and `target/bootfs`, with
separate executable build directories. None of this has been
uploaded to hardware by the agent; those changes were then
uncommitted.

November 2 Step 4 checks passed:

- Fifteen host tests, two rustdoc examples, and the xtask test.
- Kernel Clippy and normal kernel builds for both Pi families;
  Zero 2 W chainloader build and private-item kernel rustdoc.
- Normal init builds and strict Clippy for both CPU selections;
  the qemu_test variants also build and pass strict Clippy.
- QEMU boot executes the actual separately compiled Rust init
  after the previous memory/activation tests. It uses retained
  GPIO-shaped RAM and a trusted completion callback to verify
  output-mode configuration, both LED writes, low process SP,
  EL1 state, and masked exceptions. The fixture also uses the real
  physical-counter delay: its on/off cycle takes about 0.50 s.
  All five integration kernels
  still pass. QEMU does not prove physical LED behavior.
- Independent Step 4 review found no actionable cache, ERET,
  ownership, ABI, or alias bugs. Notes are in
  `work/target/step4-review.md`.

`cargo xtask test-init [board]` builds the QEMU fixture into
`target/init-qemu/<family>`, without overwriting the normal
`init/target` executable; a SHA-256 comparison across the test
run confirms the production artifact is unchanged. xtask test
builds and Make integration
tests prepare it before compiling the test kernel. Direct Cargo
test_build users must prepare the fixture first. Never copy the
qemu_test artifact to the physical card.

At the user's request, progress-report and Safety/Need rules were
merged into global `/home/bart/AGENTS.md` (also reached through
the `.codex/AGENTS.md` symlink); the temporary project copy was
removed. Chapter 24 and STATUS changes were uncommitted at that point.

November 2 Step 3 checks passed:

- Fifteen host tests, two rustdoc examples, strict host Clippy,
  Pi 3/Pi 4 kernel Clippy, formatting, and whitespace checks.
- Zero 2 W and Pi 4 kernel builds; private-item kernel rustdoc.
- QEMU boot and all five integration tests. New boot checks use
  AT/PAR for real translations and permission faults, assembly
  for owned low-alias reads/writes, and confirm the stack guard
  and kernel/MMIO mappings. They reject a second simultaneous
  activation and replace the first root with different physical
  backing at the same virtual address, then verify teardown
  restores TTBR0, TCR, TTBR1, and exception masks.
- An independent read-only review found no actionable Step 3
  issues under the current parked-core, kernel-execution-only
  constraints. Notes are in `work/target/activation-review.md`.

Real-hardware activation and process execution have not been
claimed or tested; the user previously confirmed hardware ELF
loading only. Global rules and current state are described above.

November 2 Step 2 checks passed:

- Fifteen host loader/backing/stack tests and two rustdoc examples.
- Strict host Clippy, Pi 3/Pi 4 kernel Clippy, formatting, and
  whitespace checks; public loader documentation generation.
- Zero 2 W and Pi 4 kernel builds.
- QEMU boot and all five integration tests. The boot check now
  verifies stack backing and RW/XN attributes, zeroed pages,
  unmapped guard boundaries, reserved-range rejection, and the
  initial context's PC, aligned SP, x0–x30, and saved EL1h status.

No new unsafe code or hardware-state changes were introduced.
Steps 1 and 2 were then uncommitted, pending user review.

November 2 Step 1 checks passed:

- Thirteen host loader/backing tests and two rustdoc examples.
- Strict Clippy for all host loader targets and kernel Clippy
  for Pi 3 and Pi 4; workspace formatting and diff checks.
- Zero 2 W and Pi 4 kernel builds.
- The Rust `init` build and host backing inspection: entry
  `0x2101a0`, two aligned pages.
- QEMU boot and all five integration tests. The new boot check
  verifies inactive mappings, physical backing, permissions,
  offsets, and a segment crossing the 512 MiB table boundary.

These checks validate preparation, not active process execution.
The pre-existing page-fault test intentionally reports a panic
and exits successfully when its expected diagnostics occur.

The October 29 review passed, before the history rewrite:

- Ten `program-image` host tests and two rustdoc examples.
- The `xtask` host test.
- The Rust `init` release build and loader inspection: entry
  `0x2101a0`, with two segments.
- Chapter 23 QEMU boot and all five integration tests.
- Chapter 23 Clippy for Pi 3 and Pi 4.

After the rewrite and the kernel-test repairs, all 25 executable
checks passed with Rust 1.99.0:

- Pi 3 and Pi 4 builds for Chapters 01–02: four checks.
- QEMU boot tests for Chapters 03–11: nine checks.
- QEMU boot/integration suites for Chapters 12–23: twelve checks.

Every chapter passed the parent-chain, source-scope, pin, and CI
YAML checks. The changed Rust files passed formatting checks.

The snapshot audit found only CI changes and two narrow classes
of repairs required by the wider executable checks:

- Chapter 12 qualifies its boot-test CPU helper.
- Chapters 14–21 update existing kernel-test exports and explicit
  unsafe blocks for Rust 2024. The user approved those syntax
  changes; they introduce no new unsafe operations.

At the recuration snapshot, other source content, host loader
tests, fixtures, and dependencies matched the pre-maintenance
tips. The old 228-check cleanup matrix in `HISTORY-MAP.md` is
historical evidence and was not rerun in full for this maintenance.

Subsequent Chapter 23 work enabled host loader tests in CI. Its
filesystem test generates `loader-test.elf` on a fresh in-memory
exFAT card, keeps loader reads write-protected, and removes and
flushes the file afterward. Cleanup also runs during assertion
unwinding. The test verifies deletion and image ownership after
filesystem teardown; no physical card is modified.

All ten loader tests and two rustdoc examples passed from a fresh
target directory without prebuilt ELF artifacts. Strict Clippy
for all loader targets and workspace formatting checks also passed.

QEMU test builds skip SD-card initialization and disk ELF loading
because the needed VideoCore mailbox service is unavailable.
Passing QEMU tests do not establish hardware ELF loading.

## Hardware and storage boundary

The previous handoff records successful Zero 2 W card
initialization, sector-zero reads and matching CRC, exFAT mount,
lookup/read of `123.txt`, and correct empty-slot reporting. It
also records use of `/dev/ttyUSB0` with `make chainboot`. Pi 3
and Pi 4 storage paths and physical OpenOCD/JTAG operation remain
unconfirmed. The user subsequently confirmed end-to-end hardware
ELF loading on November 2.

Storage remains blocking, single-sector PIO without DMA,
multi-block transfers, media monitoring, or general error
recovery. The write path exists but lacks on-card
destructive/power-loss testing; higher layers remain read-only.
SDUC/CSD v3 is deliberately unsupported. These are deferred work,
not prerequisites for the current read-only loader.

## Build and CI workflow

The supported board selectors are `rpiz2`, `rpi3`, and `rpi4`.
Zero 2 W uses the Pi 3 family. From `work/`:

```sh
cargo xtask build rpiz2
make clippy BSP=rpi3
make clippy BSP=rpi4
make test BSP=rpi3
make chainboot BSP=rpiz2
```

Build `init` from its own directory to apply its Cargo settings:

```sh
cd init
cargo build --release --features bsp_rpi3
```

Chapter CI runs on pushes/PRs without the inherited `master`
filter. That selector came from upstream's January 2020 workflow
and survived the later stable-test conversion. Chapters 01–02
build; 03–11 also run boot tests; 12–23 run boot and integration
tests. Obsolete early Ruby jobs were removed. Chapter 23 also runs
`cargo test --locked -p program-image`, using its generated,
temporary in-memory exFAT executable.

From Chapter 15, where `xtask` is introduced, use
`cargo xtask doc [board] [cargo doc args]`. The command has been
backported to Chapters 15–22; Chapter 23 inherits the same support.
Chapters 01–14 are unchanged.

The command defaults to Pi 3/Zero 2 W, selects `mingo` and the
AArch64 target, includes private items, and skips dependency docs.
Pass `--open` to open the docs. `make doc BSP=...` delegates to
that command with `--open`; additional features and Cargo arguments
are forwarded. Build artifacts and normal Cargo defaults are
preserved. The bare-URL warning is fixed from Chapter 15 onward.

The backport is folded into the Chapter 15 commit and propagated
through the later snapshots. Chapters 15–21 still each have one
commit; Chapters 22 and 23 retain five and three development
commits. Their rewritten tips are recorded in `HISTORY-MAP.md`.

All eight backported chapters passed six checks apiece: xtask
tests, strict Clippy, workspace formatting, default docs, Zero 2 W
docs, and Pi 4 docs through `make doc`. Rustdoc warnings were denied
and both browser-opening paths were verified at each chapter.
Earlier chapter refs, pins, and contents were checked unchanged;
the snapshot diffs are limited to the four documentation files.

Previous tips are preserved locally under
`archive/2026-10-29-pre-doc-backport/*`, with a verified bundle at
`.git/doc-backport/before.bundle`. The user subsequently published
the chapter tips; their recorded `origin` refs match locally.

## Kernel test unsafe investigation

Investigation only: no kernel-test refactoring was implemented.

- The symbol test's unsafe function signature is redundant; its
  body uses safe APIs. Several other tests have unnecessarily
  broad unsafe blocks around safe assertions.
- A shared entry macro and minimal boot setup could leave ordinary
  test bodies safe while retaining the existing harness-free
  Cargo/QEMU workflow. Setup must enforce once-only, single-core
  initialization with valid mappings/vectors and masked IRQs.
- The exported entry still needs its linker contract, and the SVC
  test still needs architecture support. Centralizing those
  obligations does not eliminate the underlying unsafe boundary.
  Preserve the nested call that tests link-register restoration.
- The deliberate page-fault `read_volatile` violates Rust's
  documented requirement that volatile accesses must not trap.
  Plan a reviewed architecture fault-injection helper rather than
  hiding that read in a safe wrapper. This remains unfixed.

## Preservation and working rules

Before rewriting, all 23 chapter tips and `main` were preserved
under local `archive/2026-10-29-pre-recuration/*` branch refs. A
verified recovery bundle and the original handoff note are in
`.git/recuration-2026-10-29/`. This bundle is local to this
checkout; the earlier independent recovery artifacts remain
documented in `HISTORY-MAP.md`.

- Never push without explicit permission. For future history
  rewrites, publish chapter updates before publishing their pins.
- Never commit unrelated work without an explicit request.
- Agent commit subjects start with a lowercase past-tense verb
  and include AI attribution.
- Do not add unsafe code without explicit approval.
- Preserve untracked research notes and unrelated user changes.
