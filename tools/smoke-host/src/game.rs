//! The stand-in's side of its functions: the data they lead to, and what they do and note.

use crate::code::*;
use crate::windows;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

pub static mut EVENT_FLAG_MAN: *mut u8 = std::ptr::null_mut();
pub static mut GAME_DATA_MAN: *mut u8 = std::ptr::null_mut();
pub static mut EVENT_MAN: *mut u8 = std::ptr::null_mut();
pub static mut GRANTED: (i32, i32) = (0, 0);
pub static mut RESTARTED: usize = 0;
/// Whether the last reward was given there.
pub static ON_GAME_THREAD: AtomicBool = AtomicBool::new(false);

pub extern "system" fn restart_story(flow: usize) {
    unsafe { RESTARTED = flow };
}

#[inline(never)]
pub extern "system" fn on_add_item(item: *const i32, quantity: i32) {
    unsafe { GRANTED = (item.read(), quantity) };
}

#[inline(never)]
pub extern "system" fn on_announced(item: *const i32, quantity: i32) {
    unsafe { GRANTED = (-item.read(), quantity) };
    ON_GAME_THREAD.store(windows::is_game_thread(), SeqCst);
}

/// How many items a chest holds, and for each its ID, quantity and something else.
#[repr(C)]
pub struct Lot(pub i32, pub [[i32; 3]; 6]);

pub static mut HANDED_OUT: Lot = Lot(0, [[0; 3]; 6]);

#[inline(never)]
pub extern "system" fn on_lot(lot: *const Lot) {
    unsafe { HANDED_OUT = lot.read() };
}

pub static mut RESET: (i32, i32) = (0, 0);

pub extern "system" fn on_reset(mode: i32, _: *const u8, row: i32) {
    unsafe { RESET = (mode, row) };
}

pub fn open_chest(items: &[i32]) -> Lot {
    let mut lot = Lot(items.len() as i32, [[0; 3]; 6]);
    for (entry, item) in lot.1.iter_mut().zip(items) {
        *entry = [*item, 1, 9];
    }
    unsafe {
        empty_chest(std::ptr::null(), &lot);
        std::ptr::addr_of!(HANDED_OUT).read_volatile()
    }
}

/// Handles commands, through a table of functions like the game's.
#[repr(C)]
pub struct Handler(&'static HandlerTable);

/// The game's list of numbers.
#[repr(C)]
pub struct List {
    allocator: usize,
    begin: *mut i32,
    end: *mut i32,
    capacity: *mut i32,
}

impl List {
    fn empty() -> Self {
        let null = std::ptr::null_mut();
        Self {
            allocator: 0,
            begin: null,
            end: null,
            capacity: null,
        }
    }
    fn items(&self) -> &[i32] {
        match self.begin.is_null() {
            true => &[],
            false => unsafe { std::slice::from_raw_parts(self.begin, self.end.offset_from(self.begin) as usize) },
        }
    }
}

/// Goes through both rewards like the game, which gives those that are due.
pub extern "system" fn on_rewards(items: &[i32; 2], out: &mut List) -> *mut List {
    let none = std::ptr::null_mut();
    (out.begin, out.end, out.capacity) = (none, none, none);
    for item in items {
        unsafe {
            if loghunt_state(items, item) == 1 {
                on_add_item(item, 1);
                loghunt_grow(out, 1);
                out.end.write(*item);
                out.end = out.end.add(1);
            }
        }
    }
    out
}

pub extern "system" fn on_state(_: &[i32; 2], _: *const i32) -> i32 {
    1
}

pub extern "system" fn on_grow(list: &mut List, more: usize) {
    let mut items = list.items().to_vec();
    let used = items.len();
    items.resize(used + more, 0);
    let items = Box::leak(items.into_boxed_slice()).as_mut_ptr_range();
    (list.begin, list.end, list.capacity) = (items.start, unsafe { items.start.add(used) }, items.end);
}

pub fn results(items: &[i32; 2]) -> Vec<i32> {
    unsafe { (*loghunt_rewards(items, &mut List::empty())).items().to_vec() }
}

pub extern "system" fn on_dlc_part(list: &mut List, item: i32) {
    on_grow(list, 1);
    unsafe {
        list.end.write(item);
        list.end = list.end.add(1);
    }
}

/// The parts that the garage gives to a player who has the DLC.
pub fn parts_of_dlc() -> Vec<i32> {
    unsafe { (*dlc_parts(&mut List::empty(), &0)).items().to_vec() }
}

#[repr(C)]
pub struct HandlerTable {
    destroy: extern "system" fn(),
    run: unsafe extern "system" fn(*const Handler, *const Command, *const u8),
}

pub static HANDLER: HandlerTable = HandlerTable {
    destroy: nothing,
    run: handle_command,
};

pub extern "system" fn nothing() {}

#[repr(C)]
pub struct Value {
    number: i32,
    unused: i32,
    kind: i32,
}

#[repr(C)]
pub struct Command {
    table: &'static CommandTable,
    values: [Value; 4],
}

#[repr(C)]
pub struct CommandTable {
    unused: [extern "system" fn(); 2],
    number: extern "system" fn(&Command) -> i32,
    count: extern "system" fn(&Command) -> i32,
    value: extern "system" fn(&Command, u32) -> *const Value,
}

pub static COMMAND: CommandTable = CommandTable {
    unused: [nothing; 2],
    number: command_number,
    count: command_count,
    value: command_value,
};

pub extern "system" fn command_number(c: &Command) -> i32 {
    c.values[0].number
}

pub extern "system" fn command_count(c: &Command) -> i32 {
    c.values.len() as i32
}

pub extern "system" fn command_value(c: &Command, index: u32) -> *const Value {
    &c.values[index as usize]
}

pub extern "system" fn command_item(c: &Command) -> i32 {
    c.values[1].number << 28 | c.values[2].number
}

pub fn run_command(number: i32, category: i32, row: i32) {
    const INTEGER: i32 = 2;
    let command = Command {
        table: &COMMAND,
        values: [number, category, row, 1].map(|number| Value {
            number,
            unused: 0,
            kind: INTEGER,
        }),
    };
    let handler = std::hint::black_box(Handler(&HANDLER));
    unsafe {
        // Volatile, because the DLL changes the table.
        let run = std::ptr::addr_of!(handler.0.run).read_volatile();
        run(&handler, &command, std::ptr::null());
    }
}

pub fn granted() -> (i32, i32) {
    unsafe { std::ptr::addr_of!(GRANTED).read_volatile() }
}
