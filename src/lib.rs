//! User support library for Hubris.
//!
//! This crate provides Rust wrappers for most kernel interfaces, with a
//! particular focus on syscalls. Every Hubris task depends on this crate (or a
//! similar one implementing the same stuff), so it's designed to be fairly
//! minimal. In particular, `userlib` is designed to not depend on any
//! application configuration state.
//!
//! Routines in this crate are also designed to avoid `panic!` where possible.
//!
//! # Syscalls
//!
//! Syscalls are represented by Rust functions whose names begin with `sys_`.
//! Some Hubris kernel syscalls are represented here by multiple functions to
//! make things easier --- for example, the multi-function configurable syscall
//! [`sys_recv`] can be used more easily as [`sys_recv_open`] and
//! [`sys_recv_notification`].
//!
//! Syscalls are being added to this crate as they get used, so some unusual
//! syscalls defined in the Hubris ABI may be missing. This is likely not a
//! deliberate design choice, so, patches welcome.
//!
//! The full set of implemented syscalls and variants is:
//!
//! - [`sys_borrow_info`]
//! - [`sys_borrow_read`]
//! - [`sys_borrow_write`]
//! - [`sys_get_timer`]
//! - [`sys_irq_control`]
//!   - Variant: [`sys_irq_control_clear_pending`]
//!   - Variant: [`sys_enable_irq`]
//!   - Variant: [`sys_enable_irq_and_clear_pending`]
//!   - Variant: [`sys_disable_irq`]
//!   - Variant: [`sys_disable_irq_and_clear_pending`]
//! - [`sys_irq_status`]
//! - [`sys_panic`]
//! - [`sys_post`]
//! - [`sys_recv`]
//!   - Variant: [`sys_recv_msg`]
//!   - Variant: [`sys_recv_open`]
//!   - Variant: [`sys_recv_msg_open`]
//!   - Variant: [`sys_recv_notification`]
//!   - Wrapper: [`halt`]
//! - [`sys_refresh_task_id`]
//! - [`sys_reply`]
//! - [`sys_reply_fault`]
//! - [`sys_send`]
//!   - Variant: [`sys_send_to_kernel`]
//!   - Wrapper: [`send_with_retry_on_death`]
//! - [`sys_set_timer`]
//!   - Wrapper: [`set_timer_relative`]
//!   - Wrapper: [`sleep_until`]
//!   - Wrapper: [`sleep_for`]
//!
//! # Panic support
//!
//! `userlib` provides the Rust `panic_handler` that allows tasks to panic. The
//! handler is chosen by one of three mutually exclusive features, which should
//! only be set in top-level task executables (and not in libraries):
//!
//! - `panic-messages` (the default) registers the full panic handler, which
//!   formats the panic message together with its file and line and reports them
//!   to the supervisor. This is what most tasks want.
//!
//! - `panic-no-messages` registers a minimal handler that reports the fixed
//!   string `"PANIC"` instead of the real message. This omits the
//!   message-formatting machinery (integer formatting, `Display`/`Debug` impls,
//!   and so on, unless used elsewhere), saving considerable flash space at the
//!   cost of making debugging annoying.
//!
//! - `panic-never` disallows panics outright: any `panic!` that the compiler
//!   cannot prove unreachable becomes an **error at link time.** This keeps
//!   panics from creeping into tasks that don't want them. (Currently,
//!   _locating_ an offending panic is kind of a pain.)
//!
//! Enabling more than one of these is a compile error. Because `panic-messages`
//! is a default feature, selecting a different one requires turning off default
//! features first (e.g. `default-features = false`).
//!
//! If you want to provide your own `panic_handler` (in the task or another
//! crate), enable *none* of these features. With no panic feature set, userlib
//! registers no handler and leaves it to you.
//!
//! # Startup code
//!
//! This crate provides the initial `_start` routine responsible for setting up
//! the environment for Rust code in your task. This is controlled by a feature:
//!
//! - `startup` (enabled by default) provides the `_start` routine, which
//!   initializes the `.data` and `.bss` sections and then calls the task's
//!   `main`. Most tasks want this, and it should appear as if by magic. Disable
//!   this feature (by turning off default features) if the task, or another
//!   crate, needs to provide its own `_start` and entry sequence.
//!
//! # Missing from this crate
//!
//! In the interest of keeping this crate minimal, some APIs you might expect
//! are missing.
//!
//! - KIPCs: since they're expected to only be used by the supervisor task,
//!   they're in the separate `kipc` crate.
//! - Named notification bit access: see the `hubris-notifications` crate.
//! - Task introspection, task count: see the `hubris-num-tasks` crate.
//! - Task slots, accessing tasks by name: see the `hubris-task-slots` crate.

#![no_std]

use core::cell::Cell;
use core::marker::PhantomData;
use core::mem::MaybeUninit;

/// Syscall numbers, defined in the Hubris kernel ABI.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Sysnum {
    Send = 0,
    Recv = 1,
    Reply = 2,
    SetTimer = 3,
    BorrowRead = 4,
    BorrowWrite = 5,
    BorrowInfo = 6,
    IrqControl = 7,
    Panic = 8,
    GetTimer = 9,
    RefreshTaskId = 10,
    Post = 11,
    ReplyFault = 12,
    IrqStatus = 13,
}

impl core::fmt::Display for Sysnum {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            Sysnum::Send => "send",
            Sysnum::Recv => "recv",
            Sysnum::Reply => "reply",
            Sysnum::SetTimer => "set_timer",
            Sysnum::BorrowRead => "borrow_read",
            Sysnum::BorrowWrite => "borrow_write",
            Sysnum::BorrowInfo => "borrow_info",
            Sysnum::IrqControl => "irq_control",
            Sysnum::Panic => "panic",
            Sysnum::GetTimer => "get_timer",
            Sysnum::RefreshTaskId => "refresh_task_id",
            Sysnum::Post => "post",
            Sysnum::ReplyFault => "reply_fault",
            Sysnum::IrqStatus => "irq_status",
        };
        f.write_str(s)
    }
}

impl TryFrom<u32> for Sysnum {
    type Error = ();

    fn try_from(x: u32) -> Result<Self, Self::Error> {
        match x {
            0 => Ok(Self::Send),
            1 => Ok(Self::Recv),
            2 => Ok(Self::Reply),
            3 => Ok(Self::SetTimer),
            4 => Ok(Self::BorrowRead),
            5 => Ok(Self::BorrowWrite),
            6 => Ok(Self::BorrowInfo),
            7 => Ok(Self::IrqControl),
            8 => Ok(Self::Panic),
            9 => Ok(Self::GetTimer),
            10 => Ok(Self::RefreshTaskId),
            11 => Ok(Self::Post),
            12 => Ok(Self::ReplyFault),
            13 => Ok(Self::IrqStatus),
            _ => Err(()),
        }
    }
}

/// Number of (high order) bits in a task ID that are used to indicate
/// generation.
pub const GEN_BITS: u32 = 6;

/// A handle to an instance of a task.
///
/// `TaskId`s consist of two parts, a _task index_ and a _generation number._
/// The task index permanently designates a task in the application, while the
/// generation number is revved each time the task restarts.
///
/// We use the combination of both index and generation when interacting with
/// other tasks, to make it easier to detect when a peer has restarted during
/// the interaction. Generally, an operation applied to the wrong `TaskId` will
/// produce a `TaskDeath` error, which contains the peer's _new_ generation in
/// case you'd like to update your `TaskId` (by calling
/// [`TaskId::with_generation`].
#[derive(Copy, Clone, Debug, Hash, Eq, PartialEq)]
pub struct TaskId(u16);

impl TaskId {
    /// The fake `TaskId` assigned to the kernel in the Hubris ABI.
    ///
    /// This is used as a "sender" for "messages" that are really kernel
    /// notifications, as well as a destination for the KIPC interface (see the
    /// `kipc` crate for details).
    pub const KERNEL: TaskId = Self(!0);

    /// Number of (low order) bits in a task ID used to represent task index,
    /// rather than generation number.
    pub const INDEX_BITS: u32 = 16 - GEN_BITS;

    /// Derived mask of the index bits portion.
    pub const INDEX_MASK: u16 = (1 << Self::INDEX_BITS) - 1;

    /// Creates a `TaskId` binary representation from an index and generation.
    ///
    /// If you find yourself passing a generation of zero, see [`TaskId::gen0`].
    ///
    /// Note that this can produce a `TaskId` that is not legal in the current
    /// application, such as one with a really large bogus index. This is fine
    /// until you use it. To reduce this risk, see the `hubris_task_slots` crate
    /// for a way to avoid hardcoding task indices in your code, or (if they
    /// really must be dynamic) the `hubris_num_tasks` crate for validating
    /// them.
    pub const fn new(task_index: u16, generation: Gen) -> Self {
        Self((task_index & Self::INDEX_MASK) | ((generation.0 as u16) << Self::INDEX_BITS))
    }

    /// Produces a `TaskId` for the given index, with generation zero.
    ///
    /// This is usually a good place to start; on the first use, the kernel will
    /// hand back the _correct_ generation if it's wrong.
    pub const fn gen0(task_index: u16) -> Self {
        Self::new(task_index, Gen::DEFAULT)
    }

    /// Derives a new `TaskId` with the same index as `self` but an altered
    /// `generation`.
    pub const fn with_generation(self, generation: Gen) -> Self {
        Self::new(self.task_index(), generation)
    }

    /// Extracts the task index from this `TaskId`.
    pub const fn task_index(self) -> u16 {
        self.0 & Self::INDEX_MASK
    }

    /// Extracts the generation from this `TaskId`.
    pub const fn generation(self) -> Gen {
        Gen((self.0 >> Self::INDEX_BITS) as u8)
    }

    /// Derives a new `TaskId` with the same index as `self` and the next
    /// generation number (wrapping modulo `1 << GEN_BITS`).
    pub const fn next_generation(self) -> Self {
        Self::new(self.task_index(), self.generation().next())
    }
}

/// In case you need to create a `TaskId` from its bitwise representation in the
/// Hubris ABI, here you go.
impl From<TaskId> for u16 {
    fn from(tid: TaskId) -> u16 {
        tid.0
    }
}

/// A generation number for a task.
///
/// This represents the generation number used in IPCs and `TaskId`s, which is a
/// truncation of the kernel's true generation number for a task. The generation
/// number is [`GEN_BITS`] long.
///
/// Currently, this type is opaque and is only useful for extracting from
/// `TaskId`s and comparing, but we could change this if desired.
#[derive(Copy, Clone, Debug, Hash, Eq, PartialEq, Default)]
#[repr(transparent)]
pub struct Gen(u8);

impl Gen {
    /// The starting generation for tasks, in `const` form.
    pub const DEFAULT: Self = Self(0);

    /// Returns the next generation number, wrapping modulo `1 << GEN_BITS`.
    pub const fn next(self) -> Self {
        const MASK: u8 = ((1u16 << GEN_BITS) - 1) as u8;
        Self(self.0.wrapping_add(1) & MASK)
    }
}

impl From<u8> for Gen {
    fn from(x: u8) -> Self {
        Self(x)
    }
}

impl From<Gen> for u8 {
    fn from(x: Gen) -> Self {
        x.0
    }
}

/// A reference to memory being loaned to the recipient of an IPC.
///
/// IPCs generated using the `sys_send` function take a table of leases. For the
/// duration of the send, the recipient has access to the caller's memory
/// described by those leases.
///
/// Each lease refers to a specific range of bytes in the address space, plus
/// some attributes (currently just read and write flags).
///
/// Normally, an IPC code generator will do this for you, but if you'd like to
/// do it manually: create each `Lease` using [`Lease::read_only`],
/// [`Lease::read_write`], or [`Lease::write_only`], and place them in an array
/// for `sys_send`.
///
/// Since a `Lease` borrows the memory in the Rust sense of the term "borrow,"
/// the task that creates a `Lease` must drop it before it can access the loaned
/// memory again, at least for writable leases.
#[derive(Debug)]
#[repr(transparent)]
pub struct Lease<'a> {
    inner: AbiLease,
    _marker: PhantomData<&'a mut ()>,
}

impl<'a> Lease<'a> {
    /// Creates a `Lease` that gives its recipient the ability to read `data`.
    pub fn read_only(data: &'a [u8]) -> Self {
        Self {
            inner: AbiLease {
                attributes: LeaseAttributes::READ,
                base_address: data.as_ptr(),
                length: data.len(),
            },
            _marker: PhantomData,
        }
    }

    /// Creates a `Lease` that gives its recipient the ability to read and write
    /// `data`.
    pub fn read_write(data: &'a mut [u8]) -> Self {
        Self {
            inner: AbiLease {
                attributes: LeaseAttributes::READ | LeaseAttributes::WRITE,
                base_address: data.as_mut_ptr(),
                length: data.len(),
            },
            _marker: PhantomData,
        }
    }

    /// Creates a `Lease` that gives its recipient the ability to write `data`,
    /// but not read it.
    pub fn write_only(data: &'a mut [u8]) -> Self {
        Self {
            inner: AbiLease {
                attributes: LeaseAttributes::WRITE,
                base_address: data.as_mut_ptr(),
                length: data.len(),
            },
            _marker: PhantomData,
        }
    }

    /// Creates a lease that borrows `data` but grants no access to it. This is
    /// weird and rarely useful, but it's included for symmetry and to make the
    /// code generator easier.
    pub fn no_access(data: &'a [u8]) -> Self {
        Self {
            inner: AbiLease {
                attributes: LeaseAttributes::empty(),
                base_address: data.as_ptr(),
                length: data.len(),
            },
            _marker: PhantomData,
        }
    }
}

impl<'a> From<&'a [u8]> for Lease<'a> {
    fn from(x: &'a [u8]) -> Self {
        Self::read_only(x)
    }
}

impl<'a> From<&'a mut [u8]> for Lease<'a> {
    fn from(x: &'a mut [u8]) -> Self {
        Self::read_write(x)
    }
}

bitflags::bitflags! {
    /// Collection of attribute flags for a `Lease`.
    #[derive(Copy, Clone, Debug, Eq, PartialEq)]
    #[repr(transparent)]
    pub struct LeaseAttributes: u32 {
        const READ = 1 << 0;
        const WRITE = 1 << 1;

        const _ = !0;
    }
}

bitflags::bitflags! {
    /// Bitflags passed into the `IRQ_CONTROL` syscall.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    #[repr(transparent)]
    pub struct IrqControlArg: u32 {
        /// Enables the interrupt if present, disables if not present.
        const ENABLED = 1 << 0;
        /// If present, requests that any pending instance of this interrupt be
        /// cleared.
        const CLEAR_PENDING = 1 << 1;
    }
}

bitflags::bitflags! {
    /// Bitflags representing the status of interrupts mapped to a notification
    /// mask, returned by [`sys_irq_status`].
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    #[repr(transparent)]
    pub struct IrqStatus: u32 {
        /// If 1, this interrupt is enabled.
        const ENABLED = 1 << 0;
        /// If 1, an IRQ is currently pending for this interrupt.
        const PENDING = 1 << 1;
        /// If 1, a notification has been posted for this interrupt.
        const POSTED = 1 << 2;
    }
}

/// Internal `Lease` memory layout, defined by the Hubris kernel ABI.
#[derive(Debug)]
#[repr(C)]
struct AbiLease {
    /// Attributes of the lease.
    attributes: LeaseAttributes,
    /// Starting address of memory (modeled as a `*const` here though the memory
    /// may be held mutably).
    base_address: *const u8,
    /// Number of bytes in the lease.
    length: usize,
}

// The `AbiLease` type is fundamental to the ABI! We very much want to ensure
// that it never breaks. This const assert checks that.
#[cfg(target_pointer_width = "32")]
const _ENSURE_32BIT_ABI_UNCHANGED: () = const {
    use core::mem;
    // The size is correct
    assert!(mem::size_of::<AbiLease>() == 12);
    // The align is correct
    assert!(mem::align_of::<AbiLease>() == 4);
    // The offset of all fields are unchanged
    assert!(mem::offset_of!(AbiLease, attributes) == 0);
    assert!(mem::offset_of!(AbiLease, base_address) == 4);
    assert!(mem::offset_of!(AbiLease, length) == 8);
};

/// Response code returned from most syscalls.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct ResponseCode(pub u32);

impl ResponseCode {
    /// The `ResponseCode` used to indicate success.
    pub const SUCCESS: Self = Self(0);
}

impl From<ResponseCode> for u32 {
    fn from(value: ResponseCode) -> Self {
        value.0
    }
}

/// Error used in syscalls to indicate that the peer has restarted since you
/// last checked.
///
/// You can update your record of the peer's generation using
/// [`TaskDeath::new_generation`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TaskDeath {
    now: Gen,
}

impl TaskDeath {
    pub fn new_generation(self) -> Gen {
        self.now
    }
}

/// Error used in the `TryFrom<ResponseCode>` impl for `TaskDeath`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NotADeadCode;

impl TryFrom<ResponseCode> for TaskDeath {
    type Error = NotADeadCode;
    fn try_from(rc: ResponseCode) -> Result<Self, Self::Error> {
        if rc.0 & 0xFFFF_FF00 == 0xFFFF_FF00 {
            Ok(TaskDeath {
                now: Gen(rc.0 as u8),
            })
        } else {
            Err(NotADeadCode)
        }
    }
}

pub enum MessageOrNotification<'a> {
    Message(Message<'a>),
    Notification(u32),
}

/// Bitmask representing notifications from the kernel.
///
/// The raw notification bits are available via [`Self::get_raw_bits`], while
/// the higher-level methods make it harder to misuse notifications in the
/// presence of spurious wakeups.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(transparent)]
pub struct NotificationBits(u32);

impl NotificationBits {
    /// Wraps a raw `u32` notification bitmask.
    #[inline]
    pub const fn new(bits: u32) -> Self {
        Self(bits)
    }

    /// Returns the raw notification bitmask.
    #[inline]
    pub const fn get_raw_bits(&self) -> u32 {
        self.0
    }

    /// Checks if a condition signaled by notification bits holds.
    ///
    /// The `cond` function should verify the underlying condition, and as an
    /// optimization will only be called if any bits set in `mask` are also set
    /// in `self`. This double-check is important because notification bits can
    /// potentially be set even if the underlying condition is not true, such
    /// as with extra pended interrupts or inter-task use of [`sys_post`].
    ///
    /// If you find yourself passing `|| true` here, see
    /// [`Self::check_notification_mask`].
    #[inline]
    pub fn check_condition<F: FnOnce() -> bool>(&self, mask: u32, cond: F) -> bool {
        self.check_notification_mask(mask) && cond()
    }

    /// Checks whether any bit in the given notification mask is active.
    ///
    /// Notifications may occur spuriously; it is recommended to use
    /// [`Self::check_condition`] instead if there is a way to verify that the
    /// event has actually occurred.
    #[inline]
    pub const fn check_notification_mask(&self, mask: u32) -> bool {
        (self.0 & mask) != 0
    }

    /// Checks whether a timer appears to have gone off, because `timer_mask`
    /// is set and the kernel timer is no longer armed.
    #[inline]
    pub fn has_timer_fired(&self, timer_mask: u32) -> bool {
        self.check_condition(timer_mask, || sys_get_timer().alarm.is_none())
    }
}

impl From<u32> for NotificationBits {
    #[inline]
    fn from(bits: u32) -> Self {
        Self(bits)
    }
}

impl From<NotificationBits> for u32 {
    #[inline]
    fn from(bits: NotificationBits) -> Self {
        bits.0
    }
}

/// Information about a received message.
#[derive(Debug)]
pub struct Message<'a> {
    /// The ID of the task that sent this message. This will not be
    /// [`TaskId::KERNEL`] unless you fabricate it yourself.
    pub sender: TaskId,
    /// The operation code the sender requests.
    pub operation: u16,
    /// A reference to the subset of the buffer passed to `sys_recv` that
    /// contains the sender's message, if it fit in the buffer. If the sender's
    /// message was too long, this is `Err(Truncated)` instead.
    pub data: Result<&'a [u8], Truncated>,
    /// The number of bytes the sender has alloted to receive our response.
    pub reply_capacity: usize,
    /// The number of leases the sender has furnished. (Note that this tells us
    /// nothing about the access the leases actually permit; for that, see the
    /// [`sys_borrow_info`] syscall.
    pub lease_count: usize,
}

/// Error type used with [`Message`] to indicate that a message wouldn't fit
/// in our buffer.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Truncated;

/// Information about a task's timer.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TimerSettings {
    /// Current timestamp, in kernel ticks since restart.
    pub now: u64,
    /// Task's alarm, if configured. If the alarm is set, this will contain
    /// `Some((deadline, notification))`, indicating that at kernel time
    /// `deadline` the kernel will post `notification` to the task.
    pub alarm: Option<(u64, u32)>,
}

/// Information about borrowed memory, provided by a lease from a sending task.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BorrowInfo {
    /// Our access to the memory.
    pub atts: LeaseAttributes,
    /// Number of bytes available.
    pub len: usize,
}

/// Error type used in IPC servers to trigger the [`sys_reply_fault`] syscall,
/// inducing a panic in a client.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ReplyFaultReason {
    /// The message indicated some operation number that is unknown to the
    /// server -- which almost certainly indicates that the client intended the
    /// message for a different kind of server.
    UndefinedOperation = 0,
    /// The message sent by the client had the wrong size to even attempt
    /// parsing by the server -- either too short or too long. (Because most
    /// messages are fixed size, it currently doesn't seem useful to distinguish
    /// between too-short and too-long.)
    BadMessageSize = 1,
    /// The server attempted to parse the message, and couldn't. This may
    /// indicate an enum with an illegal value, or a more nuanced error on
    /// operations that use serde encoding.
    BadMessageContents = 2,
    /// The client did not provide the leases required for the operation, or
    /// provided them with the wrong attributes.
    BadLeases = 3,
    /// The client did not provide a reply buffer large enough to receive the
    /// server's reply, despite this information being implied by the IPC
    /// protocol.
    ReplyBufferTooSmall = 4,

    /// Application-defined: The client attempted to operate on a resource that
    /// is not available to them due to mandatory access control or other type
    /// of access validation.
    AccessViolation = 5,
}

impl TryFrom<u32> for ReplyFaultReason {
    type Error = ();

    fn try_from(x: u32) -> Result<Self, Self::Error> {
        match x {
            0 => Ok(Self::UndefinedOperation),
            1 => Ok(Self::BadMessageSize),
            2 => Ok(Self::BadMessageContents),
            3 => Ok(Self::BadLeases),
            4 => Ok(Self::ReplyBufferTooSmall),
            5 => Ok(Self::AccessViolation),
            _ => Err(()),
        }
    }
}

/// Requests that the CPU spin waiting for an interrupt, if possible.
///
/// Generally, this function is only useful to one task in the system, the idle
/// task. But it's included here to make portability easier.
///
/// Note that this is _not_ a yield operation! On most processors, this function
/// will starve any lower-priority tasks until an interrupt arrives. This
/// behavior can be useful for reducing the response latency to such an
/// interrupt, but should be used with caution. Treat it like a `loop {}`.
pub fn idle() {
    ArchImpl::idle();
}

///////////////////////////////////////////////////////////////////////////////
// Architecture-specific syscall entry points

mod arch;
use arch::{Arch, ArchImpl};

#[cfg(all(feature = "critical-section", target_os = "none"))]
pub mod critical_section;

/// Stops the current task with a panic message.
///
/// This induces a fault in the current task, causing a notification to the
/// supervisor. The panic message provided is available to the supervisor and
/// debug tools, but is not interpreted by the kernel itself. The message should
/// normally be UTF-8 but, in practice, may contain a truncated final UTF-8 byte
/// sequence due to space constraints.
#[inline(always)]
pub fn sys_panic(msg: &[u8]) -> ! {
    ArchImpl::panic(msg)
}

/// Sends a function-call-style synchronous IPC, blocking for a response.
///
/// This sends a message to the task identified by `target`. The message is
/// marked with an operation code (`operation`) and carries an arbitrary byte
/// payload (`outgoing`). When `target` decides to reply, the reply will be
/// written into a buffer set aside for the purpose (`incoming`).
///
/// While the IPC is outstanding, the caller is granted access to a set of
/// regions of memory in the calling task (`leases`) through the borrow
/// syscalls.
///
/// On success, returns a pair of `(response_code, reply_length)`, giving the
/// server-generated response code and the number of bytes written into
/// `incoming` as a reply. `reply_length` is guaranteed by the kernel to be less
/// than or equal to `incoming.len()`, so it is safe to use it to slice
/// `incoming` without bounds checks by doing
/// `incoming.get_unchecked_mut(..reply_length)`.
///
/// # Errors
///
/// If `target` has the wrong generation number for the recipient, this returns
/// `Err(TaskDeath)`. This can also occur if the generation number is correct,
/// but the server crashes while preparing the response. There is currently no
/// way for you to distinguish these two cases, because nobody's asked for it.
///
/// # Panics
///
/// This call has no inherent panics, but the server being contacted is allowed
/// to force a panic in your task using [`sys_reply_fault`]. To avoid this, make
/// sure messages are valid, following whatever rules the server specifies in
/// its interface.
#[inline(always)]
pub fn sys_send(
    target: TaskId,
    operation: u16,
    outgoing: &[u8],
    incoming: &mut [u8],
    leases: &[Lease<'_>],
) -> Result<(ResponseCode, usize), TaskDeath> {
    ArchImpl::send(target, operation, outgoing, incoming, leases)
}

/// Convenience wrapper for [`sys_send`] for generating KIPCs.
///
/// Since the kernel cannot restart, this avoids the code related to the
/// `TaskDeath` error and simplifies callers.
///
/// As with `sys_send`, the kernel guarantees that the `usize` returned is less
/// than or equal to `incoming.len()`, making it safe to use it to slice
/// `incoming` without checks.
#[inline(always)]
pub fn sys_send_to_kernel(
    operation: u16,
    outgoing: &[u8],
    incoming: &mut [u8],
    leases: &[Lease<'_>],
) -> (ResponseCode, usize) {
    ArchImpl::send_to_kernel(operation, outgoing, incoming, leases)
}

/// Receives a message from a waiting caller.
///
/// This finds a task waiting to send a message to the current task. The
/// caller's message is copied into `incoming`, and metadata about the message
/// is returned in a [`Message`] (wrapped in a [`MessageOrNotification`].
///
/// If `notification_mask` is not zero, and the current task has any pending
/// notifications, those notifications will be returned instead, using
/// [`MessageOrNotification::Notification`].
///
/// The `from` argument controls open vs closed receive. If `from` is `None`,
/// messages from any caller are accepted in priority order, so the returned
/// message will be the one from the highest-priority waiting task. If `from` is
/// `Some(t)`, only messages from `t` will be accepted. Notifications that pass
/// the `notification_mask` are always accepted. (If `t` is `TaskId::KERNEL`,
/// *only* notifications are accepted.)
///
/// # More convenient alternatives
///
/// This is the Swiss Army Chainsaw receive operation. It can do anything and is
/// difficult to hold correctly. Use `sys_recv` when you want to make decisions
/// about the behavior _dynamically:_
///
/// - Changing the notification mask depending on state.
/// - Switching between open and closed receive.
///
/// That's pretty rare in practice. If you don't need those features, consider
/// these alternatives, which are essentially convenience wrappers:
///
/// - [`sys_recv_msg`]: masks notifications. Unlike calling `sys_recv` with a
///   `notification_mask` of 0, `sys_recv_msg` doesn't make you write an
///   unreachable `Notification` case.
///
/// - [`sys_recv_open`]: accepts messages from any caller. This eliminates the
///   failure path that returns `TaskDeath`, saving you from needing to handle
///   it.
///
/// - [`sys_recv_msg_open`]: combines both of the above, for cases where you
///   don't want notifications and aren't picky about who's sending.
///
/// - [`sys_recv_notification`]: listens _only_ for notifications, leaving
///   messages queued. Very handy for waiting for interrupts only.
///
/// # Errors
///
/// If `from` is `Some(t)` and `t` has the wrong generation number --- or the
/// task described by `t` restarts while this task is blocked in `sys_recv` ---
/// this function returns `Err(TaskDeath)` to ensure that you don't wind up
/// waiting forever for a message that cannot arrive.
///
/// This call can only fail in closed receive mode, which is one of the reasons
/// why open receives are easier using [`sys_recv_open`] and kin.
#[inline(always)]
pub fn sys_recv(
    incoming: &mut [MaybeUninit<u8>],
    notification_mask: u32,
    from: Option<TaskId>,
) -> Result<MessageOrNotification<'_>, TaskDeath> {
    ArchImpl::recv(incoming, notification_mask, from)
}

/// Convenience wrapper for `sys_recv` for the case where you know, statically,
/// that you don't care about notifications.
///
/// This is logically equivalent to `sys_recv(incoming, 0, from)`, but without
/// making you deal with the `Notification` case.
#[inline(always)]
pub fn sys_recv_msg(
    incoming: &mut [MaybeUninit<u8>],
    from: Option<TaskId>,
) -> Result<Message<'_>, TaskDeath> {
    ArchImpl::recv_msg(incoming, from)
}

/// Convenience wrapper for `sys_recv` for the case where you know, statically,
/// that any sender is fine.
///
/// This is logically equivalent to `sys_recv(incoming, notification_mask,
/// None)`, but without the code for handling errors in closed receive.
#[inline(always)]
pub fn sys_recv_open(
    incoming: &mut [MaybeUninit<u8>],
    notification_mask: u32,
) -> MessageOrNotification<'_> {
    ArchImpl::recv_open(incoming, notification_mask)
}

/// Convenience wrapper for `sys_recv` for the case where you know, statically,
/// that any sender is fine and you're not interested in notifications.
///
/// This is logically equivalent to `sys_recv(incoming, 0, None)`, but without
/// the code for handling errors in closed receive, and without making you deal
/// with the `Notification` return case.
#[inline(always)]
pub fn sys_recv_msg_open(incoming: &mut [MaybeUninit<u8>]) -> Message<'_> {
    ArchImpl::recv_msg_open(incoming)
}

/// Convenience wrapper for `sys_recv` for the case where code only cares about
/// notifications, and does _not_ want to receive IPCs.
///
/// This is logically equivalent to `sys_recv(&mut [], notification_mask,
/// Some(TaskId::KERNEL))`, but is implemented without any of the code related
/// to error checking or message handling.
#[inline(always)]
pub fn sys_recv_notification(notification_mask: u32) -> u32 {
    ArchImpl::recv_notification(notification_mask)
}

/// Replies to a previously received message, unblocking the sender.
///
/// This unblocks `sender` by delivering the response code `code`, and copying
/// the contents of `message` into the sender's provided incoming message
/// buffer.
///
/// Reply is a fire-and-forget operation in Hubris, so this doesn't return an
/// error code if `sender` has been forceably restarted after sending the
/// message. In practice, servers wind up ignoring that fact.
#[inline(always)]
pub fn sys_reply(sender: TaskId, code: ResponseCode, message: &[u8]) {
    ArchImpl::reply(sender, code, message)
}

/// Replies to a previously received message by inducing a fault in the sender.
///
/// This delivers a synthetic (kernel-induced) fault in the task `sender`,
/// carrying `reason`. This operation is used to add protocol-specific
/// preconditions to IPC interactions. Common reasons to use reply-fault
/// include...
///
/// - Sender sent a message that is much too big or small for the protocol.
/// - Sender sent a bogus message that the server cannot decode.
/// - Sender did not provide enough space for a reply in the protocol.
/// - Sender included the wrong number of leases.
///
/// This also provides a way to implement protocol-specific access control.
/// Since the kernel always gives the server the sender's real `TaskId`, the
/// server can check it against a list of tasks permitted to perform any
/// given operation. If a task exceeds its permissions, the server can deliver
/// a fault with [`ReplyFaultReason::AccessViolation`].
#[inline(always)]
pub fn sys_reply_fault(sender: TaskId, reason: ReplyFaultReason) {
    ArchImpl::reply_fault(sender, reason)
}

/// Configures the calling task's kernel timer.
///
/// This sets the enable bit, deadline, and notification bitmask associated with
/// the task's timer. If `deadline` is `None`, the timer is disabled. If
/// `deadline` is `Some(t)`, the timer is enabled and set to go off at kernel
/// time `t`. (If `t` is the current time, or is in the past, the timer triggers
/// immediately.)
///
/// Either way, the timer is configured to post `bitmask` to the task's
/// notification bits when it triggers.
#[inline(always)]
pub fn sys_set_timer(deadline: Option<u64>, bitmask: u32) {
    ArchImpl::set_timer(deadline, bitmask)
}

/// Reads the calling task's kernel timer state.
///
/// This returns a `TimerSettings` that includes the current timer enable
/// status, deadline, and notification bits, as well as the current kernel
/// timestamp.
///
/// This is the normal way of reading the kernel timestamp, even though it
/// returns a bit of extra information for that use case.
#[inline(always)]
pub fn sys_get_timer() -> TimerSettings {
    ArchImpl::get_timer()
}

/// Enables or disables hardware interrupt(s) mapped to this task.
///
/// The interrupt is identified using a notification mask, which must have
/// exactly one 1-bit. This gives a portable way for a task to talk about its
/// interrupts without needing to know the vendor-specific interrupt numbers. It
/// also means there's no way for a task to attempt to alter interrupts owned by
/// someone else, avoiding the need for access control checks.
///
/// # Faults
///
/// If `notification_mask` doesn't correspond to an actual hardware interrupt
/// mapped to the task, this triggers a fault.
#[inline(always)]
pub fn sys_irq_control(notification_mask: u32, enable: bool) {
    let arg = if enable {
        IrqControlArg::ENABLED
    } else {
        IrqControlArg::empty()
    };
    ArchImpl::irq_control(notification_mask, arg);
}

/// Variation on [`sys_irq_control`] that also clears any pending interrupt.
///
/// This sets the interrupt enable status based on `enable`, and also cancels a
/// pending instance of this interrupt in the interrupt controller, if the
/// interrupt controller supports such a concept (ARM M-profile NVIC does, for
/// instance).
#[inline(always)]
pub fn sys_irq_control_clear_pending(notification_mask: u32, enable: bool) {
    let mut arg = IrqControlArg::CLEAR_PENDING;
    if enable {
        arg |= IrqControlArg::ENABLED;
    }
    ArchImpl::irq_control(notification_mask, arg);
}

/// Asks the kernel to enable a hardware interrupt mapped to this task.
///
/// Equivalent to `sys_irq_control(notification_mask, true)`.
#[inline(always)]
pub fn sys_enable_irq(notification_mask: u32) {
    ArchImpl::irq_control(notification_mask, IrqControlArg::ENABLED);
}

/// Asks the kernel to enable a hardware interrupt mapped to this task, and
/// clear its pending status.
///
/// Equivalent to `sys_irq_control_clear_pending(notification_mask, true)`.
#[inline(always)]
pub fn sys_enable_irq_and_clear_pending(notification_mask: u32) {
    ArchImpl::irq_control(
        notification_mask,
        IrqControlArg::ENABLED | IrqControlArg::CLEAR_PENDING,
    );
}

/// Asks the kernel to disable a hardware interrupt mapped to this task.
///
/// Equivalent to `sys_irq_control(notification_mask, false)`.
#[inline(always)]
pub fn sys_disable_irq(notification_mask: u32) {
    ArchImpl::irq_control(notification_mask, IrqControlArg::empty());
}

/// Asks the kernel to disable a hardware interrupt mapped to this task, and
/// clear its pending status.
///
/// Equivalent to `sys_irq_control_clear_pending(notification_mask, false)`.
#[inline(always)]
pub fn sys_disable_irq_and_clear_pending(notification_mask: u32) {
    ArchImpl::irq_control(notification_mask, IrqControlArg::CLEAR_PENDING);
}

/// Returns the current status of any interrupts mapped to the provided
/// notification mask.
///
/// If the notification mask corresponds to multiple IRQs, the returned status
/// is the bitwise OR of all mapped IRQs (e.g. [`IrqStatus::PENDING`] is set if
/// any mapped IRQ is pending).
///
/// # Faults
///
/// Faults the caller if `notification_mask` is not mapped to an interrupt in
/// this task.
#[inline(always)]
pub fn sys_irq_status(notification_mask: u32) -> IrqStatus {
    ArchImpl::irq_status(notification_mask)
}

/// Copies a chunk of data from borrowed memory into a local buffer.
///
/// This accesses memory borrowed through a lease provided by `lender`. The
/// lease is specified by its `index` in the lender's lease table, which will
/// normally be defined by the IPC protocol.
///
/// Data will be read starting `offset` bytes into the borrowed region, and
/// copied into `dest`. The number of bytes to read is given by `dest.len()`.
///
/// On success, returns the number of bytes read. In practice this can be lower
/// than `dest.len()` if it hits the end of the lender-provided space.
///
/// If the `lender` has been forceably restarted since the IPC began, if
/// `lender` is not actually waiting in send, or if the lease does not grant
/// read permission, this returns `None` and the server should wrap up
/// processing the operation as if it were aborted.
///
/// # Panics
///
/// The server is expected to use the information provided in [`Message`] and
/// produced by [`sys_borrow_info`] to guide its access to leases. As a result,
/// attempting to access an invalid `index` or out-of-range `offset` is treated
/// as an error _in the server_ and triggers a fault.
#[inline(always)]
pub fn sys_borrow_read(
    lender: TaskId,
    index: usize,
    offset: usize,
    dest: &mut [u8],
) -> Option<usize> {
    ArchImpl::borrow_read(lender, index, offset, dest)
}

/// Copies a chunk of data from a local buffer into borrowed memory.
///
/// This accesses memory borrowed through a lease provided by `lender`. The
/// lease is specified by its `index` in the lender's lease table, which will
/// normally be defined by the IPC protocol.
///
/// Data will be written starting `offset` bytes into the borrowed region, and
/// sourced from `src`. The number of bytes to write is given by `src.len()`.
///
/// On success, returns the number of bytes written. In practice this can be
/// lower than `src.len()` if it hits the end of the lender-provided space.
///
/// If the `lender` has been forceably restarted since the IPC began, if
/// `lender` is not actually waiting in send, or if the lease does not grant
/// write permission, this returns `None` and the server should wrap up
/// processing the operation as if it were aborted.
///
/// # Panics
///
/// The server is expected to use the information provided in [`Message`] and
/// produced by [`sys_borrow_info`] to guide its access to leases. As a result,
/// attempting to access an invalid `index` or out-of-range `offset` is treated
/// as an error _in the server_ and triggers a fault.
#[inline(always)]
pub fn sys_borrow_write(
    lender: TaskId,
    index: usize,
    offset: usize,
    src: &[u8],
) -> Option<usize> {
    ArchImpl::borrow_write(lender, index, offset, src)
}

/// Collects information about borrowed memory available through a lease.
///
/// This returns a [`BorrowInfo`] struct describing memory loaned by `lender`
/// through lease number `index`.
///
/// If `lender` has been forceably restarted since the IPC began, or if it isn't
/// actually waiting in an IPC (these conditions are equivalent to the kernel),
/// this returns `None`, and the server should treat the operation as aborted if
/// possible.
///
/// # Panics
///
/// The correct number of leases is provided to the server in [`Message`].
/// Attempting to access an `index` outside of that range is treated as an error
/// in the server, and induces a fault.
#[inline(always)]
pub fn sys_borrow_info(lender: TaskId, index: usize) -> Option<BorrowInfo> {
    ArchImpl::borrow_info(lender, index)
}

/// Posts some number of notifications to a task.
///
/// This call merges `notifications` into the set of pending notifications for
/// `task` by bitwise-OR. It is legal, though wasteful, for `notifications` to
/// be zero.
///
/// If the generation number in `task` is wrong, returns `Err(TaskDeath)`.
#[inline(always)]
pub fn sys_post(task: TaskId, notifications: u32) -> Result<(), TaskDeath> {
    ArchImpl::post(task, notifications)
}

/// Queries the kernel for the current generation of a task.
///
/// The generation field in `task_id` is ignored; the kernel looks up the task
/// by its index and returns a [`TaskId`] carrying the task's current
/// generation number.
///
/// # Faults
///
/// Faults the caller if the task index in `task_id` is out of range.
#[inline(always)]
pub fn sys_refresh_task_id(task_id: TaskId) -> TaskId {
    ArchImpl::refresh_task_id(task_id)
}

///////////////////////////////////////////////////////////////////////////////
// Convenience wrappers around raw syscalls.

/// Utility function for sending an IPC with automatic retry if the server has
/// restarted.
///
/// This is intended for the common case where a server has either _not_
/// restarted, or is restarting infrequently. In that case, the appropriate
/// response is to use the dead code returned from `sys_send` to update our
/// record of the `TaskId`, and send the message again.
///
/// This function has no sleep, exponential backoff, or other such techniques
/// for avoiding using 100% of the CPU if a server is crashlooping rapidly. This
/// is because there's no single choice that's right for every application. If
/// you need something fancier, you'll have to implement it using your knowledge
/// of your application environment.
pub fn send_with_retry_on_death(
    tid_holder: &Cell<TaskId>,
    operation: u16,
    outgoing: &[u8],
    incoming: &mut [u8],
    leases: &[Lease<'_>],
) -> (ResponseCode, usize) {
    loop {
        let r = sys_send(tid_holder.get(), operation, outgoing, incoming, leases);
        match r {
            Ok(rc_and_len) => break rc_and_len,
            Err(dead) => {
                tid_holder.set(tid_holder.get().with_generation(dead.new_generation()));
            }
        }
    }
}

/// Convenience wrapper for [`sys_set_timer`] that sets a point in time relative
/// to whatever the current kernel timestamp happens to be.
///
/// This is only useful for setting intervals up to 49.7 days. In practice
/// our intervals tend to be much shorter than this. This restriction exists to
/// avoid the possibility of overflow: overflow will start happening only within
/// 49.7 days of the "end of time" in 584 million years.
///
/// Returns the actual computed wake time for your reference.
pub fn set_timer_relative(interval: u32, notifications: u32) -> u64 {
    // wrapping add because the uptime is likely to be less than 584 million
    // years.
    let wake = sys_get_timer().now.wrapping_add(u64::from(interval));
    sys_set_timer(Some(wake), notifications);
    wake
}

/// Notification bit reserved internally by [`sleep_until`] / [`sleep_for`].
const INTERNAL_TIMER_NOTIFICATION: u32 = 1 << 31;

/// Suspends the calling task until the kernel time is `>= time`.
///
/// Any previously configured task timer deadline is saved and restored once
/// the sleep completes. This uses notification bit 31 internally.
pub fn sleep_until(time: u64) {
    let prev = sys_get_timer();
    sys_set_timer(Some(time), INTERNAL_TIMER_NOTIFICATION);
    loop {
        let _ = sys_recv_notification(INTERNAL_TIMER_NOTIFICATION);
        // Check for the possibility of spurious wakeups by reading the time
        // back.
        if sys_get_timer().now >= time {
            break;
        }
    }
    // Restore previous timer deadline and notifications.
    if let Some((deadline, notifications)) = prev.alarm {
        sys_set_timer(Some(deadline), notifications);
    }
}

/// Suspends the calling task until the kernel time has increased by `ticks`.
///
/// If `ticks` is very large, it may be rounded down to "the end of time" when
/// the `u64` kernel timer overflows. You won't notice this in practice because
/// it's a very, very long time from now.
pub fn sleep_for(ticks: u64) {
    // By definition, when we observe the kernel time as being some value T, we
    // are some amount of time into the tick that began at T (the time required
    // for us to make the observation). This means that some of that tick has
    // already elapsed. In the extreme case, if we call `sys_get_timer`
    // immediately before the end of a tick, and add 1 to it, we will not sleep
    // for 1 tick -- we'll sleep for zero.
    //
    // Thus we adjust the duration up by 1. This gets us "at-least" semantics:
    // `sleep_for(x)` will sleep for at least `x` full ticks. Note that the task
    // calling `sleep_for` may get woken arbitrarily later if preempted by
    // higher priority tasks, so at-least is generally the best we can do.
    let deadline = sys_get_timer().now.saturating_add(ticks).saturating_add(1);
    sleep_until(deadline);
}

/// Halt the task permanently, opting out of automatic supervisor restart.
///
/// This causes the task to be detected as "dead" in humility.
///
/// Sleeping with all bits in the notification mask clear means we should never
/// be notified --- and if one never wakes up, the difference between sleeping
/// and dying seems kind of irrelevant. But, `rustc` doesn't realize that this
/// should never return, so we stick it in a `loop` anyway so this function can
/// return `!`.
pub fn halt() -> ! {
    loop {
        sys_recv_notification(0);
    }
}

///////////////////////////////////////////////////////////////////////////////
// Rust panic support.

/// Maximum length (in UTF-8 bytes, not characters) of the panic message string
/// captured when the `panic-messages` feature is enabled. Any panic message
/// exceeding this length will be truncated, and thus might not end on a valid
/// UTF-8 code point boundary.
///
/// Kept at power-of-two-minus-1 so that it plus the `IN_PANIC` flag occupy a
/// convenient power of two (128 bytes) of static RAM.
pub const PANIC_MESSAGE_MAX_LEN: usize = 127;

// The panic features are mutually exclusive. Catch conflicting combinations
// here with a clear message rather than silently letting one win.
#[cfg(any(
    all(feature = "panic-messages", feature = "panic-no-messages"),
    all(feature = "panic-messages", feature = "panic-never"),
    all(feature = "panic-no-messages", feature = "panic-never"),
))]
compile_error!(
    "the `panic-messages`, `panic-no-messages`, and `panic-never` features are \
     mutually exclusive; enable at most one. Note that `panic-messages` is a \
     default feature, so you may need `default-features = false` to select a \
     different one."
);

cfg_if::cfg_if! {
    if #[cfg(feature = "panic-never")] {

        // Disallow panics: register a "panic handler" that deliberately fails to
        // link, turning any panic the compiler can't prove unreachable into a
        // link-time error.
        #[panic_handler]
        fn panic(_: &core::panic::PanicInfo<'_>) -> !{
            extern "C" {
                fn you_have_introduced_a_panic_but_this_task_has_disabled_panics() -> !;
            }

            // Safety: this function doesn't exist, deliberately. We call it to
            // cause a link error. So, while it _appears_ unsafe here, there is
            // no contract we need to meet.
            unsafe {
                you_have_introduced_a_panic_but_this_task_has_disabled_panics()
            }
        }

    } else if #[cfg(feature = "panic-no-messages")] {

        // Panic with a minimal string, rather than formatting the error
        // message. When combined with LTO this optimizes out all the panic
        // format machinery.
        #[panic_handler]
        fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
            sys_panic(b"PANIC")
        }

    } else if #[cfg(feature = "panic-messages")] {

        // Relatively expensive panic handler that actually formats the output.
        #[panic_handler]
        fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
            // Theory of operation:
            //
            // So, as you might have inferred from the name of this function,
            // we're panicking right now. Because we're panicking, it is pretty
            // darn important that we don't panic _more._
            //
            // That's impossible to guarantee, because rendering a panic message
            // can involve calling arbitrary Display impls of arbitrary types,
            // which could panic. So we'll try our best not to introduce panics
            // _here_ and hope the caller doesn't write a panicking Display
            // impl. If they do, we stop the process with the message "recursive
            // panic."
            //
            // It's also important that we not run out of stack. That is _also_
            // impossible to prevent in all cases, particularly if the panic
            // message calls a Debug impl, which tend to be naturally recursive.
            // (This is what `unwrap` does by default.) But we can at least try
            // to avoid making things _worse,_ by using statically allocated
            // memory for most of our state, instead of putting it on the stack.
            //
            // Below, we have a very basic implementation of core::fmt::Write
            // that tries really hard not to panic, and not to put too much on
            // the stack.

            use core::fmt::Write;
            use core::sync::atomic::{AtomicBool, Ordering};

            static IN_PANIC: AtomicBool = AtomicBool::new(false);

            // Check for recursive panic and stop the process if it happens. We
            // are not using a swap here because we know we're in a
            // single-threaded context, and swap would require a polyfill on
            // some of our target platforms.
            if IN_PANIC.load(Ordering::Relaxed) {
                sys_panic(b"recursive panic");
            }
            IN_PANIC.store(true, Ordering::Relaxed);

            /// The actual reserved buffer.
            static mut PANIC_BUFFER: [u8; PANIC_MESSAGE_MAX_LEN] = [0; PANIC_MESSAGE_MAX_LEN];

            /// A writer that spits bytes into a limited-length buffer.
            struct LimitedWriter {
                /// The output.
                buf: &'static mut [u8; PANIC_MESSAGE_MAX_LEN],
                /// The position, which may be past the end of the buffer, in
                /// which case we don't produce more output.
                pos: usize,
            }

            impl Write for LimitedWriter {
                fn write_str(&mut self, s: &str) -> core::fmt::Result {
                    // If the buffer is already full, this is a no-op.
                    //
                    // We're using `>=` here even though we don't expect pos to
                    // _pass_ buf.len(), because we're about to do some unsafe
                    // and it'd be a real shame to access off the end of the
                    // buffer.
                    if self.pos >= self.buf.len() {
                        return Ok(());
                    }

                    // Slice the remaining section of the buffer.
                    //
                    // Safety: we have checked the range above.
                    let remaining = unsafe { self.buf.get_unchecked_mut(self.pos..) };

                    // Compute the size of the prefix of `s` that we can write
                    // into our remaining slice.
                    let strbytes = s.as_bytes();
                    let to_write = usize::min(remaining.len(), strbytes.len());

                    // Copy the bytes. We are not using `slice::copy_from_slice`
                    // because it contains panics, and while the compiler can
                    // _usually_ eliminate them, that's a tenuous guarantee.
                    //
                    // Safety: Both pointers are valid since we're deriving them
                    // from slices we hold. `to_write` is the minimum of the two
                    // lengths. So, this should be sound.
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            strbytes.as_ptr(),
                            remaining.as_mut_ptr(),
                            to_write,
                        );
                    }

                    // Advance our position. We use a wrapping add here to
                    // suppress overflow checks (and thus panics). A wrapping
                    // add is equivalent to a non-wrapping add in this case
                    // because, due to how we computed `to_write` above, `pos +
                    // to_write` is less than or equal to `pos.len()`, which
                    // fits in a `usize` without wrapping.
                    self.pos = self.pos.wrapping_add(to_write);

                    Ok(())
                }
            }

            // Grab a mutable reference to our static buffer.
            //
            // Safety: alright. so. this can technically produce an aliasing
            // &mut in the case where we are panicking recursively. However, the
            // &mut taken in the earlier panic handler invocation is lost,
            // because the routine panicked and we'll never return to it. It's
            // not clear that a formalism like stacked borrows recognizes this,
            // but I'm pretty sure it's the best we can do.
            let buf = unsafe { &mut *core::ptr::addr_of_mut!(PANIC_BUFFER) };

            // Render the panic message!
            //
            // Note that we do _not_ use PanicInfo's Display impl, because it's
            // wasteful (it burns 14 bytes just saying we panicked, which, um,
            // WE KNOW). We still print the location first to prioritize it if
            // truncation happens. Keep your panic messages short!
            let mut writer = LimitedWriter { buf, pos: 0 };
            if let Some(location) = info.location() {
                write!(writer, "{}:{}:{}: ", location.file(), location.line(), location.column()).ok();
            }
            write!(writer, "{}", info.message()).ok();


            // Pass the rendered portion of our buffer to the kernel.
            //
            // Safety: LimitedWriter takes pains to ensure that `pos` does not
            // pass `buf.len()`, so `get_unchecked` here is fine. We are using
            // `get_unchecked` to avoid the panic in `Index`, which the compiler
            // can often prove can't happen, but that's not guaranteed.
            sys_panic(unsafe { writer.buf.get_unchecked(..writer.pos) })
        }

    } else {

        // No panic feature is enabled, so userlib registers no `panic_handler`.
        // The task (or another crate) is expected to provide its own.

    }
}

///////////////////////////////////////////////////////////////////////////////
// Hubris ABI version stamping for compat checking.

include!(concat!(env!("OUT_DIR"), "/hubris_abi_version.rs"));
