//! Clock tree for ESP32-P4X (chip revision v3.x / eco5).
//!
//! CPLL: 400 MHz (eco5 default), 360 MHz (conservative)
//! SPLL: 480 MHz (peripheral clocks)
//! MPLL: 400 MHz (PSRAM, media)
//! XTAL: 40 MHz
//!
//! Clock hierarchy: XTAL -> CPLL -> CPU_ROOT -> CPU/APB dividers
//! SPLL -> PLL_F240M/160M/120M/80M/20M (peripheral clocks)
#![allow(dead_code, reason = "Clock functions called from generated macro code")]
#![allow(
    missing_docs,
    reason = "Clock-tree types come from a generated macro that does not emit doc strings"
)]
#![allow(
    clippy::enum_variant_names,
    reason = "CPU frequency variant names follow the chip-spec MHz convention"
)]

use self::bus_clock_order::{BusClockStep, bus_clock_order};
use crate::{
    peripherals::{HP_SYS_CLKRST, LP_AON_CLKRST, PMU},
    soc::{regi2c, update_bus_clocks},
};

mod bus_clock_order;

define_clock_tree_types!();

/// CPU clock frequency presets for ESP32-P4.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum CpuClock {
    /// 400 MHz CPU clock (eco5 / v3.x maximum)
    /// CPLL -> CPU_ROOT -> CPU/1, APB divider /4 = 100 MHz
    _400MHz = 400,

    /// 200 MHz CPU clock (low power)
    /// CPLL -> CPU_ROOT -> CPU/2, APB /2 = 100 MHz
    _200MHz = 200,

    /// 100 MHz CPU clock (ultra low power)
    /// CPLL -> CPU_ROOT -> CPU/4, APB /1 = 100 MHz
    #[default]
    _100MHz = 100,
}

impl CpuClock {
    // Preset: 400 MHz CPU, 100 MHz APB
    const PRESET_400: ClockConfig = ClockConfig {
        cpu_root_clk: Some(CpuRootClkConfig::Cpll),
        cpll_clk: Some(CpllClkConfig::_400),
        mpll_clk: Some(MpllClkConfig::_500),
        cpu_clk: Some(CpuClkConfig::new(0)), // /1 = 400 MHz
        mem_clk: Some(MemClkConfig::new(1)), // /2 = 200 MHz
        sys_clk: Some(SysClkConfig::new(0)), // /1 = 200 MHz
        apb_clk: Some(ApbClkConfig::new(1)), // /2 = 100 MHz
        crypto_clk: Some(CryptoClkConfig::PllF240m),
        iomux_function_clock: Some(IomuxFunctionClockConfig::new(
            IomuxFunctionClockSource::PllF80m,
            0,
        )),
        lp_fast_clk: Some(LpFastClkConfig::RcFast),
        lp_slow_clk: Some(LpSlowClkConfig::RcSlow),
        lp_peri_clk: None,
        timg_calibration_clock: None,
    };

    // TODO: 360 MHz preset

    const PRESET_200: ClockConfig = ClockConfig {
        cpu_root_clk: Some(CpuRootClkConfig::Cpll),
        cpll_clk: Some(CpllClkConfig::_400),
        mpll_clk: Some(MpllClkConfig::_500),
        cpu_clk: Some(CpuClkConfig::new(1)), // /2 = 200 MHz
        mem_clk: Some(MemClkConfig::new(0)), // /1 = 200 MHz
        sys_clk: Some(SysClkConfig::new(0)), // /1 = 200 MHz
        apb_clk: Some(ApbClkConfig::new(1)), // /2 = 100 MHz
        crypto_clk: Some(CryptoClkConfig::PllF240m),
        iomux_function_clock: Some(IomuxFunctionClockConfig::new(
            IomuxFunctionClockSource::PllF80m,
            0,
        )),
        lp_fast_clk: Some(LpFastClkConfig::RcFast),
        lp_slow_clk: Some(LpSlowClkConfig::RcSlow),
        lp_peri_clk: None,
        timg_calibration_clock: None,
    };

    const PRESET_100: ClockConfig = ClockConfig {
        cpu_root_clk: Some(CpuRootClkConfig::Cpll),
        cpll_clk: Some(CpllClkConfig::_400),
        mpll_clk: Some(MpllClkConfig::_500),
        cpu_clk: Some(CpuClkConfig::new(3)), // /4 = 100 MHz
        mem_clk: Some(MemClkConfig::new(0)), // /1 = 100 MHz
        sys_clk: Some(SysClkConfig::new(0)), // /1 = 100 MHz
        apb_clk: Some(ApbClkConfig::new(0)), // /1 = 100 MHz
        crypto_clk: Some(CryptoClkConfig::PllF240m),
        iomux_function_clock: Some(IomuxFunctionClockConfig::new(
            IomuxFunctionClockSource::PllF80m,
            0,
        )),
        lp_fast_clk: Some(LpFastClkConfig::RcFast),
        lp_slow_clk: Some(LpSlowClkConfig::RcSlow),
        lp_peri_clk: None,
        timg_calibration_clock: None,
    };
}

impl From<CpuClock> for ClockConfig {
    fn from(value: CpuClock) -> ClockConfig {
        match value {
            CpuClock::_400MHz => CpuClock::PRESET_400,
            CpuClock::_200MHz => CpuClock::PRESET_200,
            CpuClock::_100MHz => CpuClock::PRESET_100,
        }
    }
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self::from(CpuClock::default())
    }
}

impl ClockConfig {
    pub(crate) fn try_get_preset(self) -> Option<CpuClock> {
        match self {
            v if v == CpuClock::PRESET_400 => Some(CpuClock::_400MHz),
            v if v == CpuClock::PRESET_200 => Some(CpuClock::_200MHz),
            v if v == CpuClock::PRESET_100 => Some(CpuClock::_100MHz),
            _ => None,
        }
    }

    pub(crate) fn configure(mut self, clocks: &mut ClockTree) {
        if self.lp_peri_clk.is_none() {
            // Keep the LP peripheral divider configured by the bootloader.
            self.lp_peri_clk = Some(LpPeriClkConfig::new(
                LP_AON_CLKRST::regs()
                    .lp_aonclkrst_lp_clk_conf()
                    .read()
                    .lp_aonclkrst_lp_peri_div_num()
                    .bits() as u32,
            ));
        }

        self.apply(clocks);
    }
}

// BUS_CLOCK_UPDATE

// The configure functions of the group's nodes write no registers. The update applies the CPU root
// clock and the dividers together, in the order that TRM section 12.3.1 requires.
fn bus_clock_update_exit_impl(group: &mut BusClockUpdate<'_>) {
    set_cpu_clocks(CpuClocks::configured(group.clocks));
}

/// The CPU root clock, and the CPU, memory, system bus and APB clock dividers. Each divider is the
/// divisor minus one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CpuClocks {
    root: CpuRootClkConfig,
    cpu: u8,
    mem: u8,
    sys: u8,
    apb: u8,
}

impl CpuClocks {
    /// The clocks of the light sleep. With the dividers of a CPLL configuration, the CPU clock
    /// could fall below the 20 MHz of the PSRAM low-speed mode.
    const XTAL: Self = Self {
        root: CpuRootClkConfig::Xtal,
        cpu: 0,
        mem: 0,
        sys: 0,
        apb: 0,
    };

    /// Reads the clocks from the registers.
    fn read() -> Self {
        let regs = HP_SYS_CLKRST::regs();
        Self {
            root: cpu_root_clk_selection(),
            cpu: regs.root_clk_ctrl0().read().cpu_clk_div_num().bits(),
            mem: regs.root_clk_ctrl1().read().mem_clk_div_num().bits(),
            sys: regs.root_clk_ctrl1().read().sys_clk_div_num().bits(),
            apb: regs.root_clk_ctrl2().read().apb_clk_div_num().bits(),
        }
    }

    /// The clocks that the clock tree holds. A node that the clock tree does not hold keeps its
    /// register value.
    fn configured(clocks: &ClockTree) -> Self {
        let now = Self::read();
        Self {
            root: clocks.cpu_root_clk.unwrap_or(now.root),
            cpu: clocks.cpu_clk.map_or(now.cpu, |c| c.divisor() as u8),
            mem: clocks.mem_clk.map_or(now.mem, |c| c.divisor() as u8),
            sys: clocks.sys_clk.map_or(now.sys, |c| c.divisor() as u8),
            apb: clocks.apb_clk.map_or(now.apb, |c| c.divisor() as u8),
        }
    }

    fn cpu_hz(&self) -> u32 {
        cpu_root_clk_config_frequency(self.root) / (self.cpu as u32 + 1)
    }
}

/// Changes the CPU root clock and the dividers to `to`. Each divider that changes applies with its
/// own bus clock update. One update for more than one divider can corrupt the instructions that the
/// cache fetches from flash during the update.
fn set_cpu_clocks(to: CpuClocks) {
    let from = CpuClocks::read();
    for step in bus_clock_order(from.cpu_hz(), to.cpu_hz()) {
        match step {
            BusClockStep::Root if from.root != to.root => write_cpu_root_clk(to.root),
            BusClockStep::Cpu if from.cpu != to.cpu => {
                write_cpu_clk_divider(to.cpu);
                update_bus_clocks();
            }
            BusClockStep::Mem if from.mem != to.mem => {
                write_mem_clk_divider(to.mem);
                update_bus_clocks();
            }
            BusClockStep::Sys if from.sys != to.sys => {
                write_sys_clk_divider(to.sys);
                update_bus_clocks();
            }
            BusClockStep::Apb if from.apb != to.apb => {
                write_apb_clk_divider(to.apb);
                update_bus_clocks();
            }
            _ => {}
        }
    }
}

// CPLL_CLK

fn enable_cpll_clk_impl(_clocks: &mut ClockTree, _en: bool) {
    // PLLs are always on, for now
}

/// Calibrates the CPLL to `new_config`, unless the CPU already runs from a CPLL that holds it.
///
/// When the CPU runs from the CPLL, it first moves the CPU, memory, system bus and APB clocks to
/// XTAL_CLK and leaves them there. It relies on the bus clock update group that follows in
/// `ClockConfig::apply` (and on the `set_cpu_clocks` that follows in `restore_cpu_clock`) to move
/// the CPU back to the CPLL, with the configured dividers.
fn configure_cpll_clk_impl(
    _clocks: &mut ClockTree,
    _old_config: Option<CpllClkConfig>,
    new_config: CpllClkConfig,
) {
    // div7_0 = (freq_mhz / 40) - 1
    let div7_0: u8 = match new_config {
        CpllClkConfig::_360 => 9,
        CpllClkConfig::_400 => 10,
    };

    let lref: u8 = 0x50; // dchgp=5, div_ref=0, oc_enb_fcal=0
    let dcur: u8 = 0x73; // dlref_sel=1, dhref_sel=3, dcur=3

    // The CPU runs from the CPLL, so the CPLL is calibrated.
    let cpu_on_cpll = cpu_root_clk_selection() == CpuRootClkConfig::Cpll;
    if cpu_on_cpll
        && regi2c::I2C_CPLL_OC_REF_DIV.read() == lref
        && regi2c::I2C_CPLL_OC_DIV_7_0.read() == div7_0
        && regi2c::I2C_CPLL_OC_DCUR.read() == dcur
    {
        return;
    }
    // The CPU runs from XTAL_CLK while the CPLL calibrates to a new frequency.
    if cpu_on_cpll {
        set_cpu_clocks(CpuClocks::XTAL);
    }

    // Calibration starts before the analog configuration is written, and stops
    // after the PLL reports that calibration ended.
    // Ref: IDF rtc_clk_cpll_configure (esp32p4).
    HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .modify(|_, w| w.cpu_pll_cal_stop().clear_bit());

    regi2c::I2C_CPLL_OC_REF_DIV.write_reg(lref);
    regi2c::I2C_CPLL_OC_DIV_7_0.write_reg(div7_0);
    regi2c::I2C_CPLL_OC_DCUR.write_reg(dcur);

    // Wait for calibration to complete
    while !HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .read()
        .cpu_pll_cal_end()
        .bit_is_set()
    {
        core::hint::spin_loop();
    }

    // Wait for true stop
    crate::rom::ets_delay_us(10);

    HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .modify(|_, w| w.cpu_pll_cal_stop().set_bit());
}

// SPLL_CLK

fn enable_spll_clk_impl(_clocks: &mut ClockTree, _en: bool) {
    // PLLs are always on, for now
}

// SPLL outputs
//
// A CPU reset does not reset these clock gates. The previous program can leave them closed.
// Some drivers, for example SDMMC, use these clocks without a clock tree request. For this reason,
// the clock tree opens the gates but does not close them.

fn enable_pll_f20m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl2()
            .modify(|_, w| w.ref_20m_clk_en().set_bit());
    }
}

fn enable_pll_f25m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl1()
            .modify(|_, w| w.ref_25m_clk_en().set_bit());
    }
}

fn enable_pll_f50m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl1()
            .modify(|_, w| w.ref_50m_clk_en().set_bit());
    }
}

fn enable_pll_f80m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl2()
            .modify(|_, w| w.ref_80m_clk_en().set_bit());
    }
}

fn enable_pll_f120m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl2()
            .modify(|_, w| w.ref_120m_clk_en().set_bit());
    }
}

fn enable_pll_f160m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl2()
            .modify(|_, w| w.ref_160m_clk_en().set_bit());
    }
}

fn enable_pll_f240m_impl(_clocks: &mut ClockTree, en: bool) {
    if en {
        HP_SYS_CLKRST::regs()
            .ref_clk_ctrl1()
            .modify(|_, w| w.ref_240m_clk_en().set_bit());
    }
}

// MPLL_CLK

fn enable_mpll_clk_impl(clocks: &mut ClockTree, en: bool) {
    if en {
        start_mpll(unwrap!(clocks.mpll_clk));
    } else {
        set_mpll_power(false);
    }
}

#[inline(always)]
fn configure_mpll_clk_early_impl(_clocks: &mut ClockTree, _config: MpllClkConfig) {
    // Configuration applied in enable_mpll_clk_early_impl
}

#[inline(always)]
fn enable_mpll_clk_early_impl(clocks: &mut ClockTree) {
    if adopting() {
        return;
    }
    if let Some(config) = clocks.mpll_clk {
        start_mpll(config);
    }
}

/// Set while the app's start-up records the clocks that the second-stage bootloader started with
/// PSRAM (`psram-loaded-by-bootloader`): the early functions then keep the clock tree's state and
/// write no register, as the MPLL and the PSRAM clock already run as they would set them.
#[cfg(psram_loaded_by_bootloader)]
pub(crate) static ADOPTING: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[inline(always)]
fn adopting() -> bool {
    cfg_select! {
        psram_loaded_by_bootloader => ADOPTING.load(core::sync::atomic::Ordering::Relaxed),
        _ => false,
    }
}

/// Starts the MPLL at `mpll`. The function is inlined and cannot panic, for the code-in-PSRAM
/// start-up.
#[inline(always)]
fn start_mpll(mpll: MpllClkConfig) {
    set_mpll_power(true);
    set_mpll_frequency(mpll.value() / 1_000_000);
}

/// Light sleep calls this function with the caches suspended, so the function must be inlined.
#[inline(always)]
pub(crate) fn set_mpll_power(on: bool) {
    PMU::regs().rf_pwc().modify(|_, w| w.mspi_phy_xpd().bit(on));
    LP_AON_CLKRST::regs()
        .lp_aonclkrst_hp_clk_ctrl()
        .modify(|_, w| w.lp_aonclkrst_hp_mpll_500m_clk_en().bit(on));
}

/// Light sleep calls this function with the caches suspended, so the function must be inlined.
#[inline(always)]
pub(crate) fn set_mpll_frequency(mpll_mhz: u32) {
    // Calibration starts before the analog configuration is written, and stops
    // after the PLL reports that calibration ended.
    // Ref: IDF clk_ll_mpll_set_config_v1 (esp32p4).
    HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .modify(|_, w| w.mspi_cal_stop().clear_bit());

    regi2c::I2C_MPLL_DHREF_DHREF.write_field(3);

    let rstb = regi2c::I2C_MPLL_IR_CAL_RSTB.read();
    regi2c::I2C_MPLL_IR_CAL_RSTB.write_reg(rstb & 0xDF);
    regi2c::I2C_MPLL_IR_CAL_RSTB.write_reg(rstb | (1 << 5));

    // div = freq_mhz/20 - 1, ref_div = 1 -> MPLL = XTAL(40) * (div+1) / (ref_div+1)
    let ref_div: u8 = 1;
    // The arithmetic wraps, because the overflow panic path is in flash.
    let div = (mpll_mhz / 20).wrapping_sub(1) as u8;
    let div_val: u8 = (div << 3) | ref_div;
    regi2c::I2C_MPLL_DIV_REG_ADDR.write_reg(div_val);

    while HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .read()
        .mspi_cal_end()
        .bit_is_clear()
    {
        core::hint::spin_loop();
    }
    HP_SYS_CLKRST::regs()
        .ana_pll_ctrl0()
        .modify(|_, w| w.mspi_cal_stop().set_bit());

    crate::rom::ets_delay_us(10);
}

pub(crate) fn requested_mpll_mhz(clocks: &ClockTree) -> Option<u32> {
    (clocks.mpll_clk_refcount > 0).then(|| unwrap!(clocks.mpll_clk).value() / 1_000_000)
}

/// A stopped MPLL takes its rate in `enable_mpll_clk_impl`. The P4 cannot change the rate of the
/// running MPLL: PSRAM runs from the MPLL.
fn configure_mpll_clk_impl(
    clocks: &mut ClockTree,
    old_config: Option<MpllClkConfig>,
    new_config: MpllClkConfig,
) {
    assert!(
        clocks.mpll_clk_refcount == 0 || old_config == Some(new_config),
        "The MPLL rate cannot change while the MPLL runs"
    );
}

// CPU_ROOT_CLK, CPU_CLK, MEM_CLK, SYS_CLK and APB_CLK: `bus_clock_update_exit_impl` writes the
// registers.

fn configure_cpu_root_clk_impl(
    _group: &mut BusClockUpdate<'_>,
    _old_selector: Option<CpuRootClkConfig>,
    _new_selector: CpuRootClkConfig,
) {
}

fn configure_cpu_clk_impl(
    _group: &mut BusClockUpdate<'_>,
    _old_config: Option<CpuClkConfig>,
    _new_config: CpuClkConfig,
) {
}

fn configure_mem_clk_impl(
    _group: &mut BusClockUpdate<'_>,
    _old_config: Option<MemClkConfig>,
    _new_config: MemClkConfig,
) {
}

fn configure_sys_clk_impl(
    _group: &mut BusClockUpdate<'_>,
    _old_config: Option<SysClkConfig>,
    _new_config: SysClkConfig,
) {
}

fn configure_apb_clk_impl(
    _group: &mut BusClockUpdate<'_>,
    _old_config: Option<ApbClkConfig>,
    _new_config: ApbClkConfig,
) {
}

fn cpu_root_clk_selection() -> CpuRootClkConfig {
    match LP_AON_CLKRST::regs()
        .lp_aonclkrst_hp_clk_ctrl()
        .read()
        .lp_aonclkrst_hp_root_clk_src_sel()
        .bits()
    {
        0 => CpuRootClkConfig::Xtal,
        1 => CpuRootClkConfig::Cpll,
        _ => CpuRootClkConfig::RcFast,
    }
}

// The bus clock update does not control the selection. It applies at once.
fn write_cpu_root_clk(selector: CpuRootClkConfig) {
    //      LP_AON_CLKRST.hp_clk_ctrl.hp_root_clk_src_sel: 0=XTAL, 1=CPLL, 2=RC_FAST
    let sel = match selector {
        CpuRootClkConfig::Xtal => 0,
        CpuRootClkConfig::Cpll => 1,
        CpuRootClkConfig::RcFast => 2,
    };
    LP_AON_CLKRST::regs()
        .lp_aonclkrst_hp_clk_ctrl()
        .modify(|_, w| unsafe { w.lp_aonclkrst_hp_root_clk_src_sel().bits(sel) });
}

fn write_cpu_clk_divider(divider: u8) {
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl0()
        .modify(|_, w| unsafe {
            w.cpu_clk_div_num().bits(divider);
            w.cpu_clk_div_numerator().bits(0);
            w.cpu_clk_div_denominator().bits(0)
        });
}

fn write_mem_clk_divider(divider: u8) {
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl1()
        .modify(|_, w| unsafe {
            w.mem_clk_div_num().bits(divider);
            w.mem_clk_div_numerator().bits(0);
            w.mem_clk_div_denominator().bits(0)
        });
}

fn write_sys_clk_divider(divider: u8) {
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl1()
        .modify(|_, w| unsafe { w.sys_clk_div_num().bits(divider) });
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl2()
        .modify(|_, w| unsafe {
            w.sys_clk_div_numerator().bits(0);
            w.sys_clk_div_denominator().bits(0)
        });
}

fn write_apb_clk_divider(divider: u8) {
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl2()
        .modify(|_, w| unsafe {
            w.apb_clk_div_num().bits(divider);
            w.apb_clk_div_numerator().bits(0)
        });
    HP_SYS_CLKRST::regs()
        .root_clk_ctrl3()
        .modify(|_, w| unsafe { w.apb_clk_div_denominator().bits(0) });
}

// Light sleep. These functions write the registers, but do not change the configuration that the
// clock tree stores.
// See <https://github.com/espressif/esp-idf/blob/383dda6c182/components/esp_hw_support/port/esp32p4/rtc_clk.c#L520-L526>.

pub(crate) fn switch_cpu_clock_to_xtal(_clocks: &mut ClockTree) {
    set_cpu_clocks(CpuClocks::XTAL);
}

/// The CPLL loses its calibration in the sleep.
pub(crate) fn restore_cpu_clock(clocks: &mut ClockTree) {
    if clocks.cpll_clk_refcount > 0 {
        configure_cpll_clk_impl(clocks, None, unwrap!(clocks.cpll_clk));
    }
    set_cpu_clocks(CpuClocks::configured(clocks));
}

// IOMUX_FUNCTION_CLOCK

fn configure_iomux_function_clock_impl(
    _clocks: &mut ClockTree,
    _old_config: Option<IomuxFunctionClockConfig>,
    new_config: IomuxFunctionClockConfig,
) {
    HP_SYS_CLKRST::regs()
        .peri_clk_ctrl26()
        .modify(|_, w| unsafe {
            w.iomux_clk_src_sel().bit(matches!(
                new_config.source,
                IomuxFunctionClockSource::PllF80m
            ));
            w.iomux_clk_div_num().bits(new_config.div_num as u8)
        });
}

// LP_FAST_CLK mux
fn configure_lp_fast_clk_impl(
    _clocks: &mut ClockTree,
    _old_selector: Option<LpFastClkConfig>,
    new_selector: LpFastClkConfig,
) {
    LP_AON_CLKRST::regs()
        .lp_aonclkrst_lp_clk_conf()
        .modify(|_, w| unsafe {
            w.lp_aonclkrst_fast_clk_sel().bits(match new_selector {
                LpFastClkConfig::RcFast => 0,
                LpFastClkConfig::XtalD2 => 1,
            })
        });
}

fn configure_lp_peri_clk_impl(
    _clocks: &mut ClockTree,
    _old: Option<LpPeriClkConfig>,
    new: LpPeriClkConfig,
) {
    LP_AON_CLKRST::regs()
        .lp_aonclkrst_lp_clk_conf()
        .modify(|_, w| unsafe { w.lp_aonclkrst_lp_peri_div_num().bits(new.divisor() as u8) });
}

// LP_SLOW_CLK mux
fn configure_lp_slow_clk_impl(
    _clocks: &mut ClockTree,
    _old_selector: Option<LpSlowClkConfig>,
    new_selector: LpSlowClkConfig,
) {
    LP_AON_CLKRST::regs()
        .lp_aonclkrst_lp_clk_conf()
        .modify(|_, w| unsafe {
            w.lp_aonclkrst_slow_clk_sel().bits(match new_selector {
                LpSlowClkConfig::RcSlow => 0,
                #[cfg(use_xtal32k)]
                LpSlowClkConfig::Xtal32k => 1,
                // LpSlowClkConfig::Rc32k => 2,
                LpSlowClkConfig::OscSlow => 3,
            })
        });
}

// Per-instance clock impl for TIMG

impl PcntInstance {
    // PCNT_FUNCTION_CLOCK

    fn enable_function_clock_impl(self, _clocks: &mut ClockTree, _en: bool) {
        // Nothing to do.
    }
}

impl SdmInstance {
    // SDM_FUNCTION_CLOCK

    fn enable_function_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        crate::peripherals::GPIO_SD::regs()
            .sigmadelta_misc()
            .modify(|_, w| w.function_clk_en().bit(en));
    }
}
impl TimgInstance {
    fn enable_function_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        match self {
            TimgInstance::Timg0 => HP_SYS_CLKRST::regs().peri_clk_ctrl20().modify(|_, w| {
                w.timergrp0_t0_clk_en().bit(en);
                w.timergrp0_t1_clk_en().bit(en)
            }),
            TimgInstance::Timg1 => HP_SYS_CLKRST::regs().peri_clk_ctrl21().modify(|_, w| {
                w.timergrp1_t0_clk_en().bit(en);
                w.timergrp1_t1_clk_en().bit(en)
            }),
        };
    }

    fn configure_function_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<TimgFunctionClockConfig>,
        new_config: TimgFunctionClockConfig,
    ) {
        let bits = match new_config {
            TimgFunctionClockConfig::XtalClk => 0,
            TimgFunctionClockConfig::RcFastClk => 1,
            TimgFunctionClockConfig::PllF80m => 2,
        };
        match self {
            TimgInstance::Timg0 => HP_SYS_CLKRST::regs()
                .peri_clk_ctrl20()
                .modify(|_, w| unsafe {
                    w.timergrp0_t0_src_sel().bits(bits);
                    w.timergrp0_t1_src_sel().bits(bits)
                }),
            TimgInstance::Timg1 => HP_SYS_CLKRST::regs()
                .peri_clk_ctrl21()
                .modify(|_, w| unsafe {
                    w.timergrp1_t0_src_sel().bits(bits);
                    w.timergrp1_t1_src_sel().bits(bits)
                }),
        };
    }

    fn enable_wdt_clock_impl(self, _clocks: &mut ClockTree, _en: bool) {}

    fn configure_wdt_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<TimgWdtClockConfig>,
        _new_config: TimgWdtClockConfig,
    ) {
        // TODO: Configure TIMG WDT clock source
    }
}

impl RmtInstance {
    // RMT_SCLK

    fn enable_sclk_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl22()
            .modify(|_, w| w.rmt_clk_en().bit(en));
    }

    fn configure_sclk_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<RmtSclkConfig>,
        new_config: RmtSclkConfig,
    ) {
        // Register values: 0 = XTAL, 1 = RC_FAST, 2 = PLL_F80M.
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl22()
            .modify(|_, w| unsafe {
                w.rmt_clk_src_sel().bits(match new_config {
                    RmtSclkConfig::XtalClk => 0,
                    RmtSclkConfig::RcFastClk => 1,
                    RmtSclkConfig::PllF80m => 2,
                })
            });
    }
}

impl ParlIoInstance {
    // PARL_IO_RX_CLOCK

    fn enable_rx_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl117()
            .modify(|_, w| w.parlio_rx_clk_en().bit(en));
    }

    fn configure_rx_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<ParlIoClkConfig>,
        new_config: ParlIoClkConfig,
    ) {
        // The driver selects the pad clock (3) itself.
        LP_AON_CLKRST::regs()
            .lp_aonclkrst_hp_clk_ctrl()
            .modify(|_, w| w.lp_aonclkrst_hp_pad_parlio_rx_clk_en().clear_bit());
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl117()
            .modify(|_, w| unsafe {
                w.parlio_rx_clk_src_sel().bits(match new_config {
                    ParlIoClkConfig::XtalClk => 0,
                    ParlIoClkConfig::RcFastClk => 1,
                    ParlIoClkConfig::PllF160m => 2,
                })
            });
    }

    // PARL_IO_TX_CLOCK

    fn enable_tx_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl118()
            .modify(|_, w| w.parlio_tx_clk_en().bit(en));
    }

    fn configure_tx_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<ParlIoClkConfig>,
        new_config: ParlIoClkConfig,
    ) {
        // The driver selects the pad clock (3) itself.
        LP_AON_CLKRST::regs()
            .lp_aonclkrst_hp_clk_ctrl()
            .modify(|_, w| w.lp_aonclkrst_hp_pad_parlio_tx_clk_en().clear_bit());
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl118()
            .modify(|_, w| unsafe {
                w.parlio_tx_clk_src_sel().bits(match new_config {
                    ParlIoClkConfig::XtalClk => 0,
                    ParlIoClkConfig::RcFastClk => 1,
                    ParlIoClkConfig::PllF160m => 2,
                })
            });
    }
}

impl LcdCamInstance {
    fn enable_lcd_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl19()
            .modify(|_, w| w.lcd_clk_en().bit(en));
    }

    fn configure_lcd_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<LcdCamLcdClockConfig>,
        new_config: LcdCamLcdClockConfig,
    ) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl19()
            .modify(|_, w| unsafe {
                w.lcd_clk_src_sel().bits(match new_config.sclk() {
                    LcdCamLcdClockSclk::XtalClk => 0,
                    LcdCamLcdClockSclk::PllF160m => 1,
                })
            });
        // The register stores N - 1.
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl110()
            .modify(|_, w| unsafe {
                w.lcd_clk_div_num().bits((new_config.div_num() - 1) as u8);
                w.lcd_clk_div_denominator().bits(new_config.div_a() as u8);
                w.lcd_clk_div_numerator().bits(new_config.div_b() as u8)
            });
    }

    fn enable_cam_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl119()
            .modify(|_, w| w.cam_clk_en().bit(en));
    }

    fn configure_cam_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<LcdCamCamClockConfig>,
        new_config: LcdCamCamClockConfig,
    ) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl119()
            .modify(|_, w| unsafe {
                w.cam_clk_src_sel().bits(match new_config.sclk() {
                    LcdCamCamClockSclk::XtalClk => 0,
                    LcdCamCamClockSclk::PllF160m => 1,
                })
            });
        // The register stores N - 1.
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl120()
            .modify(|_, w| unsafe {
                w.cam_clk_div_num().bits((new_config.div_num() - 1) as u8);
                w.cam_clk_div_denominator().bits(new_config.div_a() as u8);
                w.cam_clk_div_numerator().bits(new_config.div_b() as u8)
            });
    }
}

// System clock impl functions

// Mux enable stubs (mux nodes need enable functions too)
fn enable_cpu_root_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_lp_fast_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_lp_slow_clk_impl(_clocks: &mut ClockTree, _en: bool) {}

// Source clock enable/disable stubs (PLLs, oscillators)
fn enable_rc_fast_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
#[cfg(use_xtal32k)]
fn enable_xtal32k_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_osc_slow_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_rc_slow_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_rc32k_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_xtal_d2_clk_impl(_clocks: &mut ClockTree, _en: bool) {}
fn enable_spll_d3_clock_impl(_clocks: &mut ClockTree, _en: bool) {}

// CRYPTO_CLK

fn enable_crypto_clk_impl(_clocks: &mut ClockTree, _en: bool) {
    // Nothing to do here.
}

fn configure_crypto_clk_impl(
    _clocks: &mut ClockTree,
    _old_config: Option<CryptoClkConfig>,
    new_config: CryptoClkConfig,
) {
    HP_SYS_CLKRST::regs()
        .peri_clk_ctrl25()
        .modify(|_, w| unsafe {
            w.crypto_clk_src_sel().bits(match new_config {
                CryptoClkConfig::Xtal => 0,
                CryptoClkConfig::RcFast => 1,
                CryptoClkConfig::PllF240m => 2,
                CryptoClkConfig::PllF160m => 3,
            })
        });
}

// TIMG_CALIBRATION_CLOCK

fn enable_timg_calibration_clock_impl(_clocks: &mut ClockTree, _en: bool) {
    // Nothing to do here.
}

impl MipiDsiInstance {
    // MIPI_DSI_DPI_CLK
    // HP_SYS_CLKRST.peri_clk_ctrl03: mipi_dsi_dpiclk_{src_sel,div_num,en}

    fn enable_dpi_clk_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl03()
            .modify(|_, w| w.mipi_dsi_dpiclk_en().bit(en));
    }

    fn configure_dpi_clk_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<MipiDsiDpiClkConfig>,
        new_config: MipiDsiDpiClkConfig,
    ) {
        // Register values: 0 = XTAL, 1 = PLL_F240M, 2 = PLL_F160M.
        let src_sel = match new_config.sclk() {
            MipiDsiDpiClkSclk::Xtal => 0,
            MipiDsiDpiClkSclk::PllF240m => 1,
            MipiDsiDpiClkSclk::PllF160m => 2,
        };
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl03()
            .modify(|_, w| unsafe {
                w.mipi_dsi_dpiclk_src_sel().bits(src_sel);
                w.mipi_dsi_dpiclk_div_num().bits(new_config.div_num() as u8)
            });
    }

    // MIPI_DSI_PHY_PLL_REFCLK
    // HP_SYS_CLKRST.peri_clk_ctrl03: mipi_dsi_dphy_pll_refclk_{src_sel,div_num,en}

    fn enable_phy_pll_refclk_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl03()
            .modify(|_, w| w.mipi_dsi_dphy_pll_refclk_en().bit(en));
    }

    fn configure_phy_pll_refclk_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<MipiDsiPhyPllRefclkConfig>,
        new_config: MipiDsiPhyPllRefclkConfig,
    ) {
        // Hardware register: 0=XTAL, 1=APLL (not modelled), 2=CPLL, 3=SPLL, 4=MPLL.
        let src_sel = match new_config.sclk() {
            MipiDsiPhyPllRefclkSclk::Xtal => 0u8,
            MipiDsiPhyPllRefclkSclk::Cpll => 2,
            MipiDsiPhyPllRefclkSclk::Spll => 3,
            MipiDsiPhyPllRefclkSclk::Mpll => 4,
        };
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl03()
            .modify(|_, w| unsafe {
                w.mipi_dsi_dphy_pll_refclk_src_sel().bits(src_sel);
                w.mipi_dsi_dphy_pll_refclk_div_num()
                    .bits(new_config.div_num() as u8)
            });
    }

    // MIPI_DSI_PHY_CFG_CLK
    // HP_SYS_CLKRST.peri_clk_ctrl02: mipi_dsi_dphy_clk_src_sel
    // HP_SYS_CLKRST.peri_clk_ctrl03: mipi_dsi_dphy_cfg_clk_en

    fn enable_phy_cfg_clk_impl(self, _clocks: &mut ClockTree, en: bool) {
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl03()
            .modify(|_, w| w.mipi_dsi_dphy_cfg_clk_en().bit(en));
    }

    fn configure_phy_cfg_clk_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<MipiDsiPhyCfgClkConfig>,
        new_config: MipiDsiPhyCfgClkConfig,
    ) {
        // Register values: 0 = PLL_F20M, 1 = RC_FAST, 2 = PLL_F25M.
        let src_sel = match new_config {
            MipiDsiPhyCfgClkConfig::PllF20m => 0,
            MipiDsiPhyCfgClkConfig::RcFast => 1,
            MipiDsiPhyCfgClkConfig::PllF25m => 2,
        };
        HP_SYS_CLKRST::regs()
            .peri_clk_ctrl02()
            .modify(|_, w| unsafe { w.mipi_dsi_dphy_clk_src_sel().bits(src_sel) });
    }
}

fn configure_timg_calibration_clock_impl(
    _clocks: &mut ClockTree,
    _old_config: Option<TimgCalibrationClockConfig>,
    new_config: TimgCalibrationClockConfig,
) {
    HP_SYS_CLKRST::regs()
        .peri_clk_ctrl21()
        .modify(|_, w| unsafe {
            w.timergrp0_tgrt_clk_src_sel().bits(match new_config {
                TimgCalibrationClockConfig::MpllClk => 0,
                TimgCalibrationClockConfig::SpllClk => 1,
                TimgCalibrationClockConfig::CpllClk => 2,
                TimgCalibrationClockConfig::RcFastDivClk => 7,
                TimgCalibrationClockConfig::RcSlowClk => 8,
                #[cfg(use_xtal32k)]
                TimgCalibrationClockConfig::Xtal32kClk => 10,
            })
        });
}

impl PsramInstance {
    // PSRAM_FUNCTION_CLOCK

    fn enable_function_clock_impl(self, _clocks: &mut ClockTree, en: bool) {
        gate_psram_clock(en);
    }

    fn configure_function_clock_impl(
        self,
        _clocks: &mut ClockTree,
        _old_config: Option<PsramFunctionClockConfig>,
        new_config: PsramFunctionClockConfig,
    ) {
        select_psram_clock(new_config);
    }

    #[inline(always)]
    fn enable_function_clock_early_impl(self, _clocks: &mut ClockTree) {
        if !adopting() {
            gate_psram_clock(true);
        }
    }

    #[inline(always)]
    fn configure_function_clock_early_impl(
        self,
        _clocks: &mut ClockTree,
        config: PsramFunctionClockConfig,
    ) {
        if !adopting() {
            select_psram_clock(config);
        }
    }
}

#[inline(always)]
fn gate_psram_clock(en: bool) {
    HP_SYS_CLKRST::regs().peri_clk_ctrl00().modify(|_, w| {
        w.psram_pll_clk_en().bit(en);
        w.psram_core_clk_en().bit(en)
    });
}

#[inline(always)]
fn select_psram_clock(config: PsramFunctionClockConfig) {
    HP_SYS_CLKRST::regs()
        .peri_clk_ctrl00()
        .modify(|_, w| unsafe {
            w.psram_clk_src_sel().bits(match config {
                PsramFunctionClockConfig::Xtal => 0,
                PsramFunctionClockConfig::Mpll => 1,
                PsramFunctionClockConfig::Spll => 2,
                PsramFunctionClockConfig::Cpll => 3,
            })
        });
}
