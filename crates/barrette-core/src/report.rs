//! What goes wrong, for whoever reads the error output.

use std::{
    fmt::Arguments,
    io::{self, Write},
};

/// Writes a line on the error output, as `eprintln!` does. But that one ends the program when
/// nobody can take the line: the terminal was closed, or the disk with the log is full.
#[macro_export]
macro_rules! report {
    ($($text:tt)*) => {
        $crate::report::line(::std::format_args!($($text)*))
    };
}

/// What [`report!`](crate::report!) does.
pub fn line(text: Arguments) {
    write(io::stderr().lock(), text);
}

fn write(mut to: impl Write, text: Arguments) {
    writeln!(to, "{text}").ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes a few bytes, and then nothing any more.
    struct Full(usize);

    impl Write for Full {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let taken = bytes.len().min(self.0);
            self.0 -= taken;
            if taken == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            Ok(taken)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_full_disk_does_not_end_the_program() {
        for room in [0, 5] {
            write(Full(room), format_args!("could not write {}", "a file"));
        }
        let mut text = Vec::new();
        write(&mut text, format_args!("could not write {}", "a file"));
        assert_eq!(text, b"could not write a file\n");
        crate::report!("barrette: this is only a test of {}", "the error output");
    }
}
