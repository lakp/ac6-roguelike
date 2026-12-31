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
        "call {add_item}",
        "add rsp, 0x40",
        "pop rdi",
        "ret",
        ".seh_endproc",
        flags = sym EVENT_FLAG_MAN,
        data = sym GAME_DATA_MAN,
        add_item = sym add_item,
    );

    unsafe extern "system" {
        fn flag_man_site();
        fn game_data_site();
        fn grant_site(item: *const i32, quantity: i32);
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
    extern "system" fn add_item(item: *const i32, quantity: i32) {
        unsafe { GRANTED = (item.read(), quantity) };
    }

    struct Block(*mut u8);

    impl Block {
        fn new(len: usize) -> Self {
            Self(Box::leak(vec![0u8; len].into_boxed_slice()).as_mut_ptr())
        }
        fn put<T>(&self, at: usize, v: T) {
            unsafe { self.0.add(at).cast::<T>().write_volatile(v) }
        }
    }

    pub fn main() {
        std::hint::black_box((flag_man_site as *const (), game_data_site as *const ()));

        // Global flag groups 3 and 5, and one from the mission with mstID 140. Group 5 is the root.
        let (man, head, blocks) = (Block::new(0x40), Block::new(0x40), Block::new(3 * 125));
        let nodes = [3, 5, 2_101_405].map(|key: i32| (Block::new(0x40), key));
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
            assert_eq!(
                std::ptr::addr_of!(GRANTED).read_volatile(),
                (item, 1),
                "hook must pass the grant through"
            );
        }
        sleep(Duration::from_millis(800));

        // F2 has to end the in-mission part. Carry on from there as the game would.
        press(0x71);
        sleep(Duration::from_millis(400));
        assert_eq!(
            unsafe { blocks.0.add(progress).read_volatile() },
            0x60,
            "F2 must set only 5402 at first"
        );
        blocks.put(progress, 0x7Cu8);
        sleep(Duration::from_millis(400));
        player.put(0x78, 1000i32);
        sleep(Duration::from_millis(400));
        press(0x71); // the mission is over, so this one must be refused
        sleep(Duration::from_millis(400));

        // The game tearing its data down must not take the DLL with it.
        man.put(0x38, 0xDEAD_0000u64);
        gdm.put(0x08, 0xDEAD_0000u64);
        sleep(Duration::from_millis(500));
        println!("host finished");
        std::process::exit(0);
    }
}
