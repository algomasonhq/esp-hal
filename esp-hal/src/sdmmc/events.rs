//! Who wants the controller's one interrupt, and for what: the slots share its mask, its enable and
//! its route, and each changes its own part only.

/// The parts of `intmask`, each its owner's.
pub(super) struct Events {
    /// The slots in async mode, a bit each.
    awaiting: u32,
    /// The card-interrupt bits of the slots waiting for one.
    cards: u32,
    /// The bits of the command or transfer the engine is on.
    engine: u32,
}

impl Events {
    pub(super) const NONE: Self = Self {
        awaiting: 0,
        cards: 0,
        engine: 0,
    };

    /// What `intmask` lets through, beside what is always let through.
    pub(super) fn mask(&self) -> u32 {
        self.cards | self.engine
    }

    /// `slot` is async from here on: whether it is the only one, so the interrupt is to be enabled.
    pub(super) fn slot_awaits(&mut self, slot: u8) -> bool {
        let first = self.awaiting == 0;
        self.awaiting |= 1 << slot;
        first
    }

    /// `slot`, whose card's interrupt is `card`, is blocking from here on: whether no slot is async
    /// any more, so the interrupt is to be disabled.
    pub(super) fn slot_leaves(&mut self, slot: u8, card: u32) -> bool {
        self.awaiting &= !(1 << slot);
        self.cards &= !card;
        self.awaiting == 0
    }

    /// Whether the card interrupt `card` is waited for.
    pub(super) fn listen(&mut self, card: u32, on: bool) {
        if on {
            self.cards |= card;
        } else {
            self.cards &= !card;
        }
    }

    /// The engine waits for `bits` and nothing else: none once its operation ended.
    pub(super) fn engine_waits_for(&mut self, bits: u32) {
        self.engine = bits;
    }
}
