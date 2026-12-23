//! Tests of what is read of a crash the system wrote down, and of what must never be kept of it.

use serde_json::{Value, json};

use super::super::super::check;
use super::*;

/// The program's own file, renamed after a church and in a person's own folder.
const MAC_PROGRAM: &str = "/Users/annsmith/Grace Chapel.app/Contents/MacOS/GraceChapel";
const WINDOWS_PROGRAM: &str = r"C:\Users\Ann\Apps\GraceChapel.exe";

/// A Mac's crash file, as macOS 12 and later write one, with an account's folder, a symbol, the
/// computer's model and a thread's name in the places a real one has them.
fn ips(pid: u32, bug_type: &str) -> String {
    let head = json!({"app_name": "GraceChapel", "bug_type": bug_type, "os_version": "macOS 15.1 (24B83)"});
    let body = json!({
        "pid": pid,
        "procName": "GraceChapel",
        "procPath": MAC_PROGRAM,
        "modelCode": "Mac15,9",
        "exception": {"codes": "0x0000000000000001, 0x0000000000000000", "type": "EXC_BAD_ACCESS",
            "signal": "SIGSEGV", "subtype": "KERN_INVALID_ADDRESS at 0x0000000000000000"},
        "faultingThread": 1,
        "threads": [
            {"id": 1, "queue": "com.apple.main-thread", "frames": [{"imageOffset": 1, "imageIndex": 0}]},
            {"id": 2, "name": "output", "triggered": true, "frames": [
                {"imageOffset": 40248, "symbol": "__pthread_kill", "symbolLocation": 8, "imageIndex": 1},
                {"imageOffset": 1715004, "imageIndex": 0},
                {"imageOffset": 64, "imageIndex": 2},
                {"imageOffset": 99, "imageIndex": 3},
                {"imageOffset": 7, "imageIndex": 9}
            ]}
        ],
        "usedImages": [
            {"path": MAC_PROGRAM},
            {"path": "/usr/lib/system/libsystem_kernel.dylib"},
            {"path": "/Library/NDI SDK for Apple/lib/macOS/libndi.dylib"},
            {"path": "/Users/annsmith/Library/Audio/Plug-Ins/Ann's Plugin.dylib"}
        ]
    });
    format!("{head}\n{}", serde_json::to_string_pretty(&body).unwrap())
}

#[test]
fn a_macs_crash_file_gives_what_ended_the_app_and_names_only_the_systems_modules() {
    let program = Path::new(MAC_PROGRAM);
    let native = mac_crash(&ips(4321, "309"), 4321, program).expect("the crash");
    assert_eq!(native.what, "EXC_BAD_ACCESS (SIGSEGV)");
    assert_eq!(native.thread.as_deref(), Some("output"));
    let step = |name: &str, offset| (name.to_owned(), offset);
    // Another maker's library, and one in the account's own folder, are not named.
    let steps =
        [step("libsystem_kernel.dylib", 40248), step("softpresenter", 1_715_004), step("other", 64), step("other", 99)];
    assert_eq!(native.steps, steps);
    let record = native.record(77);
    let said = serde_json::to_string(&record).unwrap();
    for never in ["ann", "Ann", "Grace", "Users", "Mac15", "pthread_kill", "ndi", "NDI", "KERN_"] {
        assert!(!said.contains(never), "{never} is in {said}");
    }
    assert_eq!(record.message, "Ended by EXC_BAD_ACCESS (SIGSEGV)");
    assert_eq!(record.backtrace.lines().next(), Some("   0: libsystem_kernel.dylib + 0x9d38"));
    // A thread a library named is not named.
    let named = ips(4321, "309").replace("\"output\"", "\"Grace Chapel NDI\"");
    assert_eq!(mac_crash(&named, 4321, program).expect("the crash").thread, None);
    // A Mac that hides the person's folder does so in both places.
    let hidden = ips(4321, "309").replace("/Users/annsmith/Grace Chapel.app", "/Users/USER/*/Grace Chapel.app");
    assert_eq!(mac_crash(&hidden, 4321, program).expect("the crash").steps, steps);
    // Another program that had the number since.
    assert_eq!(mac_crash(&ips(4321, "309"), 4321, Path::new("/Applications/Other.app/Contents/MacOS/Other")), None);
    // Another process's file, a hang's file, and anything of another shape: nothing.
    assert_eq!(mac_crash(&ips(4321, "309"), 4322, program), None);
    assert_eq!(mac_crash(&ips(4321, "298"), 4321, program), None);
    for broken in ["", "{}", "{}\n{}", "not json\n{\"pid\": 4321}", "{\"bug_type\":\"309\"}\n[1,2]"] {
        assert_eq!(mac_crash(broken, 4321, program), None, "{broken:?}");
    }
    // An exception's name of another shape (it could be anything) refuses the whole file.
    let odd = ips(4321, "309").replace("EXC_BAD_ACCESS", "Ann's song.mp4");
    assert_eq!(mac_crash(&odd, 4321, program), None);
}

#[test]
fn an_older_macs_crash_file_gives_what_ended_the_app_only() {
    let text = "Process:               GraceChapel [912]\nPath:                  /Users/annsmith/sp/GraceChapel\n\
        \nException Type:        EXC_CRASH (SIGABRT)\n\nThread 0 Crashed:\n\
        0   libsystem_kernel.dylib        \t0x00007fff2037c91e __pthread_kill + 10\n";
    let program = Path::new(MAC_PROGRAM);
    let native = mac_crash_text(text, 912, program).expect("the crash");
    assert_eq!(native, Native { what: "EXC_CRASH (SIGABRT)".to_owned(), ..Native::default() });
    assert_eq!(mac_crash_text(text, 91, program), None, "another process");
    assert_eq!(mac_crash_text(text, 912, Path::new("/Applications/Chapel")), None, "another program with the number");
    assert_eq!(mac_crash_text("Process: GraceChapel [912]\n", 912, program), None);
}

#[test]
fn a_module_is_named_only_where_it_is_the_systems_and_the_program_only_as_softpresenter() {
    let mac = |path: &str| module_name(path, Kind::Mac, Path::new(MAC_PROGRAM), "");
    assert_eq!(mac(MAC_PROGRAM), "softpresenter");
    assert_eq!(mac("/System/Library/Frameworks/Metal.framework/Versions/A/Metal"), "Metal");
    assert_eq!(mac("/System/Volumes/Preboot/Cryptexes/OS/usr/lib/libobjc.A.dylib"), "libobjc.A.dylib");
    assert_eq!(mac("/usr/lib/libc++.1.dylib"), "libc++.1.dylib");
    for path in [
        "/Users/annsmith/Grace Chapel.app/Contents/Frameworks/Grace.dylib",
        "/Users/ann/Library/x.dylib",
        "/Library/Audio/Plug-Ins/HAL/Some Driver.driver/Contents/MacOS/Some Driver",
        "/System/../Users/ann/x.dylib",
        "/System/Volumes/Data/Users/annsmith/Ann.dylib",
        "/usr/lib/ann smith.dylib",
        "/usr/lib/",
        "",
        "Metal",
    ] {
        assert_eq!(mac(path), "other", "{path}");
    }
    let windows = |path: &str| module_name(path, Kind::Windows, Path::new(WINDOWS_PROGRAM), r"C:\WINDOWS");
    assert_eq!(windows(r"c:\users\ann\apps\GRACECHAPEL.EXE"), "softpresenter");
    assert_eq!(
        windows(r"C:\Windows\System32\DriverStore\FileRepository\iigd.inf_amd64_1\igd10um64xe.DLL"),
        "igd10um64xe.DLL"
    );
    assert_eq!(windows(r"C:\Windows\SysWOW64\ntdll.dll"), "ntdll.dll");
    assert_eq!(windows(r"C:\Windows\WinSxS\amd64_x_6595b64144ccf1df_1\comctl32.dll"), "comctl32.dll");
    for path in [
        r"C:\Users\Ann\Apps\Grace.dll",
        r"C:\Windows.old\System32\ntdll.dll",
        r"C:\Windows\Temp\AnnSmith.dll",
        r"C:\Windows\System32.old\AnnSmith.dll",
        r"C:\Windows\AnnSmith.dll",
        r"C:\Windows\..\Users\Ann\x.dll",
        r"C:\Program Files\NDI\NDI 6 Runtime\v6\Processing.NDI.Lib.x64.dll",
        r"C:\Windows\System32\Ann Smith.dll",
        "unknown",
        "",
    ] {
        assert_eq!(windows(path), "other", "{path}");
    }
    // With nothing known of the program or of Windows' folder, nothing is named.
    assert_eq!(module_name(r"\x.dll", Kind::Windows, Path::new(""), ""), "other");
    assert_eq!(module_name("", Kind::Mac, Path::new(""), ""), "other");
}

#[test]
fn on_windows_only_an_exceptions_code_is_a_crash() {
    assert_eq!(windows_end(0), WindowsEnd::Clean);
    assert_eq!(windows_end(101), WindowsEnd::Panic);
    for crash in [0xC000_0005u32, 0xC000_00FD, 0xC000_0409, 0xC000_001D, 0x8000_0003, 3] {
        assert_eq!(windows_end(crash), WindowsEnd::Crash(crash), "{crash:#x}");
    }
    // Task Manager and taskkill (1), an error's exit, a closed console, a session that ends, a frozen
    // program the person closed.
    for outside in [1u32, 2, 7, 0x4001_0004, 0xC000_013A, 0xC000_0142, 0xCFFF_FFFF] {
        assert_eq!(windows_end(outside), WindowsEnd::Outside, "{outside:#x}");
    }
}

/// The fixtures the server's own test reads hold a crash as this makes one.
#[test]
fn a_windows_crash_is_as_the_fixtures_have_it() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../testdata/anonymous-report-fixtures.json")).unwrap();
    let held = &fixtures["valid"]["crash_native"];
    assert_eq!(check::report(held), Ok(()));
    let module_path = r"C:\Windows\System32\igd10um64xe.DLL".to_owned();
    let fault = sp_winapi::ended::Fault { code: 0xC000_0005, module_path, offset: 0x1a_2b3c };
    let native = |code| windows_native(code, Some(&fault), Path::new(WINDOWS_PROGRAM), r"C:\WINDOWS").record(4210);
    assert_eq!(held["crash"]["message"], json!(native(0xC000_0005).message));
    assert_eq!(held["crash"]["backtrace"], json!(native(0xC000_0005).backtrace));
    // A record of another code is not this crash's: the code alone is said.
    assert_eq!(native(0xC000_00FD).backtrace, "");
}
