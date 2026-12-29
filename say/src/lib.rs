//! Messages for whoever started the program, that it can do without.

/// Like `eprintln!`, which panics if it can't print, as when stderr is a file on a full disk. This goes on without the message.
#[macro_export]
macro_rules! say {
    ($($message:tt)*) => {{
        let _ = ::std::io::Write::write_fmt(&mut ::std::io::stderr(), ::std::format_args!("{}\n", ::std::format_args!($($message)*)));
    }};
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs::OpenOptions;
    use std::process::Command;

    #[test]
    fn a_message_that_cant_be_printed_is_left_out() {
        const FULL: &str = "TAIGA_SAYS_TO_A_FULL_DISK";
        if std::env::var_os(FULL).is_some() {
            say!("it's {} outside", "cold");
            return;
        }
        // It's this test again, in a program of its own, whose stderr is like a file on a full disk.
        let full = OpenOptions::new().write(true).open("/dev/full").unwrap();
        let mut program = Command::new(std::env::current_exe().unwrap());
        program.args(["--exact", "tests::a_message_that_cant_be_printed_is_left_out", "--nocapture"]).env(FULL, "");
        assert!(program.stderr(full).output().unwrap().status.success());
    }
}
