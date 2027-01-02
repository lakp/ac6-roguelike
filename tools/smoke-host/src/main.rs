//! Stands in for the game: contains code matching the DLL's patterns and builds the
//! structures they lead to, then loads the DLL and changes things for it to notice.

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only; run tools/smoke-test.sh");
}

#[cfg(windows)]
fn main() {
    host::main();
}

#[cfg(windows)]
mod windows;

#[cfg(windows)]
mod host {
    use crate::windows;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::thread::sleep;
    use std::time::Duration;

    // Each function reproduces the instruction bytes one pattern looks for.
    std::arch::global_asm!(
        ".globl flag_man_site",
        "flag_man_site:",
        ".byte 0x48, 0x8B, 0x35", // mov rsi, [rip + EVENT_FLAG_MAN]
        ".long {flags} - . - 4",
        ".byte 0x83, 0xF8, 0xFF, 0x0F, 0x44, 0xC1, 0xC3",
        ".globl game_data_site",
        "game_data_site:",
        ".byte 0x48, 0x8B, 0x05", // mov rax, [rip + GAME_DATA_MAN]
        ".long {data} - . - 4",
        ".byte 0x48, 0x85, 0xC0, 0x74, 0x04, 0x48, 0x8B, 0x40, 0x58, 0xC3",
        // extern "system" fn(item: *const i32, quantity: i32): calls add_item(item, quantity).
        ".globl grant_site",
        ".seh_proc grant_site",
        "grant_site:",
        "push rdi",
        ".seh_pushreg rdi",
        "push rbp",
        ".seh_pushreg rbp",
        "sub rsp, 0x48",
        ".seh_stackalloc 0x48",
        ".seh_endprologue",
        "lea rbp, [rsp + 0x40]",
        "mov eax, [rcx]",
        "mov [rsp + 0x30], eax",
        "mov edi, edx",
        "lea r10, [rsp + 0x30]",
        ".byte 0x48, 0x89, 0x04, 0x24", // padding that matches ?? 89 ?? ??
        ".byte 0x8B, 0x45, 0x00, 0x89, 0x45, 0x00", // mov eax,[rbp]; mov [rbp],eax
        ".byte 0x8B, 0xD7",             // mov edx, edi
        ".byte 0x49, 0x8D, 0x4A, 0x00", // lea rcx, [r10]
        "call add_item",
        "add rsp, 0x48",
        "pop rbp",
        "pop rdi",
        "ret",
        ".seh_endproc",
        // The two add-item functions, next to each other like the game's.
        ".globl add_item",
        ".seh_proc add_item",
        "add_item:",
        "sub rsp, 0x28",
        ".seh_stackalloc 0x28",
        ".seh_endprologue",
        "call {add_item}",
        "add rsp, 0x28",
        "ret",
        ".seh_endproc",
        ".globl add_item_announced",
        ".seh_proc add_item_announced",
        "add_item_announced:",
        "sub rsp, 0x38",
        ".seh_stackalloc 0x38",
        ".seh_endprologue",
        "call {announced}",
        "add rsp, 0x38",
        "ret",
        ".seh_endproc",
        // extern "system" fn(item: *const i32, announce: bool) -> bool: gives a part in the story.
        ".p2align 4",
        ".globl give_fixed",
        ".seh_proc give_fixed",
        "give_fixed:",
        ".byte 0x40, 0x55", // push rbp
        ".seh_pushreg rbp",
        "push rsi",
        ".seh_pushreg rsi",
        "push rdi",
        ".seh_pushreg rdi",
        "sub rsp, 0x30",
        ".seh_stackalloc 0x30",
        ".seh_endprologue",
        "mov qword ptr [rsp + 0x20], -2",
        "mov [rsp + 0x50], rbx",
        ".byte 0x0F, 0xB6, 0xEA, 0x48, 0x8B, 0xF9, 0x32, 0xDB", // save arguments; xor bl, bl
        ".byte 0x48, 0x8B, 0x05",                               // mov rax, [rip + GAME_DATA_MAN]
        ".long {data} - . - 4",
        ".byte 0x48, 0x8B, 0x70, 0x40, 0x48, 0x85, 0xF6, 0x0F, 0x84, 0, 0, 0, 0", // unused branch
        "lea rax, [rsp + 0x60]",
        "mov edx, 1",
        "call {add_item}",
        "mov eax, 1",
        "mov rbx, [rsp + 0x50]",
        "add rsp, 0x30",
        "pop rdi",
        "pop rsi",
        "pop rbp",
        "ret",
        ".seh_endproc",
        // extern "system" fn(out: &mut List, dlc: *const i32) -> out: lists the parts of a DLC. This one only
        // lists the first, and only the instructions that the pattern has are the game's.
        ".p2align 4",
        ".globl dlc_parts",
        ".seh_proc dlc_parts",
        "dlc_parts:",
        ".byte 0x40, 0x57", // push rdi
        ".seh_pushreg rdi",
        "sub rsp, 0x50",
        ".seh_stackalloc 0x50",
        ".seh_endprologue",
        "mov qword ptr [rsp + 0x28], -2",
        "mov [rsp + 0x68], rbx",
        "mov [rsp + 0x70], rsi",
        ".byte 0x48, 0x8B, 0x05", // mov rax, [rip + GAME_DATA_MAN]
        ".long {data} - . - 4",
        ".byte 0x48, 0x8B, 0xFA, 0x48, 0x8B, 0xD9", // mov rdi, rdx; mov rbx, rcx
        ".fill 83, 1, 0x90",
        "mov dword ptr [rsp + 0x20], 1",
        "cmp dword ptr [rdi], 0",
        "jne 2f",
        "mov edx, 0x2FAF1AC",
        "mov rcx, rbx",
        "call {on_dlc_part}",
        "2:",
        "mov rax, rbx",
        "mov rbx, [rsp + 0x68]",
        "mov rsi, [rsp + 0x70]",
        "add rsp, 0x50",
        "pop rdi",
        "ret",
        ".seh_endproc",
        // extern "system" fn(handler, command, context): runs a state machine's command.
        ".globl handle_command",
        ".seh_proc handle_command",
        "handle_command:",
        "push rsi",
        ".seh_pushreg rsi",
        "push rbx",
        ".seh_pushreg rbx",
        "sub rsp, 0x38",
        ".seh_stackalloc 0x38",
        ".seh_endprologue",
        "mov rbx, rdx",
        ".byte 0x48, 0x8B, 0x02, 0x48, 0x8B, 0xCA, 0xFF, 0x50, 0x10", // the command's number
        ".byte 0x48, 0x63, 0xF0, 0x81, 0xFE, 0x03, 0x01, 0x00, 0x00", // cmp esi, 0x103
        "mov rcx, rbx",
        "call {command_item}",
        "mov [rsp + 0x30], eax",
        "lea rcx, [rsp + 0x30]",
        "cmp esi, 250",
        "jne 2f",
        "xor edx, edx",
        "call give_fixed",
        "jmp 3f",
        // What other commands do shows that they ran.
        "2:",
        "mov edx, 1",
        "call {add_item}",
        "3:",
        "add rsp, 0x38",
        "pop rbx",
        "pop rsi",
        "ret",
        // The code for the command after an ending; only its bytes matter.
        ".byte 0x48, 0x8B, 0x0D", // mov rcx, [rip + EVENT_MAN]
        ".long {events} - . - 4",
        ".byte 0x48, 0x8B, 0x89, 0x90, 0, 0, 0", // mov rcx, [rcx + 0x90]
        "call {restart_story}",
        ".byte 0xE9, 0, 0, 0, 0",
        ".seh_endproc",
        // The start of one of the copy protection's checks.
        ".globl check_site",
        "check_site:",
        ".byte 0x6A, 0x10, 0x48, 0xF7, 0xC4, 0x0F, 0, 0, 0, 0xC3",
        // The code that hands each of them on; only its bytes matter.
        "announce_site:",
        "lea r8, [rip + add_item]",
        ".byte 0x8B, 0xD3, 0x48, 0x8D, 0x4C, 0x24, 0x48", // mov edx, ebx; lea rcx, [rsp + 0x48]
        "call new_entry",
        ".byte 0x84, 0xC0, 0x74, 0x00",
        "lea r8, [rip + add_item_announced]",
        ".byte 0x8B, 0xD3, 0x48, 0x8D, 0x4C, 0x24, 0x48",
        "call new_entry",
        ".byte 0x84, 0xC0, 0x74, 0x00, 0xC3",
        // extern "system" fn(mode, player, row): gives the player the start of a new game.
        ".p2align 4",
        ".globl reset_player",
        ".seh_proc reset_player",
        "reset_player:",
        ".byte 0x48, 0x8B, 0xC4, 0x55, 0x57, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0x68, 0xA1",
        ".byte 0x48, 0x81, 0xEC, 0x00, 0x01, 0x00, 0x00, 0x48, 0xC7, 0x45, 0x9F, 0xFE, 0xFF, 0xFF, 0xFF",
        ".byte 0x48, 0x89, 0x58, 0x08, 0x48, 0x89, 0x70, 0x20, 0x48, 0x8B, 0x05, 0, 0, 0, 0",
        ".byte 0x48, 0x33, 0xC4, 0x48, 0x89, 0x45, 0x2F, 0x45, 0x8B, 0xF0, 0x48, 0x8B, 0xFA, 0x8B, 0xF1, 0xF7, 0xC1",
        ".long 0",
        ".seh_endprologue",
        "mov r8d, r14d",
        "call {on_reset}",
        "mov rbx, [rsp + 0x130]",
        "mov rsi, [rsp + 0x148]",
        "add rsp, 0x100",
        "pop r15",
        "pop r14",
        "pop r12",
        "pop rdi",
        "pop rbp",
        "ret",
        ".seh_endproc",
        // int (const int* item, int quantity, ...), and the code that calls it to empty a chest.
        ".p2align 4",
        ".globl add_from_chest",
        ".seh_proc add_from_chest",
        "add_from_chest:",
        "sub rsp, 0x48",
        ".seh_stackalloc 0x48",
        ".seh_endprologue",
        "call {add_item}",
        "xor eax, eax",
        "add rsp, 0x48",
        "ret",
        ".seh_endproc",
        ".globl chest_site",
        "chest_site:",
        ".byte 0x89, 0x75, 0x6F, 0x8B, 0xD3, 0x48, 0x8D, 0x4D, 0x6F",
        "call add_from_chest",
        ".byte 0x85, 0xC0, 0x74, 0x00",
        ".byte 0x49, 0x83, 0xBF, 0xD0, 0, 0, 0, 0x06, 0x89, 0x75, 0xAF, 0x89, 0x5D, 0xB3, 0x44, 0x88, 0x6D, 0xB7",
        ".byte 0x73, 0x10, 0x49, 0x8D, 0x8F, 0x80, 0, 0, 0, 0x48, 0x8D, 0x55, 0xAF",
        "call add_item",
        "ret",
        // extern "system" fn(manager, const Lot*): hands out what a chest holds.
        ".p2align 4",
        ".globl empty_chest",
        ".seh_proc empty_chest",
        "empty_chest:",
        ".byte 0x4C, 0x8B, 0xDC", // mov r11, rsp
        "push rbp",
        ".seh_pushreg rbp",
        "push r15",
        ".seh_pushreg r15",
        ".byte 0x49, 0x8D, 0x6B, 0xA1", // lea rbp, [r11 - 0x5f]
        "sub rsp, 0xC8",
        ".seh_stackalloc 0xC8",
        ".seh_endprologue",
        ".byte 0x8B, 0x02, 0x4C, 0x8B, 0xF9, 0x85, 0xC0, 0x0F, 0x84", // return if the lot is empty
        ".long 3f - . - 4",
        ".byte 0x49, 0x89, 0x5B, 0x08", // mov [r11 + 8], rbx
        "3:",
        "mov rcx, rdx",
        "call {on_lot}",
        "add rsp, 0xC8",
        "pop r15",
        "pop rbp",
        "ret",
        ".seh_endproc",
        // The functions for Loghunt rewards, and code that calls them like the game's.
        ".p2align 4",
        ".globl loghunt_rewards",
        ".seh_proc loghunt_rewards",
        "loghunt_rewards:",
        "sub rsp, 0x28",
        ".seh_stackalloc 0x28",
        ".seh_endprologue",
        "call {on_rewards}",
        "add rsp, 0x28",
        "ret",
        ".seh_endproc",
        ".p2align 4",
        ".globl loghunt_state",
        ".seh_proc loghunt_state",
        "loghunt_state:",
        "sub rsp, 0x28",
        ".seh_stackalloc 0x28",
        ".seh_endprologue",
        "call {on_state}",
        "add rsp, 0x28",
        "ret",
        ".seh_endproc",
        ".p2align 4",
        ".globl loghunt_grow",
        ".seh_proc loghunt_grow",
        "loghunt_grow:",
        "sub rsp, 0x28",
        ".seh_stackalloc 0x28",
        ".seh_endprologue",
        "call {on_grow}",
        "add rsp, 0x28",
        "ret",
        ".seh_endproc",
        ".globl results_site",
        "results_site:",
        ".byte 0x48, 0x8B, 0x48, 0x40",
        "call loghunt_rewards",
        ".byte 0x90, 0x48, 0x8D, 0x54, 0x24, 0x30, 0x48, 0x8B, 0x4B, 0x08",
        "call loghunt_grow",
        ".byte 0x4C, 0x8D, 0x44, 0x24, 0x30, 0x48, 0x8B, 0x13, 0x48, 0x8B, 0xCF",
        "call loghunt_grow",
        ".byte 0xC3",
        ".globl loghunt_site",
        "loghunt_site:",
        ".byte 0x48, 0x8D, 0x55, 0x50, 0x49, 0x8B, 0xCF",
        "call loghunt_state",
        ".byte 0x83, 0xF8, 0x01, 0x0F, 0x85, 0, 0, 0, 0, 0x48, 0x8D, 0x45, 0x50, 0x48, 0x89, 0x45, 0x58",
        ".byte 0x8B, 0x45, 0x40, 0x89, 0x45, 0x50, 0xBA, 1, 0, 0, 0, 0x48, 0x8D, 0x4D, 0x50",
        "call add_item",
        ".byte 0x84, 0xC0, 0x0F, 0x84, 0, 0, 0, 0, 0x49, 0x8B, 0x46, 0x10, 0x48, 0x8D, 0x4D, 0x40",
        ".byte 0x48, 0x3B, 0xC8, 0x73, 0x47, 0x49, 0x8B, 0x4E, 0x08, 0x48, 0x8D, 0x55, 0x40, 0x48, 0x3B, 0xCA",
        ".byte 0x77, 0x3A, 0x48, 0x8D, 0x75, 0x40, 0x48, 0x2B, 0xF1, 0x48, 0xC1, 0xFE, 0x02",
        ".byte 0x49, 0x3B, 0x46, 0x18, 0x75, 0x0D, 0xBA, 1, 0, 0, 0, 0x49, 0x8B, 0xCE",
        "call loghunt_grow",
        ".byte 0xC3",
        // int (inventory, const u32* handle, int quantity, ...): returns the quantity.
        ".globl new_entry",
        ".seh_proc new_entry",
        "new_entry:",
        ".byte 0x48, 0x8B, 0xC4", // mov rax, rsp
        "push r12",
        ".seh_pushreg r12",
        "push r14",
        ".seh_pushreg r14",
        "push r15",
        ".seh_pushreg r15",
        "sub rsp, 0x50",
        ".seh_stackalloc 0x50",
        ".seh_endprologue",
        "mov qword ptr [rax - 0x48], -2",
        "mov [rax + 0x08], rbx",
        "mov [rax + 0x10], rbp",
        "mov [rax + 0x18], rsi",
        "mov [rax + 0x20], rdi",
        ".byte 0x45, 0x8B, 0xE1, 0x45, 0x8B, 0xF8, 0x4C, 0x8B, 0xF2, 0x48, 0x8B, 0xE9", // save arguments
        "cmp byte ptr [rsp + 0x98], 0",
        "jne 2f",
        "cmp byte ptr [rcx + 0x99], 0",
        "2:",
        "mov eax, r15d",
        "mov rbx, [rsp + 0x70]",
        "mov rbp, [rsp + 0x78]",
        "mov rsi, [rsp + 0x80]",
        "mov rdi, [rsp + 0x88]",
        "add rsp, 0x50",
        "pop r15",
        "pop r14",
        "pop r12",
        "ret",
        ".seh_endproc",
        flags = sym EVENT_FLAG_MAN,
        data = sym GAME_DATA_MAN,
        events = sym EVENT_MAN,
        restart_story = sym restart_story,
        add_item = sym on_add_item,
        announced = sym on_announced,
        command_item = sym command_item,
        on_dlc_part = sym on_dlc_part,
        on_lot = sym on_lot,
        on_reset = sym on_reset,
        on_rewards = sym on_rewards,
        on_state = sym on_state,
        on_grow = sym on_grow,
    );

    unsafe extern "system" {
        fn flag_man_site();
        fn game_data_site();
        fn grant_site(item: *const i32, quantity: i32);
        fn handle_command(handler: *const Handler, command: *const Command, context: *const u8);
        fn check_site();
        fn dlc_parts(out: &mut List, dlc: *const i32) -> *mut List;
        fn new_entry(inventory: *mut u8, handle: *const u32, quantity: i32) -> i32;
        fn reset_player(mode: i32, player: *const u8, row: i32);
        fn chest_site();
        fn empty_chest(manager: *const u8, lot: *const Lot);
        fn loghunt_rewards(items: &[i32; 2], out: &mut List) -> *mut List;
        fn loghunt_state(items: &[i32; 2], item: *const i32) -> i32;
        fn loghunt_grow(list: &mut List, more: usize);
        fn loghunt_site();
        fn results_site();
        fn add_from_chest(item: *const i32, quantity: i32) -> i32;
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn VirtualProtect(at: *mut c_void, size: usize, protection: u32, old: *mut u32) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExA(
            ex: u32,
            class: *const u8,
            name: *const u8,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> *mut c_void;
        fn SetForegroundWindow(window: *mut c_void) -> i32;
        fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize);
    }

    /// A visible, focused window, so that the DLL accepts key presses.
    fn open_window() {
        const VISIBLE_POPUP: u32 = 0x9000_0000;
        let null = std::ptr::null_mut();
        unsafe {
            let window = CreateWindowExA(
                0,
                c"STATIC".as_ptr().cast(),
                c"game".as_ptr().cast(),
                VISIBLE_POPUP,
                0,
                0,
                200,
                200,
                null,
                null,
                null,
                null,
            );
            assert!(!window.is_null(), "no window; is a display available?");
            SetForegroundWindow(window);
        }
    }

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

    fn press(key: u8) {
        const UP: u32 = 2;
        unsafe {
            keybd_event(key, 0, 0, 0);
            sleep(Duration::from_millis(150));
            keybd_event(key, 0, UP, 0);
        }
    }

    static mut EVENT_FLAG_MAN: *mut u8 = std::ptr::null_mut();
    static mut GAME_DATA_MAN: *mut u8 = std::ptr::null_mut();
    static mut EVENT_MAN: *mut u8 = std::ptr::null_mut();
    static mut GRANTED: (i32, i32) = (0, 0);
    static mut RESTARTED: usize = 0;
    /// Whether the last reward was given there.
    static ON_GAME_THREAD: AtomicBool = AtomicBool::new(false);

    extern "system" fn restart_story(flow: usize) {
        unsafe { RESTARTED = flow };
    }

    #[inline(never)]
    extern "system" fn on_add_item(item: *const i32, quantity: i32) {
        unsafe { GRANTED = (item.read(), quantity) };
    }

    #[inline(never)]
    extern "system" fn on_announced(item: *const i32, quantity: i32) {
        unsafe { GRANTED = (-item.read(), quantity) };
        ON_GAME_THREAD.store(windows::is_game_thread(), SeqCst);
    }

    /// How many items a chest holds, and for each its ID, quantity and something else.
    #[repr(C)]
    struct Lot(i32, [[i32; 3]; 6]);

    static mut HANDED_OUT: Lot = Lot(0, [[0; 3]; 6]);

    #[inline(never)]
    extern "system" fn on_lot(lot: *const Lot) {
        unsafe { HANDED_OUT = lot.read() };
    }

    static mut RESET: (i32, i32) = (0, 0);

    extern "system" fn on_reset(mode: i32, _: *const u8, row: i32) {
        unsafe { RESET = (mode, row) };
    }

    fn open_chest(items: &[i32]) -> Lot {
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
    struct Handler(&'static HandlerTable);

    /// The game's list of numbers.
    #[repr(C)]
    struct List {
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
    extern "system" fn on_rewards(items: &[i32; 2], out: &mut List) -> *mut List {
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

    extern "system" fn on_state(_: &[i32; 2], _: *const i32) -> i32 {
        1
    }

    extern "system" fn on_grow(list: &mut List, more: usize) {
        let mut items = list.items().to_vec();
        let used = items.len();
        items.resize(used + more, 0);
        let items = Box::leak(items.into_boxed_slice()).as_mut_ptr_range();
        (list.begin, list.end, list.capacity) = (items.start, unsafe { items.start.add(used) }, items.end);
    }

    fn results(items: &[i32; 2]) -> Vec<i32> {
        unsafe { (*loghunt_rewards(items, &mut List::empty())).items().to_vec() }
    }

    extern "system" fn on_dlc_part(list: &mut List, item: i32) {
        on_grow(list, 1);
        unsafe {
            list.end.write(item);
            list.end = list.end.add(1);
        }
    }

    /// The parts that the garage gives to a player who has the DLC.
    fn parts_of_dlc() -> Vec<i32> {
        unsafe { (*dlc_parts(&mut List::empty(), &0)).items().to_vec() }
    }

    #[repr(C)]
    struct HandlerTable {
        destroy: extern "system" fn(),
        run: unsafe extern "system" fn(*const Handler, *const Command, *const u8),
    }

    static HANDLER: HandlerTable = HandlerTable {
        destroy: nothing,
        run: handle_command,
    };

    extern "system" fn nothing() {}

    #[repr(C)]
    struct Value {
        number: i32,
        unused: i32,
        kind: i32,
    }

    #[repr(C)]
    struct Command {
        table: &'static CommandTable,
        values: [Value; 4],
    }

    #[repr(C)]
    struct CommandTable {
        unused: [extern "system" fn(); 2],
        number: extern "system" fn(&Command) -> i32,
        count: extern "system" fn(&Command) -> i32,
        value: extern "system" fn(&Command, u32) -> *const Value,
    }

    static COMMAND: CommandTable = CommandTable {
        unused: [nothing; 2],
        number: command_number,
        count: command_count,
        value: command_value,
    };

    extern "system" fn command_number(c: &Command) -> i32 {
        c.values[0].number
    }

    extern "system" fn command_count(c: &Command) -> i32 {
        c.values.len() as i32
    }

    extern "system" fn command_value(c: &Command, index: u32) -> *const Value {
        &c.values[index as usize]
    }

    extern "system" fn command_item(c: &Command) -> i32 {
        c.values[1].number << 28 | c.values[2].number
    }

    fn run_command(number: i32, category: i32, row: i32) {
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

    fn granted() -> (i32, i32) {
        unsafe { std::ptr::addr_of!(GRANTED).read_volatile() }
    }

    /// Puts back the first bytes of a function.
    fn undo_hook(function: *mut u8, original: &[u8; 8]) {
        const READ_WRITE_EXECUTE: u32 = 0x40;
        let mut old = 0;
        unsafe {
            assert_ne!(function.cast::<[u8; 8]>().read(), *original, "it was not replaced");
            assert_ne!(VirtualProtect(function.cast(), 8, READ_WRITE_EXECUTE, &mut old), 0);
            function.cast::<[u8; 8]>().write_volatile(*original);
            VirtualProtect(function.cast(), 8, old, &mut old);
        }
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

    pub fn main() {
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
            assert!(
                !LoadLibraryA(c"ac6_roguelike.dll".as_ptr().cast()).is_null(),
                "DLL did not load"
            );
        }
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
}
