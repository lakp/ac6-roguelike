//! Builds the structures that the stand-in's code leads to, then loads the DLL and changes things for it to notice.

use crate::code::*;
use crate::game::*;
use crate::win32::{load_library, open_window, press, undo_hook};
use crate::windows;
use std::sync::atomic::Ordering::SeqCst;
use std::thread::sleep;
use std::time::Duration;

/// The DLL looks for changes four times a second.
const NOTICED: Duration = Duration::from_millis(800);

/// Waits until the DLL says that it has started, and has looked around once.
fn wait_until_ready() {
    for _ in 0..300 {
        sleep(Duration::from_millis(100));
        if std::fs::read_to_string("ac6-roguelike.log").is_ok_and(|log| log.contains("--- ready")) {
            return sleep(NOTICED);
        }
    }
    panic!("the DLL did not start");
}

/// The same without a log: waits until the DLL has changed the game.
fn wait_until_hidden() {
    for _ in 0..300 {
        sleep(Duration::from_millis(100));
        if parts_of_dlc().is_empty() {
            return sleep(NOTICED);
        }
    }
    panic!("the DLL did not start");
}

struct Block(*mut u8);

impl Block {
    fn new(len: usize) -> Self {
        Self(Box::leak(vec![0u8; len].into_boxed_slice()).as_mut_ptr())
    }
    fn put<T>(&self, at: usize, v: T) {
        unsafe { self.0.add(at).cast::<T>().write_volatile(v) }
    }
    fn get(&self, at: usize) -> u8 {
        unsafe { self.0.add(at).read_volatile() }
    }
}

pub fn run() {
    std::hint::black_box((
        flag_man_site as *const (),
        game_data_site as *const (),
        chest_site as *const (),
        loghunt_site as *const (),
        results_site as *const (),
        check_site as *const (),
    ));
    let chest_function = empty_chest as *mut u8;
    let chest_code = unsafe { chest_function.cast::<[u8; 8]>().read() };

    // Global flag groups 3 and 5, and one from the mission with mstID 140. Group 5 is the root.
    let (man, head, blocks) = (Block::new(0x40), Block::new(0x40), Block::new(4 * 125));
    let nodes = [3, 5, 2_101_405, 2_101_402].map(|key: i32| (Block::new(0x40), key));
    man.put(0x1C, 1000i32);
    man.put(0x20, 125i32);
    man.put(0x28, blocks.0);
    man.put(0x38, head.0);
    head.put(0x08, nodes[1].0.0);
    head.put(0x19, 1u8);
    for (i, (node, key)) in nodes.iter().enumerate() {
        node.put(0x00, head.0);
        node.put(0x10, head.0);
        node.put(0x20, *key);
        node.put(0x28, 1i32);
        node.put(0x30, i as i32);
    }
    nodes[1].0.put(0x00, nodes[0].0.0);
    nodes[1].0.put(0x10, nodes[2].0.0);
    nodes[2].0.put(0x00, nodes[3].0.0);
    blocks.put(400 / 8, 0x80u8); // 3400
    // 2101405401 is 0x40 here: started. 5402 is 0x20, 5403 0x10, 5404 0x08, 5405 0x04.
    let progress = 250 + 400 / 8;
    blocks.put(progress, 0x40u8);

    let (gdm, player, list) = (Block::new(0x200), Block::new(0x800), Block::new(0x40));
    gdm.put(0x08, player.0);
    player.put(0x630, list.0);
    player.put(0x61C, 64i32);
    player.put(0x670, 67i32);
    list.put(0x00, 1i32);
    list.put(0x04, 0x53DF_D240u32); // AG-J-098 JOSO
    list.put(0x08, 1i32);

    open_window();
    assert_eq!(parts_of_dlc(), [0x2FA_F1AC], "the stand-in has a part to hide");
    unsafe {
        EVENT_FLAG_MAN = man.0;
        GAME_DATA_MAN = gdm.0;
    }
    load_library(c"ac6_roguelike.dll");
    if std::env::args().nth(1).as_deref() == Some("without-log") {
        wait_until_hidden();
        return println!("host finished");
    }
    wait_until_ready();
    unsafe {
        reset_player(2, player.0, 800);
        let reset = std::ptr::addr_of!(RESET).read_volatile();
        assert_eq!(reset, (2, 800), "the hook must pass the reset through");
    }

    blocks.put(400 / 8 + 1, 0x40u8); // 3409
    list.put(0x10, 2i32);
    list.put(0x14, 10_010_100i32); // RF-024 TURNER (R)
    list.put(0x18, 1i32);
    gdm.put(0x40, 1i32);
    let item = 30_270_000i32; // VE-60SNA (R)
    unsafe {
        grant_site(&item, 1);
        assert_eq!(granted(), (item, 1), "hook must pass the grant through");
    }
    sleep(NOTICED);

    let (jailbreak, sna) = ((1, 50_900_000), (0, 30_270_000));
    run_command(251, jailbreak.0, jailbreak.1);
    let other = (jailbreak.0 << 28 | jailbreak.1, 1);
    assert_eq!(granted(), other, "other commands run");
    run_command(250, sna.0, sna.1);
    assert_eq!(granted(), other, "VE-60SNA is blocked");
    run_command(250, jailbreak.0, jailbreak.1);
    assert_eq!(granted(), other, "JAILBREAK is blocked");

    // The garage gives a DLC's parts without a command.
    assert_eq!(parts_of_dlc(), [], "the C3 parts are hidden");
    let log = (4, 13_021_960);
    run_command(250, log.0, log.1);
    assert_eq!(
        granted(),
        (log.0 << 28 | log.1, 1),
        "what is not a part is given as usual"
    );

    // There is no mission here, so the failure menu stays.
    run_command(225, 1, 0);
    assert_eq!(granted(), (1 << 28, 1), "the command for the failure menu runs");
    assert_eq!(unsafe { std::ptr::addr_of!(RESTARTED).read_volatile() }, 0);

    let added = unsafe { new_entry(Block::new(0x1000).0, &1, 7) };
    assert_eq!(added, 7, "the hook must pass the call through");

    let chest_item = 50_070_300i32;
    assert_eq!(unsafe { add_from_chest(&chest_item, 1) }, 0);
    assert_eq!(
        granted(),
        (chest_item, 1),
        "the hook must pass the chest's item through"
    );

    // The ini asks for seven parts for each chest, and three for each Loghunt reward.
    let (combat_log, nebula) = (0x40C6_B308, 10_150_200);
    assert_eq!(open_chest(&[combat_log]).1[0][0], combat_log);
    assert_eq!(granted(), (chest_item, 1), "nothing is added to other chests");
    let Lot(count, entries) = open_chest(&[combat_log, nebula]);
    assert_eq!((count, entries[0]), (6, [combat_log, 1, 9]));
    let parts = entries[1..].iter().filter(|e| e[0] >> 28 != 4 && e[1..] == [1, 9]);
    assert_eq!(parts.count(), 5, "the chest must give parts: {entries:x?}");
    assert!(granted().0 < 0, "the others are given as rewards");

    let shown = results(&[combat_log, nebula]);
    assert_eq!((shown.len(), shown[0]), (4, combat_log), "other rewards stay");
    assert!(shown[1..].iter().all(|i| i >> 28 != 4), "random parts: {shown:x?}");
    assert_eq!(granted(), (-shown[3], 1), "they are given as rewards");
    assert_eq!(
        results(&[combat_log, nebula]),
        [combat_log],
        "only once for each reward"
    );
    unsafe { add_from_chest(&chest_item, 1) };

    // F2 turns on 5051 until the mission's objective counts as met.
    let win = 125 + 51 / 8;
    blocks.put(win, 0x20u8); // 5050
    press(0x71);
    sleep(Duration::from_millis(200));
    assert_eq!(blocks.get(win), 0x30, "F2 must turn on 5051 only");
    blocks.put(progress, 0x60u8);
    sleep(NOTICED);
    assert_eq!(blocks.get(win), 0x20, "5051 must go off again");
    blocks.put(progress, 0x70u8);
    sleep(NOTICED);

    // F1 does nothing between missions.
    windows::open("01_000_FE");
    press(0x70);
    sleep(Duration::from_millis(200));
    press(0x73);
    sleep(Duration::from_millis(200));
    assert_eq!(granted(), (chest_item, 1), "F1 and F4 must wait for the garage");
    // The DLL notices this when the player comes to the garage.
    undo_hook(chest_function, &chest_code);
    blocks.put(125 + 11 / 8, 0x10u8); // 5011
    press(0x70);
    sleep(Duration::from_millis(200));
    assert!(granted().0 < 0 && granted().1 == 1, "F1 must use the reward function");
    assert!(ON_GAME_THREAD.load(SeqCst), "and do so on the game's thread");

    // F4 has the parts reset as soon as the garage's menu is open. What removes parts is missing here.
    press(0x73);
    sleep(Duration::from_millis(200));
    unsafe { GRANTED = (0, 0) };
    windows::open("01_GarageTopMenu");
    sleep(NOTICED);
    let weapon = -granted().0;
    assert!((10_000_000..40_000_000).contains(&weapon), "a random weapon: {weapon}");
    assert!(ON_GAME_THREAD.load(SeqCst));

    // F9 has to save this script, and only once.
    let script = Block::new(0x200);
    for (i, word) in [0x0044_5645, 0xFF01_FF00u32, 0xCD, 0x100, 1].into_iter().enumerate() {
        script.put(i * 4, word);
    }
    script.put(0xFC, 0x5EED_5EEDu32);
    for _ in 0..2 {
        press(0x78);
        sleep(Duration::from_millis(1200));
    }

    // The game tearing its data down must not take the DLL with it.
    man.put(0x38, 0xDEAD_0000u64);
    gdm.put(0x08, 0xDEAD_0000u64);
    sleep(NOTICED);
    windows::close();
    println!("host finished");
    std::process::exit(0);
}
