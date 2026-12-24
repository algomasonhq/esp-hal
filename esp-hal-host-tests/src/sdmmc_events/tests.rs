use super::events::Events;

const CARD_0: u32 = 1 << 16;
const CARD_1: u32 = 1 << 17;
const COMMAND: u32 = 1 << 2;

#[test]
fn a_transfer_on_one_slot_leaves_the_other_listening() {
    let mut events = Events::NONE;
    assert!(events.slot_awaits(1));
    events.listen(CARD_1, true);

    // Slot 0 is async for the length of one transfer.
    assert!(!events.slot_awaits(0), "the interrupt is on already");
    assert_eq!(events.mask(), CARD_1);
    events.engine_waits_for(COMMAND);
    assert_eq!(events.mask(), CARD_1 | COMMAND);
    events.engine_waits_for(0);
    assert!(!events.slot_leaves(0, CARD_0), "slot 1 still awaits it");
    assert_eq!(events.mask(), CARD_1);

    assert!(events.slot_leaves(1, CARD_1));
    assert_eq!(events.mask(), 0);
}

#[test]
fn a_slot_that_leaves_does_not_mask_the_operation_of_the_other() {
    let mut events = Events::NONE;
    events.slot_awaits(0);
    events.slot_awaits(1);
    events.listen(CARD_0, true);
    events.engine_waits_for(COMMAND);
    assert!(!events.slot_leaves(0, CARD_0));
    assert_eq!(events.mask(), COMMAND);
}

#[test]
fn a_wait_that_is_dropped_masks_its_own_card_only() {
    let mut events = Events::NONE;
    events.listen(CARD_0, true);
    events.listen(CARD_1, true);
    events.listen(CARD_0, false);
    assert_eq!(events.mask(), CARD_1);
}
