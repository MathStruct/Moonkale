//! The parser guard. Untrusted Markdown must keep its source when the parser
//! fails. NUL, vertical tab and form feed never reach the parser (see `find`).
//! Version 0.13.4's empty tight-paragraph offset bug (#1129, P-212) also
//! affects panic=abort builds, where `catch_unwind` cannot recover; the vendored
//! copy carries the fix, and this guard covers unwind builds.

/// Runs the whole parse, discarding its partial output if it panics.
pub(crate) fn guard<T>(operation: impl FnOnce() -> T) -> Option<T> {
    #[cfg(panic = "unwind")]
    {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)).ok()
    }
    #[cfg(not(panic = "unwind"))]
    Some(operation())
}

#[cfg(test)]
mod tests {
    #[test]
    fn successful_parse_keeps_result() {
        assert_eq!(super::guard(|| 42), Some(42));
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn panic_discards_partial_result() {
        assert_eq!(super::guard(|| -> u8 { panic!("parser failed") }), None);
    }
}
