use super::order::{BusClockStep, bus_clock_order};

const XTAL_HZ: u32 = 40_000_000;
const CPLL_HZ: u32 = 400_000_000;

/// The highest CPU, memory, system bus and APB clock frequencies (ESP32-P4 TRM v1.0, section
/// 12.2.4.1).
const MAX_HZ: [u32; 4] = [400_000_000, 200_000_000, 200_000_000, 100_000_000];

/// The root clock frequency and the CPU, memory, system bus and APB dividers, each the divisor
/// minus one.
#[derive(Clone, Copy, Debug)]
struct Clocks {
    root_hz: u32,
    dividers: [u32; 4],
}

impl Clocks {
    const fn new(root_hz: u32, cpu: u32, mem: u32, sys: u32, apb: u32) -> Self {
        Self {
            root_hz,
            dividers: [cpu, mem, sys, apb],
        }
    }

    /// Each clock divides the clock before it.
    fn frequencies(&self) -> [u32; 4] {
        let mut hz = self.root_hz;
        self.dividers.map(|divider| {
            hz /= divider + 1;
            hz
        })
    }

    fn apply(&mut self, step: BusClockStep, to: &Clocks) {
        match step {
            BusClockStep::Root => self.root_hz = to.root_hz,
            BusClockStep::Cpu => self.dividers[0] = to.dividers[0],
            BusClockStep::Mem => self.dividers[1] = to.dividers[1],
            BusClockStep::Sys => self.dividers[2] = to.dividers[2],
            BusClockStep::Apb => self.dividers[3] = to.dividers[3],
        }
    }
}

/// The clocks after a chip reset, the clocks that the ESP-IDF second stage bootloader leaves, the
/// light sleep clocks, and the 100, 200 and 400 MHz presets.
const STATES: [(&str, Clocks); 6] = [
    ("reset", Clocks::new(XTAL_HZ, 0, 1, 0, 1)),
    ("bootloader", Clocks::new(CPLL_HZ, 3, 0, 0, 0)),
    ("light sleep", Clocks::new(XTAL_HZ, 0, 0, 0, 0)),
    ("100 MHz", Clocks::new(CPLL_HZ, 3, 0, 0, 0)),
    ("200 MHz", Clocks::new(CPLL_HZ, 1, 0, 0, 1)),
    ("400 MHz", Clocks::new(CPLL_HZ, 0, 1, 0, 1)),
];

#[test]
fn every_step_stays_within_the_maximum_frequencies() {
    for (from_name, from) in STATES {
        for (to_name, to) in STATES {
            let order = bus_clock_order(from.frequencies()[0], to.frequencies()[0]);
            let mut clocks = from;
            for step in order {
                clocks.apply(step, &to);
                let hz = clocks.frequencies();
                for clock in 0..4 {
                    assert!(
                        hz[clock] <= MAX_HZ[clock],
                        "{from_name} to {to_name}: after {step:?}, clock {clock} runs at {} Hz",
                        hz[clock]
                    );
                }
            }
            assert_eq!(clocks.frequencies(), to.frequencies());
        }
    }
}

#[test]
fn a_rising_cpu_clock_changes_the_root_clock_last() {
    assert_eq!(
        bus_clock_order(XTAL_HZ, CPLL_HZ),
        [
            BusClockStep::Apb,
            BusClockStep::Sys,
            BusClockStep::Mem,
            BusClockStep::Cpu,
            BusClockStep::Root
        ]
    );
}

#[test]
fn a_falling_cpu_clock_changes_the_root_clock_first() {
    assert_eq!(
        bus_clock_order(CPLL_HZ, XTAL_HZ),
        [
            BusClockStep::Root,
            BusClockStep::Cpu,
            BusClockStep::Mem,
            BusClockStep::Sys,
            BusClockStep::Apb
        ]
    );
}
