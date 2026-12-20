//! The order of the changes to the CPU root clock and to the CPU, memory, system bus and APB clock
//! dividers.

/// A change in the order that [`bus_clock_order`] returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BusClockStep {
    /// The CPU root clock selection. It applies when it is written, without the bus clock update.
    Root,
    /// The CPU clock divider.
    Cpu,
    /// The memory clock divider.
    Mem,
    /// The system bus clock divider.
    Sys,
    /// The APB clock divider.
    Apb,
}

/// Returns the order of the changes when the CPU clock changes from `from_cpu_hz` to `to_cpu_hz`.
///
/// Each divider applies with its own bus clock update. When the CPU clock rises, the dividers
/// change from the APB clock up to the CPU clock, and then the root clock changes. When the CPU
/// clock falls, the root clock changes first, and then the dividers change from the CPU clock down
/// to the APB clock. One update for more than one divider can make an intermediate state that is
/// not valid.
///
/// See ESP32-P4 TRM v1.0, section 12.3.1.
pub(crate) fn bus_clock_order(from_cpu_hz: u32, to_cpu_hz: u32) -> [BusClockStep; 5] {
    use BusClockStep::*;

    if to_cpu_hz >= from_cpu_hz {
        [Apb, Sys, Mem, Cpu, Root]
    } else {
        [Root, Cpu, Mem, Sys, Apb]
    }
}
