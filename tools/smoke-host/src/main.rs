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
mod host {
    use std::ffi::c_void;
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
        "sub rsp, 0x40",
        ".seh_stackalloc 0x40",
        ".seh_endprologue",
        "mov eax, [rcx]",
        "mov [rsp + 0x30], eax",
        "mov edi, edx",
        "lea r10, [rsp + 0x30]",
        ".byte 0x48, 0x89, 0x04, 0x24", // padding that matches ?? 89 ?? ??
        ".byte 0x8B, 0x45, 0x00, 0x89, 0x45, 0x00", // mov eax,[rbp]; mov [rbp],eax
        ".byte 0x8B, 0xD7",             // mov edx, edi
        ".byte 0x49, 0x8D, 0x4A, 0x00", // lea rcx, [r10]
        "call add_item",
        "add rsp, 0x40",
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
        // The start of the game's reset routine, calling one other function.
        ".globl reset_player",
        ".seh_proc reset_player",
        "reset_player:",
        ".byte 0x48, 0x8B, 0xC4, 0x55, 0x57, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0x68, 0xA1",
        ".byte 0x48, 0x81, 0xEC, 0x00, 0x01, 0x00, 0x00, 0x48, 0xC7, 0x45, 0x9F, 0xFE, 0xFF, 0xFF, 0xFF",
        ".byte 0x48, 0x89, 0x58, 0x08, 0x48, 0x89, 0x70, 0x20, 0x48, 0x8B, 0x05, 0, 0, 0, 0",
        ".byte 0x48, 0x33, 0xC4, 0x48, 0x89, 0x45, 0x2F, 0x45, 0x8B, 0xF0, 0x48, 0x8B, 0xFA, 0x8B, 0xF1, 0xF7, 0xC1",
        ".long 0",
        ".seh_endprologue",
        "call add_item_announced",
        "ret",
        ".seh_endproc",
        // int (const int* item, int quantity, ...), and the code that calls it to empty a chest.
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
        add_item = sym on_add_item,
        announced = sym on_announced,
    );

    unsafe extern "system" {
        fn flag_man_site();
        fn game_data_site();
        fn grant_site(item: *const i32, quantity: i32);
        fn new_entry(inventory: *mut u8, handle: *const u32, quantity: i32) -> i32;
        fn reset_player();
        fn chest_site();
        fn add_from_chest(item: *const i32, quantity: i32) -> i32;
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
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
    static mut GRANTED: (i32, i32) = (0, 0);

    #[inline(never)]
    extern "system" fn on_add_item(item: *const i32, quantity: i32) {
        unsafe { GRANTED = (item.read(), quantity) };
    }

    #[inline(never)]
    extern "system" fn on_announced(item: *const i32, quantity: i32) {
        unsafe { GRANTED = (-item.read(), quantity) };
    }

    fn granted() -> (i32, i32) {
        unsafe { std::ptr::addr_of!(GRANTED).read_volatile() }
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

    /// The script of a mission: event 0 hands event 2660 to the state machine, and event 2660
    /// waits for character 200 to run out of AP.
    fn mission_script() -> Block {
        const SIZE: u32 = 0x200;
        let script = Block::new(SIZE as usize);
        for (i, word) in [0x0044_5645, 0xFF01_FF00u32, 0xCD, SIZE, 2].into_iter().enumerate() {
            script.put(i * 4, word);
        }
        // Where events, instructions, parameters and arguments start.
        for (at, start) in [(0x18, 0x90u64), (0x28, 0xF0), (0x58, 0x150), (0x78, 0x150)] {
            script.put(at, start);
        }
        for (at, [id, count, first]) in [(0x90, [0u64, 1, 0]), (0xC0, [2660, 2, 0x20])] {
            script.put(at, id);
            script.put(at + 8, count);
            script.put(at + 16, first);
        }
        let mut data = 0;
        let instructions: [([u32; 2], &[u32]); 3] =
            [([2000, 7], &[0, 2660, 0]), ([4, 2], &[0, 200, 0]), ([2004, 8], &[0, 0])];
        for (i, (kind, args)) in instructions.into_iter().enumerate() {
            let at = 0xF0 + i * 0x20;
            script.put(at, kind);
            script.put(at + 8, args.len() as u64 * 4);
            script.put(at + 16, data);
            for arg in args {
                script.put(0x150 + data as usize, *arg);
                data += 4;
            }
        }
        script
    }

    pub fn main() {
        std::hint::black_box((
            flag_man_site as *const (),
            game_data_site as *const (),
            reset_player as *const (),
            chest_site as *const (),
        ));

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
        player.put(0x610, list.0);
        player.put(0x618, 4i32);
        list.put(0x00, 1i32);
        list.put(0x04, 0x53DF_D240u32); // AG-J-098 JOSO
        list.put(0x08, 1i32);

        open_window();
        unsafe {
            EVENT_FLAG_MAN = man.0;
            GAME_DATA_MAN = gdm.0;
            assert!(
                !LoadLibraryA(c"ac6_roguelike.dll".as_ptr().cast()).is_null(),
                "DLL did not load"
            );
        }
        sleep(Duration::from_millis(2500));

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
        sleep(Duration::from_millis(800));

        let added = unsafe { new_entry(Block::new(0x1000).0, &1, 7) };
        assert_eq!(added, 7, "the hook must pass the call through");

        let chest_item = 50_070_300i32;
        assert_eq!(unsafe { add_from_chest(&chest_item, 1) }, 0);
        assert_eq!(
            granted(),
            (chest_item, 1),
            "the hook must pass the chest's item through"
        );

        // F2 replaces the wait at the start of event 2660 with the instruction that does nothing.
        let mission = mission_script();
        let instruction = |at: usize| (0..0x20).map(|i| mission.get(at + i)).collect::<Vec<_>>();
        press(0x71);
        sleep(Duration::from_millis(1500));
        assert_eq!(instruction(0x110), instruction(0x130), "the wait must be gone");
        assert_eq!(mission.get(0xF0 + 4), 7, "other instructions must stay");
        blocks.put(progress, 0x60u8);
        sleep(Duration::from_millis(300));
        blocks.put(progress, 0x70u8);
        sleep(Duration::from_millis(300));

        // F1 does nothing between missions.
        press(0x70);
        sleep(Duration::from_millis(200));
        assert_eq!(granted(), (chest_item, 1), "F1 must wait for the garage");
        blocks.put(125 + 11 / 8, 0x10u8); // 5011
        press(0x70);
        sleep(Duration::from_millis(200));
        assert!(granted().0 < 0 && granted().1 == 1, "F1 must use the reward function");

        // F9 has to save these two files, and only once.
        let machine = Block::new(0x200);
        for (i, word) in [0x4C53_7366, 1, 3, 3, 0x54, 0x100u32].into_iter().enumerate() {
            machine.put(i * 4, word);
        }
        machine.put(0x168, 0x5EED_5EEDu32);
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
        sleep(Duration::from_millis(500));
        println!("host finished");
        std::process::exit(0);
    }
}
